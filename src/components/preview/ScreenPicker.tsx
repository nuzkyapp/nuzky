import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { pickScreen, stopPickingScreen, useKey } from "../../lib/chromaKey";
import { useFollow } from "../../lib/follow";
import { useReframe } from "../../lib/reframe";
import { findClip, useEditor } from "../../lib/store";
import { alongQuad } from "./LayerOverlay";
import { CHIP, ChipButton } from "./ReframeStatus";

type Pt = [number, number];
const RING = 36;

function cancel() {
  stopPickingScreen();
  document.querySelector<HTMLElement>("[data-pick-screen]")?.focus();
}

const previewCanvas = () => document.querySelector<HTMLCanvasElement>("canvas[data-preview-frame]");

/** The colour the preview shows at a point of the frame, 0..1 each way. */
function shownAt([x, y]: Pt): string | null {
  const canvas = previewCanvas();
  if (!canvas?.width || !canvas.height) return null;
  const at = (v: number, size: number) => Math.min(size - 1, Math.max(0, Math.floor(v * size)));
  const pixel = canvas.getContext("2d")?.getImageData(at(x, canvas.width), at(y, canvas.height), 1, 1).data;
  return pixel ? `rgb(${pixel[0]} ${pixel[1]} ${pixel[2]})` : null;
}

/**
 * While the screen's colour is picked, over the preview frame in place of the selection box: a ring with the colour
 * under the pointer, and a click takes it. Arrow keys move the ring (Shift ×10), Enter takes the colour, Esc cancels.
 * The clip shows with its screen meanwhile.
 */
export function ScreenPicker({ width, height }: { width: number; height: number }) {
  const clipId = useKey((s) => s.picking!.clipId);
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const timeUs = useEditor((s) => s.timeUs);
  const revision = useEditor((s) => s.snap!.revision);
  const ref = useRef<HTMLDivElement>(null);
  // Fractions of the frame, so the ring keeps its place when the window changes; a corner is a likelier screen than the middle.
  const [ring, setRing] = useState<Pt>([0.1, 0.1]);
  const [color, setColor] = useState<string | null>(null);
  // The corners of the clip's whole picture on the canvas; null while they are asked for.
  const [frame, setFrame] = useState<Pt[] | null>(null);

  // The colour follows the picture too: the clip's screen comes back a moment after the picker opens.
  useEffect(() => {
    const canvas = previewCanvas();
    const read = () => setColor(shownAt(ring));
    read();
    if (!canvas) return;
    const drawn = new MutationObserver(read);
    drawn.observe(canvas, { attributes: true, attributeFilter: ["data-n"] });
    return () => drawn.disconnect();
  }, [ring]);

  // The keyboard moves the ring from here on; ending the picking gives the focus back to the eyedropper.
  useEffect(() => ref.current?.focus(), []);

  useEffect(() => {
    void api.setPreviewUnkeyed(clipId);
    return () => void api.setPreviewUnkeyed(null);
  }, [clipId]);

  useEffect(() => {
    let alive = true;
    api
      .layerBounds(timeUs)
      .then((all) => {
        if (!alive) return;
        const mine = all.find((b) => b.clipId === clipId);
        setFrame((mine?.frame as Pt[] | undefined) ?? null);
        useKey.setState((s) => (s.picking ? { picking: { ...s.picking, hidden: !mine } } : s));
      })
      .catch(() => alive && setFrame(null));
    return () => {
      alive = false;
    };
  }, [timeUs, revision, clipId]);

  const move = (to: Pt) => setRing([Math.min(1, Math.max(0, to[0])), Math.min(1, Math.max(0, to[1]))]);
  const take = (at: Pt) => {
    if (frame) void pickScreen(alongQuad(frame, [at[0] * canvas.width, at[1] * canvas.height]));
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (document.querySelector("dialog[open], [aria-modal='true']")) return;
      const moves: Record<string, Pt> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
      if (e.key === "Escape") cancel();
      else {
        // Keys typed into a field or meant for another control stay there.
        const here = !target || target === document.body || !!target.closest("section[aria-label=Preview]");
        if (!here || target?.closest("input, textarea, select, [contenteditable]")) return;
        const step = e.shiftKey ? 10 : 1;
        if (e.key === "Enter" && !(target instanceof HTMLButtonElement)) take(ring);
        else if (moves[e.key]) move([ring[0] + (moves[e.key][0] * step) / width, ring[1] + (moves[e.key][1] * step) / height]);
        else return;
      }
      e.preventDefault();
      e.stopPropagation();
    };
    // Before the editor's keys, which would step frames or deselect the clip.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  const at = (e: React.PointerEvent): Pt => {
    const r = ref.current!.getBoundingClientRect();
    return [(e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height];
  };
  return (
    <div
      ref={ref}
      data-testid="screen-picker"
      tabIndex={-1}
      role="application"
      aria-label="Pick the screen's color: arrow keys move the ring, Enter takes the color, Escape cancels"
      className="absolute inset-0 cursor-crosshair touch-none outline-none"
      onPointerMove={(e) => move(at(e))}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        move(at(e));
        take(at(e));
      }}
    >
      <div
        className="pointer-events-none absolute rounded-full border-[6px] shadow-[0_0_0_1.5px_white,0_0_0_2.5px_rgb(0_0_0/.6),inset_0_0_0_1.5px_white]"
        style={{ left: ring[0] * width - RING / 2, top: ring[1] * height - RING / 2, width: RING, height: RING, borderColor: color ?? "transparent" }}
      />
    </div>
  );
}

/** What to do while the screen's colour is picked, with Cancel; it ends when the clip is no longer selected, the video plays or an agent edits. */
export function ScreenPickerStatus() {
  const picking = useKey((s) => s.picking);
  const clipId = picking?.clipId ?? null;
  const selected = useEditor((s) => !!clipId && s.selection.includes(clipId));
  const over = useEditor((s) => {
    const clip = clipId && s.snap ? findClip(s.snap.project, clipId)?.clip : undefined;
    return !!clip && s.timeUs >= clip.startUs && s.timeUs < clip.startUs + clip.durationUs;
  });
  const stopped = useEditor((s) => s.playing || !!s.aiRun);
  useEffect(() => {
    if (clipId && (!selected || stopped)) stopPickingScreen();
  }, [clipId, selected, stopped]);
  // Over the progress of a reframe or a follow, as FacesStatus.
  const reframing = useReframe((s) => !!s.job);
  const following = useFollow((s) => !!s.job);
  if (!picking) return null;
  return (
    <div className={reframing || following ? CHIP.replace("bottom-2", "bottom-11") : CHIP} role="status">
      <span className="truncate" title="Arrow keys move the ring, Shift ten times as far; Enter takes the color">
        {!over ? "Move the playhead back over the clip" : picking.hidden ? "The clip isn't shown at the playhead" : (picking.said ?? "Click the green or blue screen")}
      </span>
      <ChipButton title="Esc" onClick={cancel}>
        Cancel
      </ChipButton>
    </div>
  );
}
