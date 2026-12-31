import { useLayoutEffect, useRef, useState } from "react";
import { CircleCheck, Undo2 } from "lucide-react";
import { ON_THIS_COMPUTER } from "../../lib/system";
import { play, playSampled, slowsDown } from "./motion";

/** A sentence cut into phrases: each phrase's width, its captions and the pause that stood after it, in px. */
const PHRASES = [
  { w: 88, words: ["This is", "run 3"], pause: 34 },
  { w: 42, words: ["today"], pause: 58 },
  { w: 105, words: ["and the", "snow is"], pause: 28 },
  { w: 54, words: ["perfect."], pause: 66 },
  { w: 105, words: ["Watch", "my edge"], pause: 40 },
  { w: 71, words: ["at the", "lip,"], pause: 52 },
  { w: 83, words: ["then", "let go."], pause: 0 },
];
const GAP = 6;
const TOTAL = PHRASES.reduce((sum, p) => sum + p.w, 0) + GAP * (PHRASES.length - 1);
const PAUSES = PHRASES.length - 1;
const CAPTIONS = PHRASES.flatMap((p) => p.words).length;
const HEIGHT = 44;

/** Bars of a voice, the same every time for a phrase. */
function voice(width: number, seed: number) {
  let s = seed * 7919 + 13;
  const next = () => (s = (s * 16807) % 2147483647) / 2147483647;
  const count = Math.floor((width - 12) / 4);
  return Array.from({ length: count }, (_, i) => {
    const t = i / Math.max(1, count - 1);
    const swell = Math.sin(Math.PI * Math.min(1, 0.12 + t * 0.88)) * 0.5 + Math.abs(Math.sin(t * 9 + seed)) * 0.5;
    return Math.max(3, Math.round((HEIGHT - 14) * (0.18 + 0.82 * swell * (0.45 + 0.55 * next()))));
  });
}
const VOICES = PHRASES.map((p, i) => voice(p.w, i + 2));

const CUT = { apart: 90, takes: 180 };
const CAPTION = { apart: 35, takes: 200 };
const CAPTIONS_AT = PAUSES * CUT.apart + 90;
const DONE_AT = CAPTIONS_AT + CAPTIONS * CAPTION.apart + 120;
const BACK_MS = 320;
/** How much of the pauses before phrase `i` is still there `t` ms into the cutting, in px. */
const pausesLeft = (i: number, t: number) => PHRASES.slice(0, i).reduce((sum, p, cut) => sum + p.pause * (1 - slowsDown((t - cut * CUT.apart) / CUT.takes)), 0);

