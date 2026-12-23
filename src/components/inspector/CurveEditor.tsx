import { useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { api } from "../../lib/api";
import { followPointer } from "../../lib/drag";
import { CURVE_REACH, clipOffset, curveOf, eased, moveHandle, type Curve } from "../../lib/keyframes";
import { useSweep } from "../../lib/moveSweep";
import { readoutTime, useEditor } from "../../lib/store";
import type { Clip, Ease } from "../../lib/types";
import { useLockReason } from "../ui";

const H = 176;
const PAD = 10;
const [LOW, HIGH] = CURVE_REACH;
const toY = (way: number) => PAD + ((HIGH - way) / (HIGH - LOW)) * (H - 2 * PAD);
/** A handle dragged this close to 0 % or 100 % of the way lands on it, so a move that should not overshoot does not. */
const SNAP = 0.06;
const percent = (v: number) => `${Math.round(v * 100)} %`;

const path = ([x1, y1, x2, y2]: Curve, y: (way: number) => number) =>
  `M0 ${y(0)}C${x1 * 100} ${y(y1)} ${x2 * 100} ${y(y2)} 100 ${y(1)}`;

/** A curve drawn small, for a tile. */
export function CurveShape({ curve }: { curve: Curve }) {
  return (
    // Clear of the chosen tile's check in the top right corner.
    <svg aria-hidden className="absolute inset-y-0 left-2 h-full w-[calc(100%-32px)]" viewBox="0 0 100 36" preserveAspectRatio="none">
      <path d={path(curve, (way) => 28 - way * 20)} fill="none" vectorEffect="non-scaling-stroke" strokeWidth={1.5} className="stroke-fg/80" />
    </svg>
  );
}

/** Where the playhead is on the way between the two keyframes; the dot rides the curve only while the move runs. */
function Progress({ clip, ease, fromUs, toUs }: { clip: Clip; ease: Ease; fromUs: number; toUs: number }) {
  const p = useEditor((s) => (clipOffset(clip, readoutTime(s)) - fromUs) / (toUs - fromUs));
  const swept = useSweep((s) => s.clipId === clip.id);
  const runs = useEditor((s) => s.playing) || swept;
  if (p < 0 || p > 1) return null;
  return (
    <>
      <span aria-hidden className="pointer-events-none absolute inset-y-0 w-px bg-white/20" style={{ left: `${p * 100}%` }} />
      {runs && <span aria-hidden className="pointer-events-none absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full bg-fg" style={{ left: `${p * 100}%`, top: toY(eased(ease, p)) }} />}
    </>
  );
}

/**
 * The way from one keyframe to the next against the time between them, with two handles to drag: anywhere on the curve
 * takes the nearer one. Each handle has the keyboard's focus of its own: the arrows move it by 1 %, with Shift by 10 %.
 */
export function CurveEditor({
  clip,
  index,
  onMove,
  onRelease,
}: {
  clip: Clip;
  index: number;
  /** Puts handle `end` at `x` and `y`; `key` joins the changes of one drag into one undo step, `held` while it goes on. */
  onMove: (end: 0 | 1, x: number, y: number, key: string, held: boolean) => Promise<unknown>;
  onRelease: () => void;
}) {
  const lock = useLockReason();
  const plot = useRef<HTMLDivElement>(null);
  // Where the handle last went, drawn at once and the start of the next key's step, until the project has it.
  const [moving, setMoving] = useState<{ end: 0 | 1; x: number; y: number } | null>(null);
  const latestMove = useRef<typeof moving>(null);
  const handles = useRef<(HTMLSpanElement | null)[]>([]);
  const from = clip.keyframes[index];
  const to = clip.keyframes[index + 1];
  const kept = curveOf(from.ease);
  const curve = moving ? moveHandle(kept, moving.end, moving.x, moving.y) : kept;
  const ease: Ease = moving ? { curve } : from.ease;
  const ends = [
    { x: curve[0], y: curve[1], rest: [0, 0] },
    { x: curve[2], y: curve[3], rest: [1, 1] },
  ] as const;

  const move = (end: 0 | 1, x: number, y: number, key: string, held: boolean) => {
    const to = { end, x: Math.min(1, Math.max(0, x)), y: Math.min(HIGH, Math.max(LOW, y)) };
    latestMove.current = to;
    setMoving(to);
    void onMove(end, x, y, key, held).then(() => {
      if (latestMove.current !== to) return;
      latestMove.current = null;
      setMoving(null);
    });
  };
  const startDrag = (e: PointerEvent) => {
    if (lock || e.button !== 0) return;
    e.preventDefault();
    if (useEditor.getState().playing) void api.pause();
    const rect = plot.current!.getBoundingClientRect();
    const [px, py] = [e.clientX - rect.left, e.clientY - rect.top];
    const distance = ends.map((h) => Math.hypot(h.x * rect.width - px, toY(h.y) - py));
    const end = distance[0] <= distance[1] ? 0 : 1;
    handles.current[end]?.focus({ preventScroll: true });
    const key = `curve-drag:${Date.now()}`;
    let frame = 0;
    let latest: globalThis.PointerEvent | null = null;
    const apply = () => {
      frame = 0;
      if (!latest) return;
      const way = ends[end].y - (((latest.clientY - e.clientY) / (H - 2 * PAD)) * (HIGH - LOW));
      const snapped = [0, 1].find((v) => Math.abs(way - v) < SNAP) ?? way;
      move(end, ends[end].x + (latest.clientX - e.clientX) / rect.width, snapped, key, true);
    };
    const finish = () => {
      cancelAnimationFrame(frame);
      onRelease();
    };
    followPointer({
      move: (m) => {
        latest = m;
        frame ||= requestAnimationFrame(apply);
      },
      up: (m) => {
        if (latest) {
          latest = m;
          apply();
        }
        finish();
      },
      cancel: finish,
    });
  };
  const onKeyDown = (e: KeyboardEvent, end: 0 | 1) => {
    const step = e.shiftKey ? 0.1 : 0.01;
    const by = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] }[e.key];
    if (lock || !by) return;
    e.preventDefault();
    e.stopPropagation();
    const at = latestMove.current?.end === end ? latestMove.current : ends[end];
    move(end, at.x + by[0], at.y + by[1], `curve-key:${end}`, false);
  };

  return (
    <div
      data-curve-editor
      title={lock ?? "Drag a handle; above 100 % the clip overshoots and comes back"}
      onPointerDown={startDrag}
      className={`relative h-[176px] scroll-mb-4 touch-none select-none rounded-[8px] bg-white/[.035] ${lock ? "opacity-40" : "cursor-grab active:cursor-grabbing"}`}
    >
      {[1, 0].map((way) => (
        <span key={way} aria-hidden className="tabular pointer-events-none absolute left-1.5 -translate-y-1/2 text-[11px] leading-none text-muted" style={{ top: toY(way) }}>
          {percent(way)}
        </span>
      ))}
      <span aria-hidden className="pointer-events-none absolute left-1.5 -translate-y-1/2 text-[11px] leading-none text-muted" style={{ top: toY(1.42) }}>
        Overshoot
      </span>
      {/* The plot leaves the scale its own column, so the first keyframe never covers a label. */}
      <div ref={plot} data-curve-plot className="absolute inset-y-0 left-12 right-3">
        <svg aria-hidden className="pointer-events-none absolute inset-0 h-full w-full overflow-visible" viewBox={`0 0 100 ${H}`} preserveAspectRatio="none">
          {[0, 1].map((way) => (
            <line key={way} x1={0} x2={100} y1={toY(way)} y2={toY(way)} vectorEffect="non-scaling-stroke" className="stroke-white/[.14]" />
          ))}
          {ends.map((h, i) => (
            <line key={i} x1={h.rest[0] * 100} y1={toY(h.rest[1])} x2={h.x * 100} y2={toY(h.y)} vectorEffect="non-scaling-stroke" className="stroke-white/40" />
          ))}
          <path d={path(curve, toY)} fill="none" vectorEffect="non-scaling-stroke" strokeWidth={2} className="stroke-accent" />
        </svg>
        <Progress clip={clip} ease={ease} fromUs={from.tUs} toUs={to.tUs} />
        {ends.map((h, i) => (
          <span key={i} aria-hidden className="pointer-events-none absolute size-2 -translate-x-1/2 -translate-y-1/2 rotate-45 bg-muted" style={{ left: `${h.rest[0] * 100}%`, top: toY(h.rest[1]) }} />
        ))}
        {ends.map((h, i) => (
          <span
            key={i}
            ref={(el) => void (handles.current[i] = el)}
            role="slider"
            aria-label={i === 0 ? "Start handle" : "End handle"}
            aria-valuemin={LOW * 100}
            aria-valuemax={HIGH * 100}
            aria-valuenow={Math.round(h.y * 100)}
            aria-valuetext={`${percent(h.x)} of the time, ${percent(h.y)} of the way`}
            aria-disabled={lock ? true : undefined}
            tabIndex={lock ? -1 : 0}
            data-curve-handle={i}
            onKeyDown={(e) => onKeyDown(e, i as 0 | 1)}
            className="group/handle absolute flex size-6 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full outline-none"
            style={{ left: `${h.x * 100}%`, top: toY(h.y) }}
          >
            <span className="pointer-events-none size-3 rounded-full border-[1.5px] border-black/60 bg-fg group-focus/handle:border-2 group-focus/handle:border-white group-focus/handle:bg-accent" />
          </span>
        ))}
      </div>
    </div>
  );
}
