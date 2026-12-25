import { Feather, Plus, RotateCw } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent as Press, type ReactNode } from "react";
import { api } from "../../lib/api";
import { followPointer } from "../../lib/drag";
import { flipTransform, flipsOf } from "../../lib/flip";
import { alongMask, maskHalf, sidesOf, type Pt } from "../../lib/hit";
import { masksOf } from "../../lib/keyframes";
import { LIMITS } from "../../lib/limits";
import { dragMask, hasHeight, hasWidth, maskOutline, maskPoint, maskValues, pathPoints, reshapePath, type MaskGrip } from "../../lib/mask";
import { releaseMask, useHeldMask } from "../../lib/maskUi";
import { usePreview } from "../../lib/preview";
import { editClip, findClip, setClipTransform, transformAtPlayhead, useAiLocked, useEditor } from "../../lib/store";
import type { Clip, Mask } from "../../lib/types";

const HANDLE = 10;
/** The round handles that turn and soften a mask. */
const DISC = 18;
const BAR = 18;
const GAP = 26;
const POINT = 12;
/** How far the corners of a drawn shape's box stand off it, clear of the points on its sides. */
const PATH_PAD = 16;
const SNAP = 6;
const NUDGE = 0.005;

const asPoints = (points: Pt[]) => points.map((p) => p.join(",")).join(" ");

/**
 * The chosen mask's shape and handles over the preview frame while its section is open: inside it a drag moves it, the
 * corners size it, the bars change its width or height, the handle above turns it (Shift snaps to 15°) and the one
 * under it softens its edge. A drawn shape has its points instead of the bars; the small ones between them add another.
 * Beside the mask a press reaches the selection box below. Esc gives the handles back to the clip.
 */
export function MaskOverlay({ width, height, bleed }: { width: number; height: number; bleed: { x: number; y: number } }) {
  const clip = useEditor((s) => (s.selection.length === 1 && s.snap ? findClip(s.snap.project, s.selection[0])?.clip : undefined));
  const timeUs = useEditor((s) => (s.playing ? null : s.timeUs));
  const locked = useAiLocked();
  const masks = clip && timeUs !== null ? masksOf(flipTransform(transformAtPlayhead(clip, timeUs), flipsOf(clip))) : [];
  const index = useHeldMask(clip?.id ?? null, masks.length);
  if (!clip || timeUs === null || locked || index < 0) return null;
  return <Handles key={`${clip.id}:${index}`} clip={clip} index={index} mask={masks[index]} timeUs={timeUs} width={width} height={height} bleed={bleed} />;
}