/** What one message does: the pauses go one after another, captions come, and one Undo puts it all back. Without an AI the same timeline shows what Nuzky does by itself. It runs once `ready`, when the choice it shows is known, and not before the question stands at `inPlaceMs`; another choice starts it over. */
export function VoiceDemo({ alone, ready, inPlaceMs }: { alone: boolean; ready: boolean; inPlaceMs: number }) {
  const [undone, setUndone] = useState(false);
  const [shownFor, setShownFor] = useState(alone);
  if (shownFor !== alone) {
    setShownFor(alone);
    setUndone(false);
  }
  const edited = ready && !undone;
  const [standsAt] = useState(() => performance.now() + inPlaceMs);
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || !ready) return;
    const wait = Math.max(0, standsAt - performance.now());
    const runs: (Animation | null)[] = [];
    const part = (name: string) => el.querySelector(`[data-${name}]`);
    const run = (target: Element | null, ms: number, delay: number, at: (t: number) => Keyframe) => runs.push(playSampled(target, ms, at, delay));
    if (undone) {
      PHRASES.forEach((phrase, i) => {
        const all = pausesLeft(i, 0);
        run(part(`phrase="${i}"`), BACK_MS, 60, (t) => ({ transform: `translate3d(${all * slowsDown(t / BACK_MS)}px, 0, 0)` }));
        if (phrase.pause) run(part(`pause="${i}"`), BACK_MS, 60, (t) => ({ opacity: slowsDown(t / BACK_MS), transform: "none" }));
      });
      el.querySelectorAll("[data-caption]").forEach((c) => runs.push(play(c, [{ opacity: 1 }, { opacity: 0 }], { duration: 110, easing: "linear" })));
      runs.push(play(part("result"), [{ opacity: 0 }, { opacity: 1 }], { delay: BACK_MS, duration: 160, easing: "linear" }));
    } else {
      const cutting = PAUSES * CUT.apart + CUT.takes;
      PHRASES.forEach((phrase, i) => {
        run(part(`phrase="${i}"`), cutting, wait, (t) => ({ transform: `translate3d(${pausesLeft(i, t)}px, 0, 0)` }));
        if (phrase.pause) run(part(`pause="${i}"`), CUT.takes, wait + i * CUT.apart, (t) => ({ opacity: 1 - (t / CUT.takes) ** 2, transform: `scaleX(${1 - slowsDown(t / CUT.takes)})` }));
      });
      el.querySelectorAll("[data-caption]").forEach((c, i) =>
        runs.push(play(c, [{ opacity: 0, transform: "translateY(8px) scale(.94)" }, { opacity: 1, transform: "none" }], { delay: wait + CAPTIONS_AT + i * CAPTION.apart, duration: CAPTION.takes })),
      );
      runs.push(play(part("result"), [{ opacity: 0 }, { opacity: 1 }], { delay: wait + DONE_AT, duration: 160, easing: "linear" }));
    }
    return () => runs.forEach((a) => a?.cancel());
  }, [ready, undone, alone, standsAt]);
  let gone = 0;
  return (
    <div ref={box} data-demo className="flex flex-col gap-3.5">
      {!alone && (
        <div data-in className="flex justify-end">
          <p className="rounded-[14px] rounded-br-[4px] bg-[#26262a] px-3.5 py-[9px] text-[14px] leading-[1.4] text-fg">Cut the pauses and add captions</p>
        </div>
      )}
      <div data-in aria-hidden className="relative overflow-hidden" style={{ height: HEIGHT + 25 }}>
        {PHRASES.map((phrase, i) => {
          const left = PHRASES.slice(0, i).reduce((sum, p) => sum + p.w + GAP, 0);
          const at = gone;
          gone += phrase.pause;
          return (
            <div key={i} data-phrase={i} className="absolute top-0" style={{ left: `${(left / TOTAL) * 100}%`, width: `${(phrase.w / TOTAL) * 100}%`, transform: edited ? undefined : `translate3d(${at}px, 0, 0)` }}>
              <div className="flex h-[22px] gap-0.5">
                {phrase.words.map((word) => (
                  <span key={word} data-caption className="flex min-w-0 flex-auto items-center justify-center rounded-[5px] bg-clip-captions px-[3px] text-[12px] font-medium whitespace-nowrap text-fg" style={{ opacity: edited ? undefined : 0 }}>
                    {word}
                  </span>
                ))}
              </div>
              <div className="mt-[3px] flex items-center justify-center gap-0.5 overflow-hidden rounded-[5px] bg-clip-audio" style={{ height: HEIGHT }}>
                {VOICES[i].map((h, bar) => (
                  <span key={bar} className="w-0.5 shrink-0 rounded-px bg-[#4cc38a]" style={{ height: h }} />
                ))}
              </div>
              {phrase.pause > 0 && (
                <div data-pause={i} className="absolute bottom-0 left-full flex origin-left items-center overflow-hidden rounded-[5px] bg-[#0f3d27]" style={{ height: HEIGHT, width: phrase.pause, marginLeft: 3, opacity: edited ? 0 : undefined }}>
                  <span className="h-0.5 w-full bg-[#4cc38a]/35" />
                </div>
              )}
            </div>
          );
        })}
      </div>
      <div data-result className={`flex items-center gap-2 ${alone ? "min-h-[18px]" : "min-h-8"} ${ready ? "" : "invisible"}`}>
        {edited && <CircleCheck size={18} className="shrink-0 text-ok" />}
        <p role="status" className="min-w-0 flex-1 text-[14px] leading-[18px] font-semibold text-fg">
          {alone ? `Nuzky finds the pauses and writes the captions ${ON_THIS_COMPUTER}` : edited ? `Removed ${PAUSES} pauses, added ${CAPTIONS} captions` : "Every pause is back"}
        </p>
        {!alone && (
          <button type="button" onClick={() => setUndone(!undone)} className="wel-quiet flex h-8 shrink-0 items-center gap-1.5 rounded-full px-3.5 text-[13px] font-medium text-fg">
            <Undo2 size={14} className={edited ? undefined : "-scale-x-100"} />
            {edited ? "Undo" : "Redo"}
          </button>
        )}
      </div>
    </div>
  );
}
