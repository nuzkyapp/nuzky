import { useEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { ArrowDown, ArrowDownToLine, ArrowLeft, ArrowRight, ArrowUp, ArrowUpToLine, Ban, Blend, ChevronsDown, ChevronsLeft, ChevronsRight, ChevronsUp, Circle, Droplet, FastForward, Flame, Focus, Grid2x2, Moon, Rewind, RotateCw, Sun, Trash2, UnfoldHorizontal, Zap, ZoomIn, ZoomOut, type LucideIcon } from "lucide-react";
import { LIMITS } from "../../lib/limits";
import { DEFAULT_TRANSITION_US, TRANSITIONS } from "../../lib/presets";
import { applyToAllBlocker, applyTransitionToAll, deleteSelection, editClip, mainClips, mainCuts, transitionTarget, useEditor, type Cut } from "../../lib/store";
import { US, formatTime } from "../../lib/time";
import { effectOf, sameEffect, shownParam, withParam, type PluginEffect } from "../../lib/effects";
import { loadPlugins, plainDetail, pluginLooks, useEffectIssues, usePlugins } from "../../lib/plugins";
import { sameTransition } from "../../lib/transitions";
import type { Effect, EffectValue, TransitionKind } from "../../lib/types";
import { IssueRow } from "../inspector/IssueRow";
import { Control } from "../inspector/PluginInspector";
import { GalleryLink, SharedLooks } from "./SharedLooks";
import { useToastsAbove } from "../Toasts";
import { Button, PictureGrid, PresetTile, Slider } from "../ui";
import type { TileSource } from "../../lib/tiles";
import { transitionScene } from "../../lib/tileScenes";
import { useKeyLabels } from "../../lib/keys";

export const TRANSITION_ICONS: Record<TransitionKind, LucideIcon> = {
  dissolve: Blend,
  fadeBlack: Moon,
  fadeWhite: Sun,
  slideLeft: ArrowLeft,
  slideRight: ArrowRight,
  slideUp: ArrowUp,
  slideDown: ArrowDown,
  zoomIn: ZoomIn,
  zoomOut: ZoomOut,
  wipeLeft: ChevronsLeft,
  wipeRight: ChevronsRight,
  wipeUp: ChevronsUp,
  wipeDown: ChevronsDown,
  spin: RotateCw,
  blur: Droplet,
  circle: Circle,
  split: UnfoldHorizontal,
  crossZoom: Focus,
  whipLeft: Rewind,
  whipRight: FastForward,
  whipUp: ArrowUpToLine,
  whipDown: ArrowDownToLine,
  glitch: Zap,
  mosaic: Grid2x2,
  filmBurn: Flame,
};

/** Longest transition the cut allows: 2 s, and no longer than the shorter neighbouring clip. */
function useMaxTransitionUs(clipId: string) {
  const shortest = useEditor((s) => {
    const clips = s.snap ? mainClips(s.snap.project) : [];
    const i = clips.findIndex((c) => c.id === clipId);
    return i > 0 ? Math.min(clips[i - 1].durationUs, clips[i].durationUs) : LIMITS.maxTransitionUs;
  });
  return Math.max(100_000, Math.min(LIMITS.maxTransitionUs, shortest));
}

function DurationSlider({ valueUs, maxUs, onChange, title }: { valueUs: number; maxUs: number; onChange: (s: number) => void; title?: string }) {
  return <Slider label="Duration" value={valueUs / US} min={0.1} max={maxUs / US} step={0.1} unit="s" format={(v) => v.toFixed(1)} onChange={onChange} title={title} />;
}

/** Changes the length of the cut's current transition, whatever kind it has by then. */
function setTransitionDuration(clipId: string, seconds: number) {
  const durationUs = Math.round(seconds * US);
  return editClip(clipId, (c) => (c.transitionIn ? { type: "setTransition", clipId, transition: { ...c.transitionIn, durationUs } } : null), `${clipId}:transition-duration`);
}

/** Kind grid for one cut, in the Transitions tab, over a footer with its duration and Apply to all cuts. */
function TransitionEditor({ cut }: { cut: Cut }) {
  const edit = useEditor((s) => s.edit);
  const selectCut = useEditor((s) => s.selectCut);
  const [defaultUs, setDefaultUs] = useState(DEFAULT_TRANSITION_US);
  const maxUs = useMaxTransitionUs(cut.clipId);
  const durationUs = cut.transition?.durationUs ?? Math.min(defaultUs, maxUs);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const count = useEditor((s) => (s.snap ? mainCuts(s.snap.project).length : 0));
  const blocker = useEditor((s) => (s.snap ? applyToAllBlocker(s.snap.project, cut.clipId) : null));
  const list = useRef<HTMLDivElement>(null);
  const footer = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current?.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "nearest" });
  }, [cut.clipId]);
  // Toasts rise above the footer, so the one Apply shows never covers the button.
  useToastsAbove(footer);
  const revision = useEditor((s) => s.snap?.revision);
  const plugins = pluginLooks(
    usePlugins((s) => s.list),
    "transition",
  );
  useEffect(() => {
    if (!usePlugins.getState().list) void loadPlugins();
  }, []);
  const picture = (kind: TransitionKind, look?: Effect): TileSource => ({
    key: `transition ${epoch} ${revision} ${cut.clipId} ${kind} ${durationUs}${look ? ` ${look.plugin}/${look.effect} ${look.version}` : ""}`,
    scene: () => transitionScene(cut.clipId, cut.atUs, kind, durationUs, look),
  });

  const apply = (kind: TransitionKind | null, look?: Effect) => {
    edit({ type: "setTransition", clipId: cut.clipId, transition: kind ? { kind, durationUs, look } : null });
    selectCut(kind ? cut.clipId : null);
  };
  // A computer without the plugin dissolves instead.
  const applyLook = (e: PluginEffect) => apply("dissolve", effectOf(e));
  const isOn = (kind: TransitionKind, look?: Effect) => sameTransition(cut.transition, { kind, look });
  const setDuration = (s: number) => {
    if (cut.transition) setTransitionDuration(cut.clipId, s);
    else setDefaultUs(Math.round(s * US));
  };

  return (
    <>
      <div ref={list} className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-3.5">
        <div className="flex min-h-6 items-center justify-between gap-2">
          <p className="tabular text-[12px] text-muted">
            Cut at <span className="text-fg">{formatTime(cut.atUs)}</span>
          </p>
          <GalleryLink />
        </div>
        <PictureGrid dense>
          <PresetTile label="None" selected={!cut.transition} onClick={() => apply(null)} title="No transition (hard cut)" canvas>
            <span className="absolute inset-0 flex items-center justify-center text-muted">
              <Ban size={18} />
            </span>
          </PresetTile>
          {TRANSITIONS.map((t) => (
            <PresetTile key={t.kind} label={t.label} selected={isOn(t.kind)} onClick={() => apply(t.kind)} picture={picture(t.kind)} />
          ))}
        </PictureGrid>
        {plugins.length > 0 && (
          <section className="flex flex-col gap-2" aria-label="From plugins">
            <h3 className="text-[13px] font-semibold text-fg">From plugins</h3>
            <PictureGrid dense>
              {plugins.map((e) => (
                <PresetTile
                  key={`${e.plugin}/${e.id}`}
        mark={`${e.plugin}/${e.id}`}
                  label={e.name}
                  selected={isOn("dissolve", effectOf(e))}
                  disabled={!!e.error}
                  title={e.error ? `Has an error: ${plainDetail(e.error)}` : e.name}
                  onClick={() => (isOn("dissolve", effectOf(e)) ? selectCut(cut.clipId) : applyLook(e))}
                  picture={e.error ? null : picture("dissolve", effectOf(e))}
                />
              ))}
            </PictureGrid>
          </section>
        )}
        <SharedLooks kind="transition" blocked={null} onAdd={applyLook} />
      </div>
      <div ref={footer} className="flex shrink-0 flex-col gap-2 border-t border-white/[.1] bg-panel p-3.5">
        <DurationSlider valueUs={durationUs} maxUs={maxUs} onChange={setDuration} title={cut.transition ? undefined : "Duration for the transition you pick next"} />
        <Button disabled={!!blocker} disabledReason={blocker ?? undefined} onClick={() => void applyTransitionToAll(cut.clipId)}>
          {count === 2 ? "Apply to both cuts" : count > 2 ? `Apply to all ${count} cuts` : "Apply to all cuts"}
        </Button>
      </div>
    </>
  );
}

