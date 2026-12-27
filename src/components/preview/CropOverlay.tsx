import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { CROP_RATIOS, seenCrop, turnedSize, type CropGrip } from "../../lib/crop";
import { cancelCrop, chooseRatio, croppable, dragCropTo, finishCrop, growCrop, nudgeCrop, undoCrop, useCropping } from "../../lib/cropUi";
import { followPointer } from "../../lib/drag";
import { flipsOf } from "../../lib/flip";
import type { Pt } from "../../lib/hit";
import { findClip, useEditor } from "../../lib/store";
import { CHIP, ChipButton, useChoosing } from "./ReframeStatus";

/** What a handle catches around itself, in screen pixels. */
const GRAB = 24;
const HANDLE = 9;
const BAR = 18;
const SNAP = 6;

const GRIPS: { grip: CropGrip; name: string; cursor: string }[] = [
  { grip: [0, -1], name: "top", cursor: "ns-resize" },
  { grip: [1, 0], name: "right", cursor: "ew-resize" },
  { grip: [0, 1], name: "bottom", cursor: "ns-resize" },
  { grip: [-1, 0], name: "left", cursor: "ew-resize" },
  { grip: [-1, -1], name: "top-left", cursor: "nwse-resize" },
  { grip: [1, -1], name: "top-right", cursor: "nesw-resize" },
  { grip: [1, 1], name: "bottom-right", cursor: "nwse-resize" },
  { grip: [-1, 1], name: "bottom-left", cursor: "nesw-resize" },
];

/** The shape of the whole picture while it is cropped, which the preview's frame takes; else null. */
export function useCropAspect(): number | null {
  const at = useCropping((s) => s.at);
  return useEditor(() => {
    const asset = croppable(at?.clipId)?.asset;
    if (!at || !asset) return null;
    const [w, h] = turnedSize(asset, at.turns);
    return w / h;
  });
}

/**
 * The crop of a clip over its whole picture, in place of the selection box: what it cuts off is darkened, a drag inside
 * it moves it and its corners and bars size it, keeping the chosen ratio, or with Shift the shape it has. Arrow keys
 * move it (Shift ×10), + and − size it, Ctrl+Z takes the last change back, Enter crops and Esc cancels.
 */
