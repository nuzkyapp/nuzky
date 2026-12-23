import { useEffect, useRef, useState } from "react";
import { Loader2, Minus, Plus } from "lucide-react";
import { api } from "../../lib/api";
import { followPointer } from "../../lib/drag";
import { alongQuad, type Pt } from "../../lib/hit";
import { finishMarking, paint, readFrame, setTaking, stopMarking, undoStroke, useObject, whyNotDone, type Selected } from "../../lib/object";
import { findClip, useEditor } from "../../lib/store";
import { CHIP, ChipButton } from "./ReframeStatus";

/** The brush's width in screen pixels: a stroke says where the object is, so it needs no other sizes. */
const BRUSH = 22;
const DIM = 150;

function cancel() {
  stopMarking();
  document.querySelector<HTMLElement>("[data-mark-object]")?.focus();
}

/** The frame outside the selection darkened and a white line round it, so a dark object on a dark ground reads too. */
function drawSelection(canvas: HTMLCanvasElement, { width: w, height: h, alpha }: Selected) {
  canvas.width = w;
  canvas.height = h;
  const picture = new ImageData(w, h);
  const line = Math.max(1, Math.round(Math.max(w, h) / 480));
  const on = (x: number, y: number) => alpha[Math.min(h - 1, Math.max(0, y)) * w + Math.min(w - 1, Math.max(0, x))] > 127;
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const i = y * w + x;
      const edge = alpha[i] <= 127 && (on(x - line, y) || on(x + line, y) || on(x, y - line) || on(x, y + line));
      if (edge) picture.data.set([255, 255, 255, 235], i * 4);
      else picture.data[i * 4 + 3] = Math.round((DIM * (255 - alpha[i])) / 255);
    }
  canvas.getContext("2d")?.putImageData(picture, 0, 0);
}

/**
 * While an object is marked, over the preview frame in place of the selection box: what is selected stays bright and the
 * rest darkens. A stroke or a click adds to it or takes from it. Arrow keys move the brush (Shift ×10), Enter marks
 * under it, X switches adding and taking away, Undo's key takes the last stroke back and Esc cancels. The clip shows as
 * recorded meanwhile.
 */
export function ObjectBrush({ width, height }: { width: number; height: number }) {
  const marking = useObject((s) => s.marking)!;
  const { clipId, selected, taking } = marking;
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const timeUs = useEditor((s) => s.timeUs);
  const revision = useEditor((s) => s.snap!.revision);
  const ref = useRef<HTMLDivElement>(null);
  const over = useRef<HTMLCanvasElement>(null);
  const stopDrag = useRef<() => void>(undefined);
  // Fractions of the frame, so the brush keeps its place when the window changes.
  const [brush, setBrush] = useState<Pt>([0.5, 0.5]);
  const [line, setLine] = useState<{ points: Pt[]; taking: boolean } | null>(null);
  // The corners of the clip's whole picture on the canvas; null while they are asked for or it does not show.
  const [frame, setFrame] = useState<Pt[] | null>(null);
  const k = width / canvas.width;

  useEffect(() => ref.current?.focus(), []);
  useEffect(() => () => stopDrag.current?.(), []);
  useEffect(() => {
    void api.setPreviewUnkeyed(clipId);
    return () => void api.setPreviewUnkeyed(null);
  }, [clipId]);
  useEffect(() => {
    if (useObject.getState().marking?.atUs !== timeUs) void readFrame(timeUs);
  }, [timeUs]);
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
  useEffect(() => {
    if (over.current && selected) drawSelection(over.current, selected);
  }, [selected]);
  // The stroke stays until the selection it makes shows.
  useEffect(() => {
    if (!marking.busy) setLine(null);
  }, [marking.busy, marking.problem]);

  const onPicture = ([x, y]: Pt): Pt => alongQuad(frame!, [x * canvas.width, y * canvas.height]);
  const mark = (points: Pt[], other: boolean) => {
    if (frame && points.length > 0) paint(points.map(onPicture), other);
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
        const step = e.shiftKey ? 20 : 2;
        const within = (v: number) => Math.min(1, Math.max(0, v));
        if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === "z") undoStroke();
        else if (e.metaKey || e.ctrlKey) return;
        else if (e.key === "Enter" && !(target instanceof HTMLButtonElement)) mark([brush], e.altKey);
        else if (e.key.toLowerCase() === "x") setTaking(!taking);
        else if (moves[e.key]) setBrush(([x, y]) => [within(x + (moves[e.key][0] * step) / width), within(y + (moves[e.key][1] * step) / height)]);
        else return;
      }
      e.preventDefault();
      e.stopPropagation();
    };
    // Before the editor's keys, which would step frames, undo an edit or deselect the clip.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  const at = (e: { clientX: number; clientY: number }): Pt => {
    const r = ref.current!.getBoundingClientRect();
    return [(e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height];
  };
  const onPointerDown = (e: React.PointerEvent) => {
    if (e.button !== 0 || !frame || !marking.mark) return;
    e.preventDefault();
    ref.current?.focus();
    const other = e.altKey;
    const points = [at(e)];
    setLine({ points: [...points], taking: taking !== other });
    stopDrag.current = followPointer({
      move: (ev) => {
        points.push(at(ev));
        setBrush(points[points.length - 1]);
        setLine({ points: [...points], taking: taking !== other });
      },
      up: () => mark(points, other),
      cancel: () => setLine(null),
    });
  };

  // The picture's corners as the way its pixels go to the screen.
  const place = frame && selected && {
    width: selected.width,
    height: selected.height,
    transform: `matrix(${[
      ((frame[1][0] - frame[0][0]) * k) / selected.width,
      ((frame[1][1] - frame[0][1]) * k) / selected.width,
      ((frame[3][0] - frame[0][0]) * k) / selected.height,
      ((frame[3][1] - frame[0][1]) * k) / selected.height,
      frame[0][0] * k,
      frame[0][1] * k,
    ].join(",")})`,
  };
  const Sign = (line?.taking ?? taking) ? Minus : Plus;
  return (
    <div
      ref={ref}
      data-testid="object-brush"
      tabIndex={-1}
      role="application"
      aria-label="Mark the object: arrow keys move the brush, Enter marks under it, X switches adding and taking away, Escape cancels"
      className="absolute inset-0 cursor-none touch-none overflow-hidden outline-none"
      onPointerMove={(e) => setBrush(at(e))}
      onPointerDown={onPointerDown}
    >
      {place && <canvas ref={over} aria-hidden className="pointer-events-none absolute left-0 top-0 max-w-none origin-top-left" style={place} />}
      {line && (
        <svg className="pointer-events-none absolute inset-0" width={width} height={height}>
          <polyline
            points={(line.points.length > 1 ? line.points : [line.points[0], line.points[0]]).map(([x, y]) => `${x * width},${y * height}`).join(" ")}
            fill="none"
            stroke={line.taking ? "var(--color-danger)" : "white"}
            strokeOpacity={0.55}
            strokeWidth={BRUSH}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      )}
      <div
        className="pointer-events-none absolute flex items-center justify-center rounded-full border-[1.5px] border-white text-white shadow-[0_0_0_1px_rgb(0_0_0/.6),inset_0_0_0_1px_rgb(0_0_0/.6)]"
        style={{ left: brush[0] * width - BRUSH / 2, top: brush[1] * height - BRUSH / 2, width: BRUSH, height: BRUSH }}
      >
        <Sign size={12} strokeWidth={3} className="drop-shadow-[0_0_1px_black]" />
      </div>
    </div>
  );
}

