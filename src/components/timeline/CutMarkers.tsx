import { memo, useEffect, useRef, useState } from "react";
import { AlertTriangle, ChevronsLeftRight, Plus, Puzzle } from "lucide-react";
import { AI_EDITING, addTransition, mainClips, mainCuts, openCut, transitionLabel, useEditor, useLockWhy } from "../../lib/store";
import { US, formatDuration } from "../../lib/time";
import { useEffectIssues } from "../../lib/plugins";
import { useKeyLabels } from "../../lib/keys";
import type { Project } from "../../lib/types";
import { TRANSITION_ICONS } from "../panel/TransitionsTab";

const NEAR_PX = 12;
const MARKER_ROOM_PX = 32;

export const CutMarkers = memo(function CutMarkers({
  project,
  zoom,
  locked,
  visible,
  selection,
  onTrim,
}: {
  project: Project;
  zoom: number;
  locked: boolean;
  visible: [number, number];
  selection: string[];
  onTrim: (e: React.PointerEvent, clipId: string, edge: "trimL" | "trimR") => void;
}) {
  const cut = useEditor((s) => s.cut);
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
      if (e.buttons) return;
      const r = lane.getBoundingClientRect();
      const x = e.clientX - r.left;
      let found: string | null = null;
      let best = NEAR_PX;
      if (Math.abs(e.clientY - r.top - r.height / 2) <= NEAR_PX)
        for (const c of cuts) {
          const d = Math.abs((c.atUs / US) * zoom - x);
          if (d <= best) [best, found] = [d, c.clipId];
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

  const lockWhy = useLockWhy();
  const issues = useEffectIssues((s) => s.issues);
  const missing = issues.filter((i) => i.transition && !i.installed && !i.slow).flatMap((i) => i.clipIds);
  const focusAt = lastFocused === null ? -1 : cuts.findIndex((c) => c.clipId === lastFocused);
  // Only the cuts in view, and those Tab goes to next: the first and the last one and the neighbours of the one it was on last.
  const tabbed = (i: number) => i === 0 || i === cuts.length - 1 || (focusAt >= 0 && Math.abs(i - focusAt) <= 1);
  return (
    <>
      <span ref={anchor} hidden />
      {cuts.map((c, i) => {
        const x = (c.atUs / US) * zoom;
        const [before, after] = [clips[i], clips[i + 1]];
        const reach = Math.max(MARKER_ROOM_PX, (((c.transition?.durationUs ?? 0) / US) * zoom) / 2);
        if (!tabbed(i) && (x + reach < visible[0] || x - reach > visible[1])) return null;
        const roomy = (Math.min(before.durationUs, after.durationUs) / US) * zoom >= MARKER_ROOM_PX;
        const t = c.transition;
        const shown = near === c.clipId && !t && !locked;
        const on = cut === c.clipId;
        const handles = !on && (selection.includes(before.id) || selection.includes(after.id));
        const quiet = (!t && !roomy) || (handles && near !== c.clipId);
        const Icon = missing.includes(c.clipId) ? AlertTriangle : t ? (t.look ? Puzzle : TRANSITION_ICONS[t.kind]) : shown ? Plus : ChevronsLeftRight;
        const name = t ? transitionLabel(t) : null;
        return (
          <div key={c.clipId}>
            {t && (
              <div
                className={`pointer-events-none absolute inset-y-0 rounded-[7px] bg-black/45 ${handles ? "z-[5]" : "z-[15]"} ${on ? "border-2 border-accent" : "border border-white/40"}`}
                style={{ left: x - ((t.durationUs / US) * zoom) / 2, width: (t.durationUs / US) * zoom }}
              />
            )}
            <button
              type="button"
              data-cut={c.clipId}
              data-cut-icon={t ? t.kind : shown ? "add" : "cut"}
              aria-label={t ? `${name} transition, ${formatDuration(t.durationUs)}` : "Add transition"}
              title={t ? `${name} · ${formatDuration(t.durationUs)}${missing.includes(c.clipId) ? " · not drawn on this computer" : ""}` : locked ? (lockWhy ?? AI_EDITING) : withKey("Add a Dissolve", "addTransition")}
              aria-pressed={on}
              aria-disabled={(locked && !t) || undefined}
              onFocus={() => setLastFocused(c.clipId)}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                const r = e.currentTarget.getBoundingClientRect();
                onTrim(e, e.clientX < r.left + r.width / 2 ? before.id : after.id, e.clientX < r.left + r.width / 2 ? "trimR" : "trimL");
              }}
              onClick={() => {
                if (t) openCut(c.clipId);
                else if (!locked) void addTransition(c.clipId);
              }}
              className={`absolute top-1/2 z-20 flex size-4 -translate-x-1/2 -translate-y-1/2 cursor-ew-resize items-center justify-center rounded-[5px] border transition-[background-color,border-color,opacity] duration-[120ms] ease-out ${
                t ? (on ? "border-accent bg-accent text-black" : "border-black/40 bg-fg text-black hover:bg-white") : `bg-panel/95 text-fg ${shown ? "border-white/60" : "border-white/30"}`
              } ${quiet ? "pointer-events-none opacity-0 focus-visible:opacity-100" : ""}`}
              style={{ left: x }}
            >
              <Icon size={10} />
            </button>
          </div>
        );
      })}
    </>
  );
});