export function CropOverlay({ width, height }: { width: number; height: number }) {
  const { clipId, turns, crop } = useCropping((s) => s.at)!;
  const clip = useEditor((s) => findClip(s.snap!.project, clipId)?.clip);
  const ref = useRef<HTMLDivElement>(null);
  const stop = useRef<(() => void) | null>(null);
  const [held, setHeld] = useState(false);

  useEffect(() => {
    const back = document.activeElement as HTMLElement | null;
    ref.current?.focus();
    return () => {
      stop.current?.();
      if (back?.isConnected && document.activeElement === document.body) back.focus({ preventScroll: true });
    };
  }, []);
  useEffect(() => {
    void api.setPreviewUnkeyed(clipId, true, turns);
    return () => void api.setPreviewUnkeyed(null);
  }, [clipId, turns]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (document.querySelector("dialog[open], [aria-modal='true'], [data-menu]")) return;
      if (target?.closest("input:not([type=range]), textarea, select, [contenteditable]")) return;
      const moves: Record<string, Pt> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
      if (e.key === "Escape") cancelCrop();
      else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z") {
        if (!e.shiftKey) undoCrop();
      } else {
        const here = !target || target === document.body || !!target.closest("section[aria-label=Preview]");
        if (!here || e.metaKey || e.ctrlKey || e.altKey) return;
        const step = e.shiftKey ? 20 : 2;
        if (e.key === "Enter" && !(target instanceof HTMLButtonElement)) finishCrop();
        else if (moves[e.key]) nudgeCrop([(moves[e.key][0] * step) / width, (moves[e.key][1] * step) / height]);
        else if (e.key === "+" || e.key === "=") growCrop(1.05);
        else if (e.key === "-") growCrop(1 / 1.05);
        else return;
      }
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [width, height]);

  if (!clip) return null;
  const seen = seenCrop(crop, flipsOf(clip), turns);
  const [left, top, right, bottom] = [seen.left * width, seen.top * height, (1 - seen.right) * width, (1 - seen.bottom) * height];

  const onGrip = (grip: CropGrip) => (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    ref.current?.focus();
    stop.current?.();
    const [x, y] = [e.clientX, e.clientY];
    let moved = false;
    const end = () => {
      stop.current = null;
      setHeld(false);
    };
    const unfollow = followPointer({
      move: (ev) => {
        const by: Pt = [(ev.clientX - x) / width, (ev.clientY - y) / height];
        dragCropTo(seen, grip, by, [SNAP / width, SNAP / height], ev.shiftKey, !moved);
        moved = true;
      },
      up: end,
      cancel: end,
    });
    stop.current = () => {
      unfollow();
      end();
    };
    setHeld(true);
  };

  const spot = ([x, y]: CropGrip): Pt => [x < 0 ? left : x > 0 ? right : (left + right) / 2, y < 0 ? top : y > 0 ? bottom : (top + bottom) / 2];
  const bars = BAR + 2 * HANDLE + 8;
  const thirds = [1 / 3, 2 / 3];
  return (
    <div
      ref={ref}
      data-testid="crop-overlay"
      tabIndex={-1}
      role="application"
      aria-label="Crop: arrow keys move what is kept, plus and minus size it, Enter crops, Escape cancels"
      className="absolute inset-0 touch-none outline-none"
    >
      <svg className="pointer-events-none absolute inset-0 overflow-visible" width={width} height={height}>
        <path fillRule="evenodd" fill="black" fillOpacity={0.62} d={`M0 0H${width}V${height}H0ZM${left} ${top}V${bottom}H${right}V${top}Z`} />
        {held &&
          thirds.map((at) => (
            <g key={at} stroke="var(--color-fg)" strokeOpacity={0.4} strokeWidth={1}>
              <line x1={left + (right - left) * at} x2={left + (right - left) * at} y1={top} y2={bottom} />
              <line x1={left} x2={right} y1={top + (bottom - top) * at} y2={top + (bottom - top) * at} />
            </g>
          ))}
        <rect data-crop-frame x={left} y={top} width={right - left} height={bottom - top} fill="none" stroke="var(--color-fg)" strokeOpacity={0.9} strokeWidth={1} />
      </svg>
      <div role="presentation" data-crop-body onPointerDown={onGrip([0, 0])} className="absolute cursor-move" style={{ left, top, width: right - left, height: bottom - top }} />
      {GRIPS.map(({ grip, name, cursor }) => {
        const corner = grip[0] !== 0 && grip[1] !== 0;
        // On a short side the bar would cover the corners, which size it too.
        if (!corner && (grip[0] === 0 ? right - left : bottom - top) < bars) return null;
        const [x, y] = spot(grip);
        const look = corner ? "rounded-[2px] border-black/[.67]" : "rounded-full border-black/60";
        const size = corner ? { width: HANDLE, height: HANDLE } : grip[0] === 0 ? { width: BAR, height: 5 } : { width: 5, height: BAR };
        return (
          <div
            key={name}
            role="presentation"
            data-crop-grip={name}
            title={`Drag the ${name.replace("-", " ")} ${corner ? "corner" : "edge"} (Shift keeps the shape)`}
            onPointerDown={onGrip(grip)}
            className="absolute flex items-center justify-center"
            style={{ left: x - GRAB / 2, top: y - GRAB / 2, width: GRAB, height: GRAB, cursor }}
          >
            <span className={`border bg-fg ${look}`} style={size} />
          </div>
        );
      })}
    </div>
  );
}

/**
 * The crop's ratios, Done and Cancel in the status chip. Playing the video or selecting another clip crops as Done
 * does; an agent starting to edit ends it without a change.
 */
export function CropStatus() {
  const at = useCropping((s) => s.at);
  const { over } = useChoosing(at?.clipId ?? null, finishCrop);
  if (!at) return null;
  return (
    <div className={`${CHIP} @max-[460px]:h-auto @max-[460px]:flex-wrap @max-[460px]:justify-center @max-[460px]:py-1`} role="status">
      {!over && <span className="truncate">Move the playhead back over the clip</span>}
      <div role="group" aria-label="Crop ratio" className="flex shrink-0 gap-0.5">
        {CROP_RATIOS.map(({ id, label, title }) => (
          <button
            key={id}
            type="button"
            data-crop-ratio={id}
            aria-pressed={at.ratio === id}
            title={title}
            onClick={() => chooseRatio(id)}
            className={`tabular flex h-5 items-center rounded-full px-2 text-[11px] font-medium transition-colors duration-[120ms] ease-out ${at.ratio === id ? "bg-white text-black" : "text-fg hover:bg-white/[.13]"}`}
          >
            {label}
          </button>
        ))}
      </div>
      <ChipButton data-crop-done variant="primary" title="Crop the clip (Enter)" onClick={finishCrop}>
        Done
      </ChipButton>
      <ChipButton title="Esc" onClick={cancelCrop}>
        Cancel
      </ChipButton>
    </div>
  );
}