/**
 * What to do while an object is marked, in the status chip: Add and Erase, Undo for the last stroke, Done and Cancel.
 * Marking ends when another clip is selected, the video plays or an agent edits.
 */
export function ObjectBrushStatus() {
  const marking = useObject((s) => s.marking);
  const clipId = marking?.clipId ?? null;
  const clip = useEditor((s) => (clipId && s.snap ? findClip(s.snap.project, clipId)?.clip : undefined));
  const alone = useEditor((s) => s.selection.length === 1 && s.selection[0] === clipId);
  const over = useEditor((s) => !!clip && s.timeUs >= clip.startUs && s.timeUs < clip.startUs + clip.durationUs);
  const stopped = useEditor((s) => s.playing || !!s.aiRun);
  useEffect(() => {
    if (clipId && (!alone || stopped)) stopMarking();
  }, [clipId, alone, stopped]);
  if (!marking) return null;
  const { busy, mark, selected, taking, problem, before } = marking;
  const why = whyNotDone(marking, clip);
  const says = !over
    ? "Move the playhead back over the clip"
    : (problem ??
      (busy && !mark
        ? "Reading the frame…"
        : selected
          ? selected.sure
            ? "Add what is missing, erase what is extra"
            : "Not sure here. Add or erase a part"
          : mark?.remove?.length
            ? "The object isn't in this frame"
            : "Paint over the object or click it"));
  return (
    <div className={CHIP} role="status">
      {/* One width whatever it says, so the buttons stay where they are under the pointer. */}
      <span className="flex w-[250px] min-w-0 shrink items-center gap-1.5">
        {busy && <Loader2 size={13} className="shrink-0 animate-spin text-accent" />}
        <span className="truncate" title={says}>
          {says}
        </span>
      </span>
      <div role="group" aria-label="Brush" className="flex shrink-0 gap-0.5" title="X switches; hold Alt for the other one">
        {[false, true].map((take) => (
          <button
            key={String(take)}
            type="button"
            aria-pressed={taking === take}
            onClick={() => setTaking(take)}
            className={`flex h-5 items-center gap-1 rounded-full px-2 text-[11px] font-medium transition-colors duration-[120ms] ease-out ${taking === take ? "bg-white text-black" : "text-fg hover:bg-white/[.13]"}`}
          >
            {take ? <Minus size={11} strokeWidth={3} /> : <Plus size={11} strokeWidth={3} />}
            {take ? "Erase" : "Add"}
          </button>
        ))}
      </div>
      <ChipButton disabled={before.length === 0} disabledReason="No stroke to take back in this frame" title="Take the last stroke back" onClick={undoStroke}>
        Undo
      </ChipButton>
      <ChipButton data-object-done variant="primary" disabled={!!why || busy} disabledReason={why ?? undefined} title="Cut the object out and follow it through the clip" onClick={() => void finishMarking()}>
        Done
      </ChipButton>
      <ChipButton title="Esc" onClick={cancel}>
        Cancel
      </ChipButton>
    </div>
  );
}
