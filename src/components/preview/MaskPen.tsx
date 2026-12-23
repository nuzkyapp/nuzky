import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { alongQuad, type Pt } from "../../lib/hit";
import { LIMITS } from "../../lib/limits";
import { addPoint, finishDrawing, stopDrawing, undoPoint, useMaskUi, whyNotDrawn } from "../../lib/maskUi";
import { findClip, useEditor } from "../../lib/store";
import { CHIP, ChipButton } from "./ReframeStatus";

/** How near the first point a click closes the shape, in screen pixels. */
const CLOSE = 12;

/**
 * While a mask is drawn, over the preview frame in place of the selection box: each click puts a point and one on the
 * first point closes the shape. Arrow keys move the pen (Shift ×10), Space puts a point, Enter closes the shape,
 * Backspace takes the last point back and Esc cancels. The clip shows whole meanwhile.
 */
export function MaskPen({ width, height }: { width: number; height: number }) {
  const drawing = useMaskUi((s) => s.drawing)!;
  const { clipId, points } = drawing;
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const timeUs = useEditor((s) => s.timeUs);
  const revision = useEditor((s) => s.snap!.revision);
  const ref = useRef<HTMLDivElement>(null);
  const [pen, setPen] = useState<Pt>([0.5, 0.5]);
  const [frame, setFrame] = useState<Pt[] | null>(null);

  useEffect(() => ref.current?.focus(), []);
  useEffect(() => {
    void api.setPreviewUnkeyed(clipId, true);
    return () => void api.setPreviewUnkeyed(null);
  }, [clipId]);
  useEffect(() => {
    let alive = true;
    api
      .layerBounds(timeUs)
      .then((all) => alive && setFrame((all.find((b) => b.clipId === clipId)?.frame as Pt[] | undefined) ?? null))
      .catch(() => alive && setFrame(null));
    return () => {
      alive = false;
    };
  }, [timeUs, revision, clipId]);

  const onScreen = ([u, v]: Pt): Pt => {
    const [a, b, , d] = frame!;
    const k = width / canvas.width;
    return [(a[0] + u * (b[0] - a[0]) + v * (d[0] - a[0])) * k, (a[1] + u * (b[1] - a[1]) + v * (d[1] - a[1])) * k];
  };
  const drawn = frame ? points.map(onScreen) : [];
  const at: Pt = [pen[0] * width, pen[1] * height];
  const ready = !whyNotDrawn(drawing);
  const closes = ready && drawn.length > 0 && Math.hypot(at[0] - drawn[0][0], at[1] - drawn[0][1]) <= CLOSE;
  const put = (p: Pt) => {
    if (!frame) return;
    if (ready && Math.hypot(p[0] * width - drawn[0][0], p[1] * height - drawn[0][1]) <= CLOSE) return finishDrawing();
    addPoint(alongQuad(frame, [p[0] * canvas.width, p[1] * canvas.height]), LIMITS.maxMaskPoints);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (document.querySelector("dialog[open], [aria-modal='true']")) return;
      const moves: Record<string, Pt> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
      if (e.key === "Escape") cancel();
      else {
        const here = !target || target === document.body || !!target.closest("section[aria-label=Preview]");
        if (!here || target?.closest("input, textarea, select, [contenteditable]")) return;
        const step = e.shiftKey ? 20 : 2;
        const within = (v: number) => Math.min(1, Math.max(0, v));
        const button = target instanceof HTMLButtonElement;
        if (((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === "z") || e.key === "Backspace") undoPoint();
        else if (e.metaKey || e.ctrlKey) return;
        else if (e.key === "Enter" && !button) finishDrawing();
        else if (e.key === " " && !button) put(pen);
        else if (moves[e.key]) setPen(([x, y]) => [within(x + (moves[e.key][0] * step) / width), within(y + (moves[e.key][1] * step) / height)]);
        else return;
      }
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  const placeOf = (e: { clientX: number; clientY: number }): Pt => {
    const r = ref.current!.getBoundingClientRect();
    return [(e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height];
  };
  const line = [...drawn, closes ? drawn[0] : at].map((p) => p.join(",")).join(" ");
  return (
    <div
      ref={ref}
      data-testid="mask-pen"
      tabIndex={-1}
      role="application"
      aria-label="Draw a mask: arrow keys move the pen, Space puts a point, Enter closes the shape, Backspace takes the last point back, Escape cancels"
      className="absolute inset-0 cursor-crosshair touch-none outline-none"
      onPointerMove={(e) => setPen(placeOf(e))}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        ref.current?.focus();
        setPen(placeOf(e));
        put(placeOf(e));
      }}
    >
      <svg className="pointer-events-none absolute inset-0 overflow-visible" width={width} height={height}>
        {drawn.length > 0 && (
          <>
            {ready && <polygon points={drawn.map((p) => p.join(",")).join(" ")} fill="white" fillOpacity={0.12} />}
            <polyline points={line} fill="none" stroke="black" strokeOpacity={0.55} strokeWidth={3.5} />
            <polyline points={line} fill="none" stroke="white" strokeWidth={1.5} />
          </>
        )}
        {drawn.map(([x, y], i) =>
          i === 0 && ready ? (
            <g key={i} data-pen-point>
              <circle cx={x} cy={y} r={closes ? 11 : 9} fill="white" stroke="black" strokeOpacity={0.7} strokeWidth={1.5} />
              <circle cx={x} cy={y} r={closes ? 7 : 5} fill="var(--color-accent-strong)" />
            </g>
          ) : (
            <circle key={i} data-pen-point cx={x} cy={y} r={5} fill="white" stroke="black" strokeOpacity={0.6} strokeWidth={1.5} />
          ),
        )}
        <circle cx={at[0]} cy={at[1]} r={3} fill="white" stroke="black" strokeOpacity={0.6} />
      </svg>
    </div>
  );
}

function cancel() {
  stopDrawing();
  document.querySelector<HTMLElement>('[aria-label="Mask shape"] [data-look=path], [data-mask-shape]')?.focus();
}

/** What to do while a mask is drawn, in the status chip. Drawing ends when another clip is selected, the video plays or an agent edits. */
export function MaskPenStatus() {
  const drawing = useMaskUi((s) => s.drawing);
  const clipId = drawing?.clipId ?? null;
  const clip = useEditor((s) => (clipId && s.snap ? findClip(s.snap.project, clipId)?.clip : undefined));
  const alone = useEditor((s) => s.selection.length === 1 && s.selection[0] === clipId);
  const over = useEditor((s) => !!clip && s.timeUs >= clip.startUs && s.timeUs < clip.startUs + clip.durationUs);
  const stopped = useEditor((s) => s.playing || !!s.aiRun);
  useEffect(() => {
    if (clipId && (!alone || stopped)) stopDrawing();
  }, [clipId, alone, stopped]);
  if (!drawing) return null;
  const why = whyNotDrawn(drawing);
  const count = drawing.points.length;
  const says = !over
    ? "Move the playhead back over the clip"
    : count === 0
      ? "Click around the part you want"
      : count >= LIMITS.maxMaskPoints
        ? `That is all ${count} points a shape can have`
        : why
          ? "Click to add the next point"
          : "Click the first point to close the shape";
  return (
    <div className={CHIP} role="status">
      <span className="w-[230px] min-w-0 shrink truncate" title={says}>
        {says}
      </span>
      <ChipButton disabled={count === 0} disabledReason="No point to take back" title="Take the last point back (Backspace)" onClick={undoPoint}>
        Undo
      </ChipButton>
      <ChipButton data-mask-done variant="primary" disabled={!!why} disabledReason={why ?? undefined} title="Close the shape (Enter)" onClick={finishDrawing}>
        Done
      </ChipButton>
      <ChipButton title="Esc" onClick={cancel}>
        Cancel
      </ChipButton>
    </div>
  );
}