/** The selected transition in the inspector: its duration and Remove. The kind is picked in the Transitions tab. */
export function TransitionSettings({ cut }: { cut: Cut }) {
  const { withKey } = useKeyLabels();
  const maxUs = useMaxTransitionUs(cut.clipId);
  const list = usePlugins((s) => s.list);
  const issue = useEffectIssues((s) => s.issues.find((i) => i.transition && i.clipIds.includes(cut.clipId)));
  const named = cut.transition?.look;
  const def = named ? pluginLooks(list, "transition").find((e) => sameEffect(named, e)) : undefined;
  if (!cut.transition)
    return (
      <div className="flex flex-col items-start gap-3 p-4">
        <p className="text-[12px] text-muted">This cut has no transition.</p>
        <Button onClick={() => useEditor.setState({ panelTab: "transitions" })}>
          <Blend size={14} /> Choose a transition
        </Button>
      </div>
    );
  const { look } = cut.transition;
  const setLook = (id: string, value: EffectValue) =>
    editClip(
      cut.clipId,
      (c) => (c.transitionIn?.look ? { type: "setTransition", clipId: c.id, transition: { ...c.transitionIn, look: withParam([c.transitionIn.look], 0, id, value)[0] } } : null),
      `${cut.clipId}:transition:${id}`,
    );
  return (
    <div className="flex flex-col gap-3 p-4">
      {issue && <IssueRow issue={issue} />}
      {look &&
        (!issue || issue.installed || issue.slow) &&
        def?.params.map((param) => <Control key={param.id} input={param} value={shownParam(param, look)} onChange={(v) => !Array.isArray(v) && setLook(param.id, v)} />)}
      <DurationSlider valueUs={cut.transition.durationUs} maxUs={maxUs} onChange={(s) => setTransitionDuration(cut.clipId, s)} />
      <Button variant="danger" onClick={deleteSelection} title={withKey("Remove transition", "delete")}>
        <Trash2 size={14} /> Remove transition
      </Button>
    </div>
  );
}

export function TransitionsTab() {
  const target = useEditor(useShallow((s) => (s.snap ? transitionTarget(s.snap.project, s.selection, s.cut, s.timeUs) : null)));
  if (!target)
    return (
      <div className="m-3.5 flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
        <Blend size={28} className="text-muted" />
        <p className="text-[13px] text-fg">No cuts yet</p>
        <p className="text-[12px] text-muted">Put two clips on the main track to add a transition between them.</p>
      </div>
    );
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <TransitionEditor cut={target} />
    </div>
  );
}