function Handles({ clip, index, mask: saved, timeUs, width, height, bleed }: { clip: Clip; index: number; mask: Mask; timeUs: number; width: number; height: number; bleed: { x: number; y: number } }) {
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const revision = useEditor((s) => s.snap!.revision);
  const ref = useRef<HTMLDivElement>(null);
  const stop = useRef<(() => void) | null>(null);
  const [frame, setFrame] = useState<Pt[] | null>(null);
  const [live, setLive] = useState<{ mask: Mask; grip: MaskGrip | null } | null>(null);
  const wanted = useRef<number | null>(null);
  const k = width / canvas.width;

  useEffect(() => () => stop.current?.(), []);
  useEffect(() => {
    let alive = true;
    api
      .layerBounds(timeUs)
      .then((all) => alive && setFrame((all.find((b) => b.clipId === clip.id)?.frame as Pt[] | undefined) ?? null))
      .catch(() => alive && setFrame(null));
    return () => {
      alive = false;
    };
  }, [timeUs, revision, clip.id]);
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (e.key !== "Escape" || usePreview.getState().full || document.querySelector("dialog[open], [aria-modal='true'], [data-menu]")) return;
      if (target?.closest("input:not([type=range]), textarea, select, [contenteditable]")) return;
      e.preventDefault();
      e.stopPropagation();
      stop.current?.();
      releaseMask();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const count = saved.points?.length ?? 0;
  useEffect(() => {
    if (wanted.current === null) return;
    ref.current?.querySelectorAll<HTMLElement>("[data-mask-point]")[wanted.current]?.focus();
    wanted.current = null;
  }, [count]);

  if (!frame) return null;
  const screen = frame.map(([x, y]): Pt => [x * k, y * k]);
  const mask = live?.mask ?? saved;
  const path = mask.kind === "path";

  const reshape = (base: Clip, held: Mask, points: Pt[], key?: string) => editClip(clip.id, () => reshapePath(base, index, held, points, sidesOf(frame)), key);

  const startDrag = (grip: MaskGrip) => (e: Press) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    stop.current?.();
    if (typeof grip === "object") {
      e.preventDefault();
      (e.currentTarget as HTMLElement).focus();
    }
    const at = (p: { clientX: number; clientY: number }): Pt => {
      const r = ref.current!.getBoundingClientRect();
      return [(p.clientX - r.left) / k, (p.clientY - r.top) / k];
    };
    const [base, from, key] = [saved, at(e), `${clip.id}:mask:${index}:${Date.now()}`];
    const { snap } = useEditor.getState();
    const before = findClip(snap!.project, clip.id)!.clip;
    let latest = { clientX: e.clientX, clientY: e.clientY, shiftKey: e.shiftKey };
    let raf = 0;
    let last: Promise<unknown> | null = null;
    const apply = () => {
      raf = 0;
      if (!ref.current) return;
      const to = at(latest);
      const tol = Math.hypot(to[0] - from[0], to[1] - from[1]) * k < SNAP ? 0 : SNAP / k;
      const next = dragMask(frame, base, grip, from, to, tol, latest.shiftKey);
      setLive({ mask: next, grip });
      const { x, y, width, height, rotation, feather } = next;
      last = typeof grip === "object" ? reshape(before, base, pathPoints(frame, base, grip.point, from, to), key) : setClipTransform(clip.id, (t) => maskValues(t, index, { x, y, width, height, rotation, feather }, flipsOf(before)), key);
    };
    const end = () => {
      cancelAnimationFrame(raf);
      stop.current = null;
      if (!last) return setLive(null);
      setLive((l) => l && { ...l, grip: null });
      void last.finally(() => ref.current && setLive(null));
    };
    const unfollow = followPointer({
      move: (ev) => {
        latest = ev;
        if (!raf) raf = requestAnimationFrame(apply);
      },
      up: () => {
        const pending = raf !== 0;
        cancelAnimationFrame(raf);
        if (pending) apply();
        end();
      },
      cancel: end,
    });
    stop.current = () => {
      unfollow();
      cancelAnimationFrame(raf);
      stop.current = null;
    };
  };

  const points = (mask.points ?? []) as Pt[];
  const removePoint = (i: number) => {
    if (points.length <= 3) return;
    wanted.current = Math.min(i, points.length - 2);
    void reshape(clip, saved, points.filter((_, j) => j !== i));
  };
  const insertPoint = (i: number) => {
    wanted.current = i + 1;
    void reshape(clip, saved, [...points.slice(0, i + 1), between(points[i], points[(i + 1) % points.length]), ...points.slice(i + 1)]);
  };
  const onPointKey = (i: number) => (e: KeyboardEvent) => {
    const step = e.shiftKey ? NUDGE * 10 : NUDGE;
    const by = ({ ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] } as Record<string, Pt>)[e.key];
    if (by) {
      const [hw, hh] = maskHalf(screen, mask);
      const at = maskPoint(screen, mask, [(2 * points[i][0] - 1) * hw, (2 * points[i][1] - 1) * hh]);
      const [x, y] = alongMask([at[0] + by[0] * width, at[1] + by[1] * width], screen, mask);
      void reshape(clip, saved, points.map((p, j) => (j === i ? [x / hw / 2 + 0.5, y / hh / 2 + 0.5] : p)), `${clip.id}:mask:${index}:point:${i}`);
    } else if (e.key === "Delete" || e.key === "Backspace") removePoint(i);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  const pad = HANDLE / 2 + 1;
  const pin = ([x, y]: Pt, room = pad): Pt => [Math.max(room - bleed.x, Math.min(width + bleed.x - room, x)), Math.max(room - bleed.y, Math.min(height + bleed.y - room, y))];
  const [hw, hh] = maskHalf(screen, mask);
  const [bx, by] = [hw + (path ? PATH_PAD : 0), (hasHeight(mask.kind) ? hh : 0) + (path ? PATH_PAD : 0)];
  const on = (p: Pt) => maskPoint(screen, mask, p);
  const { closed, lines } = maskOutline(screen, mask);
  const [turn, soft] = [pin(on([0, -by - GAP]), DISC / 2 + 1), pin(on([0, by + GAP + (mask.feather * Math.min(...sidesOf(screen))) / 2]), DISC / 2 + 1)];
  const angle = angleOf(screen[0], screen[1]) + mask.rotation;
  const clipId = `mask-frame-${clip.id}`;
  const bars = [
    ...(hasWidth(mask.kind) && !path ? [{ grip: "width" as const, at: [-hw, 0] as Pt }, { grip: "width" as const, at: [hw, 0] as Pt }] : []),
    ...(hasHeight(mask.kind) && !path ? [{ grip: "height" as const, at: [0, -hh] as Pt }, { grip: "height" as const, at: [0, hh] as Pt }] : []),
  ].filter(({ grip }) => !hasWidth(mask.kind) || (grip === "width" ? 2 * hh : 2 * hw) >= BAR + 2 * HANDLE + 8);

  return (
    <div ref={ref} className="pointer-events-none absolute inset-0" data-testid="mask-overlay">
      <svg className="absolute inset-0 overflow-visible" width={width} height={height}>
        <clipPath id={clipId}>
          <polygon points={asPoints(screen)} />
        </clipPath>
        <g clipPath={closed ? undefined : `url(#${clipId})`}>
          {closed ? (
            <polygon data-mask-body points={asPoints(lines[0])} fill="transparent" fillRule="evenodd" className="pointer-events-auto cursor-move" onPointerDown={startDrag("move")} />
          ) : lines.length === 2 ? (
            <polygon data-mask-body points={asPoints([...lines[0], ...[...lines[1]].reverse()])} fill="transparent" className="pointer-events-auto cursor-move" onPointerDown={startDrag("move")} />
          ) : (
            <polyline data-mask-body points={asPoints(lines[0])} fill="none" stroke="transparent" strokeWidth={24} className="pointer-events-auto cursor-move" onPointerDown={startDrag("move")} />
          )}
          {[{ stroke: "black", strokeOpacity: 0.55, strokeWidth: 3 }, { stroke: "var(--color-fg)", strokeWidth: 1.5 }].map((look, i) =>
            lines.map((line, j) => (closed ? <polygon key={`${i}${j}`} data-mask-edge={i ? mask.kind : undefined} points={asPoints(line)} fill="none" {...look} /> : <polyline key={`${i}${j}`} data-mask-edge={i ? mask.kind : undefined} points={asPoints(line)} fill="none" {...look} />)),
          )}
        </g>
        {closed && mask.kind !== "rectangle" && <polygon points={asPoints(([[-bx, -by], [bx, -by], [bx, by], [-bx, by]] as Pt[]).map(on))} fill="none" stroke="var(--color-fg)" strokeOpacity={0.6} strokeWidth={1} strokeDasharray="4 4" />}
        {[
          [on([0, -by]), turn],
          [on([0, by]), soft],
        ].map(([[x1, y1], [x2, y2]], i) => (
          <line key={i} x1={x1} y1={y1} x2={x2} y2={y2} stroke="var(--color-fg)" strokeWidth={1} strokeOpacity={0.8} />
        ))}
        {live?.grip === "move" &&
          [mask.x === 0 && [between(screen[0], screen[1]), between(screen[3], screen[2])], mask.y === 0 && [between(screen[0], screen[3]), between(screen[1], screen[2])]].map(
            (guide, i) =>
              guide && (
                <g key={i} data-mask-guide={i ? "y" : "x"}>
                  <polyline points={asPoints(guide)} stroke="black" strokeOpacity={0.55} strokeWidth={3} />
                  <polyline points={asPoints(guide)} stroke="var(--color-warn)" strokeWidth={1} />
                </g>
              ),
          )}
      </svg>
      {hasWidth(mask.kind) &&
        ([[-bx, -by], [bx, -by], [bx, by], [-bx, by]] as Pt[]).map((corner, i) => {
          const [x, y] = pin(on(corner));
          return <div key={i} role="presentation" title="Drag to size the mask" data-mask-handle="corner" onPointerDown={startDrag("corner")} className="pointer-events-auto absolute rounded-[2px] border border-black/60 bg-fg" style={{ left: x - HANDLE / 2, top: y - HANDLE / 2, width: HANDLE, height: HANDLE, cursor: i % 2 === 0 ? "nwse-resize" : "nesw-resize" }} />;
        })}
      {bars.map(({ grip, at }, i) => {
        const [x, y] = pin(on(at));
        return (
          <div
            key={i}
            role="presentation"
            title={grip === "width" ? "Drag to change the width" : `Drag to change the ${hasWidth(mask.kind) ? "height" : "thickness"}`}
            data-mask-handle={grip}
            onPointerDown={startDrag(grip)}
            className="pointer-events-auto absolute rounded-full border border-black/60 bg-fg"
            style={{ left: x - BAR / 2, top: y - 2.5, width: BAR, height: 5, transform: `rotate(${angle + (grip === "width" ? 90 : 0)}deg)`, cursor: grip === "width" ? "ew-resize" : "ns-resize" }}
          />
        );
      })}
      <Knob at={turn} title="Rotate the mask (Shift snaps to 15°)" grip="rotate" says={live?.grip === "rotate" ? `${Math.round(mask.rotation)}°` : null} onPointerDown={startDrag("rotate")}>
        <RotateCw size={11} strokeWidth={2.5} />
      </Knob>
      <Knob at={soft} title="Feather: drag away from the mask to soften its edge" grip="feather" says={live?.grip === "feather" ? `Feather ${Math.round(mask.feather * 100)} %` : null} onPointerDown={startDrag("feather")}>
        <Feather size={11} strokeWidth={2.5} />
      </Knob>
      {path &&
        points.map((point, i) => {
          const place = ([x, y]: Pt) => pin(on([(2 * x - 1) * hw, (2 * y - 1) * hh]));
          const [[x, y], [mx, my]] = [place(point), place(between(point, points[(i + 1) % points.length]))];
          return (
            <div key={i} className="contents">
              {points.length < LIMITS.maxMaskPoints && (
                <button type="button" data-mask-insert aria-label={`Add a point after point ${i + 1}`} title="Add a point here" onClick={() => insertPoint(i)} className="pointer-events-auto absolute flex size-3.5 items-center justify-center rounded-full border border-fg bg-black/75 text-fg shadow-[0_0_0_1px_rgb(0_0_0/.6)] hover:bg-fg hover:text-black" style={{ left: mx - 7, top: my - 7 }}>
                  <Plus size={9} strokeWidth={3} />
                </button>
              )}
              <button
                type="button"
                data-mask-point
                aria-label={`Point ${i + 1} of ${points.length}`}
                title={points.length > 3 ? "Drag or use the arrow keys to move it. Delete removes it" : "Drag or use the arrow keys to move it. A shape needs at least 3 points"}
                onPointerDown={startDrag({ point: i })}
                onKeyDown={onPointKey(i)}
                className="pointer-events-auto absolute cursor-move rounded-full border border-black/60 bg-fg"
                style={{ left: x - POINT / 2, top: y - POINT / 2, width: POINT, height: POINT }}
              />
            </div>
          );
        })}
    </div>
  );
}

const between = (a: Pt, b: Pt): Pt => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
const angleOf = (a: Pt, b: Pt) => (Math.atan2(b[1] - a[1], b[0] - a[0]) * 180) / Math.PI;

/** A round handle with what it does drawn in it, and while it is dragged the value it gives. */
function Knob({ at: [x, y], title, grip, says, onPointerDown, children }: { at: Pt; title: string; grip: string; says: string | null; onPointerDown: (e: Press) => void; children: ReactNode }) {
  return (
    <>
      <div role="presentation" title={title} data-mask-handle={grip} onPointerDown={onPointerDown} className={`pointer-events-auto absolute flex size-[18px] items-center justify-center rounded-full border border-black/60 bg-fg text-black ${grip === "rotate" ? "cursor-grab" : "cursor-ns-resize"}`} style={{ left: x - DISC / 2, top: y - DISC / 2 }}>
        {children}
      </div>
      {says && (
        <span className="tabular absolute rounded-md bg-black/75 px-1.5 py-0.5 text-[11px] font-medium whitespace-nowrap text-fg" style={{ left: x + 14, top: y - 9 }}>
          {says}
        </span>
      )}
    </>
  );
}
