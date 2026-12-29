import { useLayoutEffect, useRef, type Ref } from "react";
import type { WelcomeStep } from "../../lib/welcome";
import { EDGES, type Layout } from "./layout";
import { play } from "./motion";
import { passedAt, playheadFrames, OPENING_MS } from "./Opening";
import { stripFrames } from "./scene";

const FRAME_W = 120;
const RULER = 26;
const CLIP_H = 72;
const SECONDS = [0, 1, 2, 3, 4, 5];
/** The question each clip carries the answer of; the last clip is the person's own video. */
export const CLIP_STEPS: WelcomeStep[] = ["editor", "keys", "ai", "account", "improve"];

/** The timeline under the take: the ruler, the jump's frames split at every cut made so far, and each answer on its clip. */
export function Strip({
  l,
  cuts,
  cut,
  labels,
  opening,
  goTo,
  playhead,
  ref,
}: {
  l: Layout;
  /** How many cuts were made. */
  cuts: number;
  /** The cut the playhead stands at. */
  cut: number;
  labels: (string | null)[];
  opening: boolean;
  goTo: ((step: WelcomeStep) => void) | null;
  playhead: Ref<HTMLDivElement>;
  ref: Ref<HTMLDivElement>;
}) {
  const ends = [0, ...EDGES.slice(1, cuts + 1), EDGES[6]].map((e) => Math.round(l.stripX(e)));
  const clips = ends.slice(1).map((to, i) => {
    const from = ends[i];
    const frames = [];
    for (let x = Math.floor(from / FRAME_W) * FRAME_W; x < to; x += FRAME_W) {
      const middle = (Math.max(x, from) + Math.min(x + FRAME_W, to)) / 2;
      frames.push({ x, pose: Math.max(0, Math.min(5, EDGES.findLastIndex((e) => l.stripX(e) <= middle))) });
    }
    return { from: from + (i ? 2 : 0), to: to - (i < cuts ? 2 : 0), frames };
  });
  const film = useRef<HTMLDivElement>(null);
  const head = useRef<HTMLDivElement>(null);
  const layout = useRef(l);
  layout.current = l;
  useLayoutEffect(() => {
    if (!opening) return;
    const { stripX, w } = layout.current;
    film.current?.querySelectorAll<HTMLElement>("[data-frame]").forEach((el) => {
      play(el, [{ opacity: 0 }, { opacity: 0 }], { duration: Math.max(1, passedAt((Number(el.dataset.frame) / w) * 1440)), easing: "linear" });
    });
    play(head.current, playheadFrames(stripX, EDGES[1]), { duration: OPENING_MS, easing: "linear" });
  }, [opening]);

  return (
    <div ref={ref} data-strip className="absolute inset-x-0 overflow-hidden" style={{ top: l.strip, height: RULER + CLIP_H }}>
      <div aria-hidden className="absolute inset-0">
        {Array.from({ length: 60 }, (_, i) => (
          <span key={i} className={`absolute w-px ${i % 10 ? "top-[11px] h-1 bg-white/15" : "top-1 h-3 bg-white/30"}`} style={{ left: (i * l.w) / 60 }} />
        ))}
        {SECONDS.map((s) => (
          <span key={s} className="absolute top-0.5 font-mono text-[11px] leading-[14px] text-muted" style={{ left: (s * l.w) / 6 + 6 }}>
            00:0{s}
          </span>
        ))}
      </div>
      <div ref={film} className="absolute inset-x-0" style={{ top: RULER, height: CLIP_H }}>
        {clips.map(({ from, to, frames }, i) => (
          <div key={i} aria-hidden className="absolute top-0 overflow-hidden rounded-[6px]" style={{ left: from, width: to - from, height: CLIP_H }}>
            {frames.map(({ x, pose }) => (
              <div key={x} data-frame={x} className="absolute top-0 bg-[length:600%_100%]" style={{ left: x - from, width: FRAME_W, height: CLIP_H, backgroundImage: `url(${stripFrames})`, backgroundPositionX: `${pose * 20}%` }} />
            ))}
          </div>
        ))}
        {labels.map((label, i) => {
          if (!label) return null;
          const [from, to] = [Math.round(l.stripX(EDGES[i])) + (i ? 2 : 0), Math.round(l.stripX(EDGES[i + 1])) - 2];
          const step = CLIP_STEPS[i];
          const name = (
            <span data-label className="wel-label absolute top-2 left-2 max-w-[calc(100%-16px)] truncate rounded-[6px] bg-black/70 px-2 py-1 text-[12px] leading-[15px] font-semibold text-white">
              {label}
            </span>
          );
          return step && goTo ? (
            <button
              key={i}
              type="button"
              data-clip={step}
              aria-label={`${label}. Go back to this question`}
              onClick={() => goTo(step)}
              className="absolute top-0 rounded-[6px] text-left focus-visible:-outline-offset-2 hover:[&_[data-label]]:bg-black/85"
              style={{ left: from, width: to - from, height: CLIP_H }}
            >
              {name}
            </button>
          ) : (
            <div key={i} data-clip={step ?? "video"} className="absolute top-0" style={{ left: from, width: to - from, height: CLIP_H }}>
              {name}
            </div>
          );
        })}
      </div>
      <div
        ref={(el) => {
          head.current = el;
          if (typeof playhead === "function") playhead(el);
          else if (playhead) playhead.current = el;
        }}
        aria-hidden
        data-playhead
        className="pointer-events-none absolute inset-y-0 left-0"
        style={{ transform: `translate3d(${l.stripX(EDGES[cut + 1])}px, 0, 0)` }}
      >
        <span className="absolute inset-y-0 -left-px w-0.5 bg-playhead" />
        <svg width={14} height={18} className="absolute top-0 -left-[7px]">
          <path d="M3 0H11Q14 0 14 3V10L7 18L0 10V3Q0 0 3 0Z" fill="#ff694d" />
        </svg>
      </div>
    </div>
  );
}
