import { memo, useEffect, useRef, useState } from "react";
import { AlertTriangle, Plus, Puzzle } from "lucide-react";
import { addTransition, mainClips, mainCuts, openCut, transitionLabel, useEditor } from "../../lib/store";
import { US, formatDuration } from "../../lib/time";
import { useEffectIssues } from "../../lib/plugins";
import { useKeyLabels } from "../../lib/keys";
import type { Project } from "../../lib/types";
import { TRANSITION_ICONS } from "../panel/TransitionsTab";

const NEAR_PX = 12;
/** Narrower clips beside an empty cut leave its dot out, so a talking head cut into many pieces stays calm. */
const DOT_ROOM_PX = 24;

/**
 * A square on every main-track cut with a transition. An empty cut shows a dot, and "+" (adds a Dissolve) near the
 * pointer or with focus. Either opens the cut in the Transitions tab.
 */
export const CutMarkers = memo(function CutMarkers({ project, zoom, locked, visible }: { project: Project; zoom: number; locked: boolean; visible: [number, number] }) {
  const selected = useEditor((s) => s.cut);
  const { withKey } = useKeyLabels();
  const cuts = mainCuts(project);
  const clips = mainClips(project);
  const anchor = useRef<HTMLSpanElement>(null);
  const [near, setNear] = useState<string | null>(null);
  const [lastFocused, setLastFocused] = useState<string | null>(null);

  useEffect(() => {
    const lane = anchor.current?.parentElement;
    if (!lane) return;
    const move = (e: PointerEvent) => {
      // A press keeps what shows, so a click on "+" that jitters still lands on it.
      if (e.buttons) return;
      const x = e.clientX - lane.getBoundingClientRect().left;
      let found: string | null = null;
      let best = NEAR_PX;
      for (const cut of cuts) {
        const d = Math.abs((cut.atUs / US) * zoom - x);
        if (d <= best) [best, found] = [d, cut.clipId];
      }
      setNear(found);
    };
    const leave = () => setNear(null);
    lane.addEventListener("pointermove", move);
    lane.addEventListener("pointerleave", leave);
    return () => {
      lane.removeEventListener("pointermove", move);
      lane.removeEventListener("pointerleave", leave);
    };
  }, [cuts, zoom]);

  const issues = useEffectIssues((s) => s.issues);
  const missing = issues.filter((i) => i.transition && !i.installed && !i.slow).flatMap((i) => i.clipIds);
  const focusAt = lastFocused === null ? -1 : cuts.findIndex((c) => c.clipId === lastFocused);
  // Only the cuts in view, and those Tab goes to next: the first and the last one and the neighbours of the one it was on last.
  const tabbed = (i: number) => i === 0 || i === cuts.length - 1 || (focusAt >= 0 && Math.abs(i - focusAt) <= 1);
  return (
    <>
      <span ref={anchor} hidden />
      {cuts.map((cut, i) => {
        const x = (cut.atUs / US) * zoom;
        const reach = Math.max(DOT_ROOM_PX, (((cut.transition?.durationUs ?? 0) / US) * zoom) / 2);
        if (!tabbed(i) && (x + reach < visible[0] || x - reach > visible[1])) return null;
        const roomy = (Math.min(clips[i].durationUs, clips[i + 1].durationUs) / US) * zoom >= DOT_ROOM_PX;
        const shown = near === cut.clipId;
        const t = cut.transition;
        const Icon = missing.includes(cut.clipId) ? AlertTriangle : t ? (t.look ? Puzzle : TRANSITION_ICONS[t.kind]) : Plus;
        const name = t ? transitionLabel(t) : null;
        const on = selected === cut.clipId;
        return (
          <div key={cut.clipId}>
            {t && (
              <div
                className={`pointer-events-none absolute inset-y-1 z-[15] rounded-[7px] bg-black/45 ${on ? "border-2 border-accent" : "border border-white/40"}`}
                style={{ left: x - ((t.durationUs / US) * zoom) / 2, width: (t.durationUs / US) * zoom }}
              />
            )}
            <button
              type="button"
              data-cut={cut.clipId}
              aria-label={t ? `${name} transition, ${formatDuration(t.durationUs)}` : "Add transition"}
              title={t ? `${name} · ${formatDuration(t.durationUs)}${missing.includes(cut.clipId) ? " · not drawn on this computer" : ""}` : locked ? "Add transition: the AI is editing" : withKey("Add a Dissolve", "addTransition")}
              aria-pressed={on}
              aria-disabled={(locked && !t) || undefined}
              onFocus={() => setLastFocused(cut.clipId)}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => {
                if (t) openCut(cut.clipId);
                else if (!locked) void addTransition(cut.clipId);
              }}
              // On the clips' top edge, covering only the top corner of the trim edges; 2 px lower than centred, so the
              // sticky ruler never hides its top on the first track.
              // A crisp dark edge instead of a soft shadow: there is one per cut.
              className={`absolute -top-0.5 z-20 flex h-4 w-4 -translate-x-1/2 items-center justify-center rounded-[5px] border transition-[background-color,border-color,opacity] duration-[120ms] ease-out aria-disabled:cursor-not-allowed ${
                t
                  ? on
                    ? "border-accent bg-accent text-black"
                    : "border-black/40 bg-fg text-black hover:bg-white"
                  : shown
                    ? "border-white/50 bg-[rgb(20_20_24/.9)] text-fg"
                    : `group pointer-events-none border-transparent text-fg focus-visible:border-white/50 focus-visible:bg-[rgb(20_20_24/.9)] ${roomy ? "" : "opacity-0 focus-visible:opacity-100"}`
              }`}
              style={{ left: x }}
            >
              {t || shown ? (
                <Icon size={10} />
              ) : (
                <>
                  <span data-cut-dot className="h-2 w-2 rounded-full border-[1.5px] border-white/60 bg-black/55 group-focus-visible:hidden" />
                  <Icon size={10} className="hidden group-focus-visible:block" />
                </>
              )}
            </button>
          </div>
        );
      })}
    </>
  );
});
