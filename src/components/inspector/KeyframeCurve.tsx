import { useCallback, useRef } from "react";
import { savedCurves, useCopiedCurve } from "../../lib/curves";
import { CURVE_REACH, EASES, curveOf, moveHandle, sameEase, withEase, withEaseEverywhere } from "../../lib/keyframes";
import { releaseSweep, sweepMove, useSweep } from "../../lib/moveSweep";
import { editClip } from "../../lib/store";
import type { Clip, Ease } from "../../lib/types";
import { Button, Disclosure, NumberInput, Segmented } from "../ui";
import { CurveEditor, CurveShape } from "./CurveEditor";
import { OwnTiles } from "./OwnTiles";
import { useFold } from "./folds";

const oneDecimal = (v: number) => String(Math.round(v * 10) / 10);

/**
 * How the clip moves from the keyframe at `index` to the next one: the presets in one row, and folded under them the
 * curve itself, its numbers, Copy and Paste and the user's own curves. Every change shows the move in the preview.
 */
export function KeyframeCurve({ clip, index: at }: { clip: Clip; index: number }) {
  // While a move is shown the playhead runs along it; the controls stay on that move.
  const swept = useSweep((s) => (s.clipId === clip.id ? clip.keyframes.findIndex((k) => k.tUs === s.tUs) : -1));
  const index = swept >= 0 && swept < clip.keyframes.length - 1 ? swept : at;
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

  const set = (next: Ease, key?: string) => {
    void editClip(
      clip.id,
      (c) => {
        const keyframes = withEase(c, tUs, next);
        return keyframes && { type: "setKeyframes", clipId: c.id, keyframes };
      },
      key && `${clip.id}:${tUs}:${key}`,
    );
    if (!key?.startsWith("curve-drag")) sweepMove(clip, tUs);
  };
  const everywhere = () =>
    void editClip(clip.id, (c) => {
      const keyframes = withEaseEverywhere(c, ease);
      return keyframes && { type: "setKeyframes", clipId: c.id, keyframes };
    });
  const drag = useCallback(() => sweepMove(clip, tUs, true), [clip, tUs]);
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
            const [x, y] = axis === 0 ? [v / 100, curve[end * 2 + 1]] : [curve[end * 2], v / 100];
            set({ curve: moveHandle(curve, end, x, y) }, `curve-number:${end}:${axis}`);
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
      <Disclosure flush title="Curve" summary={fold.summary} set={fold.set} open={fold.open} onToggle={toggle}>
        <CurveEditor key={`${clip.id}:${tUs}`} clip={clip} index={index} onChange={(next, key) => set({ curve: next }, key)} onDrag={drag} onRelease={releaseSweep} />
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
          <Button className="h-7 flex-1 px-2 text-[12px]" onClick={() => useCopiedCurve.setState({ ease })}>
            Copy
          </Button>
          <Button className="h-7 flex-1 px-2 text-[12px]" disabled={!copied || sameEase(copied, ease)} disabledReason={copied ? "This is the copied curve" : "Copy a curve first"} onClick={() => copied && set(copied)}>
            Paste
          </Button>
          <Button
            className="h-7 flex-[2] px-2 text-[12px]"
            disabled={same}
            disabledReason={clip.keyframes.length === 2 ? "The clip has only these two keyframes" : "Every keyframe has this curve"}
            onClick={everywhere}
          >
            Use on all keyframes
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
