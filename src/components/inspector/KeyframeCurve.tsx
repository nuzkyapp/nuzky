import { useRef, useState } from "react";
import { savedCurves, useCopiedCurve } from "../../lib/curves";
import { CURVE_REACH, EASES, curveOf, moveHandle, sameEase, withEase, withEaseEverywhere } from "../../lib/keyframes";
import { releaseSweep, sweepMove } from "../../lib/moveSweep";
import { editClip } from "../../lib/store";
import type { Clip, Ease } from "../../lib/types";
import { Button, Disclosure, NumberInput, Segmented } from "../ui";
import { CurveEditor, CurveShape } from "./CurveEditor";
import { OwnTiles } from "./OwnTiles";
import { useFold } from "./folds";

const oneDecimal = (v: number) => String(Math.round(v * 10) / 10);

/**
 * How the clip moves from the keyframe at `index` to the next one: the presets in one row and Use on all moves, and folded
 * under them the curve itself, its numbers, Copy and Paste and the user's own curves. Every change shows the move in the preview.
 */
export function KeyframeCurve({ clip, index }: { clip: Clip; index: number }) {
  const { ease, tUs } = clip.keyframes[index];
  const copied = useCopiedCurve((s) => s.ease);
  const saved = savedCurves.useItems();
  const curve = curveOf(ease);
  const own = typeof ease === "object";
  const name = own ? (saved.find((c) => sameEase({ curve: c.curve }, ease))?.name ?? "Custom") : "";
  const fold = useFold("curve", own ? name : "Your own shape, overshoot", own);
  const same = withEaseEverywhere(clip, ease) === null;
  const box = useRef<HTMLDivElement>(null);
  // In a low window the curve would open below the pane's edge.
  const toggle = () => {
    fold.onToggle();
    requestAnimationFrame(() => box.current?.querySelector("[data-curve-editor]")?.scrollIntoView({ block: "nearest" }));
  };

  const [justCopied, setJustCopied] = useState(false);
  const copy = () => {
    useCopiedCurve.setState({ ease });
    setJustCopied(true);
    setTimeout(() => setJustCopied(false), 1500);
  };

  /** `next` gives the curve from the one the move has when the edit runs, so a change made just before stays. */
  const change = (next: (now: Ease) => Ease, key?: string) =>
    editClip(
      clip.id,
      (c) => {
        const now = c.keyframes.find((k) => k.tUs === tUs);
        const keyframes = now && withEase(c, tUs, next(now.ease));
        return keyframes ? { type: "setKeyframes", clipId: c.id, keyframes } : null;
      },
      key && `${clip.id}:${tUs}:${key}`,
    );
  const set = (next: Ease) => {
    void change(() => next);
    sweepMove(clip, tUs);
  };
  const everywhere = () =>
    void editClip(clip.id, (c) => {
      const keyframes = withEaseEverywhere(c, c.keyframes.find((k) => k.tUs === tUs)?.ease ?? ease);
      return keyframes && { type: "setKeyframes", clipId: c.id, keyframes };
    });
  const number = (end: 0 | 1, axis: 0 | 1) => {
    const value = curve[end * 2 + axis];
    const [min, max] = axis === 0 ? [0, 1] : CURVE_REACH;
    const what = `${end === 0 ? "Start" : "End"} handle ${axis === 0 ? "time" : "progress"}`;
    return (
      <span className="relative flex items-center">
        <NumberInput
          label={what}
          value={value * 100}
          min={min * 100}
          max={max * 100}
          step={1}
          format={oneDecimal}
          className="w-full pr-[18px]"
          onChange={(v) => {
            void change((now) => {
              const c = curveOf(now);
              return { curve: axis === 0 ? moveHandle(c, end, v / 100, c[end * 2 + 1]) : moveHandle(c, end, c[end * 2], v / 100) };
            }, `curve-number:${end}:${axis}`);
            sweepMove(clip, tUs);
          }}
        />
        <span aria-hidden className="pointer-events-none absolute right-1.5 text-[11px] text-muted">
          %
        </span>
      </span>
    );
  };

  return (
    <div ref={box} data-curve-controls className={`flex flex-col gap-1 ${fold.open ? "mb-1 border-b border-white/[.06] pb-3.5" : ""}`}>
      <Segmented
        label={`Curve from keyframe ${index + 1} to ${index + 2}`}
        value={own ? null : ease}
        onChange={(id) => set(id)}
        compact
        options={EASES}
      />
      {clip.keyframes.length > 2 && (
        <Button className="mt-1 h-7 text-[12px]" disabled={same} disabledReason="Every move has this curve" onClick={everywhere}>
          Use on all moves
        </Button>
      )}
      <Disclosure flush title="Curve" summary={fold.summary} set={fold.set} open={fold.open} onToggle={toggle}>
        <CurveEditor
          key={`${clip.id}:${tUs}`}
          clip={clip}
          index={index}
          onMove={(end, x, y, key, held) => {
            const done = change((now) => ({ curve: moveHandle(curveOf(now), end, x, y) }), key);
            sweepMove(clip, tUs, held);
            return done;
          }}
          onRelease={releaseSweep}
        />
        <div className="grid grid-cols-[1fr_72px_72px] items-center gap-x-2 gap-y-1.5 text-[12px] text-muted">
          <span />
          <span aria-hidden className="text-right">
            Time
          </span>
          <span aria-hidden className="text-right">
            Progress
          </span>
          <span>Start handle</span>
          {number(0, 0)}
          {number(0, 1)}
          <span>End handle</span>
          {number(1, 0)}
          {number(1, 1)}
        </div>
        <div className="flex gap-1.5">
          <Button className="h-7 flex-1 px-2 text-[12px]" onClick={copy}>
            {justCopied ? "Copied" : "Copy"}
          </Button>
          <Button className="h-7 flex-1 px-2 text-[12px]" disabled={!copied || sameEase(copied, ease)} disabledReason={copied ? "This is the copied curve" : "Copy a curve first"} onClick={() => copied && set(copied)}>
            Paste
          </Button>
        </div>
        <OwnTiles
          list={savedCurves}
          title="My curves"
          add="Save this curve"
          noAdd={own ? null : "Shape the curve first, the presets are always at hand"}
          short
          selected={(c) => sameEase({ curve: c.curve }, ease)}
          onPick={(c) => set({ curve: c.curve })}
          onSave={(n) => savedCurves.save({ name: n, curve })}
          draw={(c) => <CurveShape curve={c.curve} />}
        />
      </Disclosure>
    </div>
  );
}
