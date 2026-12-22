import { useEffect } from "react";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { Aperture, X } from "lucide-react";
import { BUILT_IN_EFFECTS, EFFECTS_FULL, MAX_EFFECTS, effectOf, sameEffect, type PluginEffect } from "../../lib/effects";
import { installedEffects, loadPlugins, plainDetail, usePlugins } from "../../lib/plugins";
import { editClip, effectTarget, hitEdit, projectDuration, useEditor } from "../../lib/store";
import { useRestingPlayhead, type TileSource } from "../../lib/tiles";
import type { Clip, Effect, Snapshot } from "../../lib/types";
import { showAdjust } from "../inspector/Inspector";
import { LockReason, PictureGrid, PresetTile, Segmented, lockedProps, useLockReason } from "../ui";

/** How much of a look its tile plays, and how much of the video around a hit. */
const PLAYED_US = 2_000_000;
const AROUND_US = 400_000;

/** Effects that hit at the start of their clip and die away over it, which a whole clip only stretches. */
const MOMENTS = ["flash", "punch", "light-leak"];

const builtIn = (id: string) => BUILT_IN_EFFECTS.find((e) => e.id === id)!;

/** Effects for one moment: those above, and looks that fade out over it. */
const HITS: Effect[] = [
  effectOf(builtIn("flash")),
  effectOf(builtIn("punch"), { amount: 1 }),
  effectOf(builtIn("light-leak")),
  effectOf(builtIn("shake"), { amount: 1, fade: true }),
  effectOf(builtIn("glitch"), { amount: 1, fade: true }),
  effectOf(builtIn("zoom-blur"), { amount: 0.8, fade: true }),
];

/** The looks short videos use most come first; one the list does not name yet comes last. */
const ORDER = ["vhs", "glow", "old-film", "rgb-split", "focus", "grain", "mirror", "halftone", "fisheye", "glitch", "shake", "pixelate", "blur", "zoom-blur"];
const rank = (e: PluginEffect) => (ORDER.indexOf(e.id) + ORDER.length + 1) % (ORDER.length + 1);
const LOOKS = BUILT_IN_EFFECTS.filter((e) => !MOMENTS.includes(e.id)).sort((a, b) => rank(a) - rank(b));

/** Scrolls the inspector to the settings of an effect just added, which can sit under its lower edge. */
function showSettings(snap: Snapshot | null, e: { plugin: string; effect: string }) {
  if (snap) requestAnimationFrame(() => document.querySelector(`aside[aria-label=Inspector] [data-effect="${CSS.escape(`${e.plugin}/${e.effect}`)}"]`)?.scrollIntoView({ block: "nearest" }));
}

/** Which effects the tab lists; it stays as chosen while another tab shows. */
const useView = create<{ view: "clip" | "moment" }>(() => ({ view: "clip" }));

/** Effects for the clip the tab names, on for its whole length, and hits on the moment at the playhead. */
export function EffectsTab() {
  const at = useRestingPlayhead();
  const target = useEditor(useShallow((s) => (s.snap ? effectTarget(s.snap.project, s.selection, at) : null)));
  const name = useEditor((s) => {
    const c = target?.content;
    return c?.type === "media" ? (s.snap?.project.assets.find((a) => a.id === c.assetId)?.name ?? "Missing media") : "";
  });
  const list = usePlugins((s) => s.list);
  useEffect(() => {
    if (!list) void loadPlugins();
  }, [list]);
  if (!target)
    return (
      <div className="m-3.5 flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
        <Aperture size={28} className="text-muted" />
        <p className="text-[13px] text-fg">No clips yet</p>
        <p className="text-[12px] text-muted">Put a video or photo on the main track to try effects on it.</p>
      </div>
    );
  return <Effects clip={target} name={name} atUs={at} plugins={installedEffects(list).slice(BUILT_IN_EFFECTS.length)} />;
}

function Effects({ clip, name, atUs, plugins }: { clip: Clip; name: string; atUs: number; plugins: PluginEffect[] }) {
  const edit = useEditor((s) => s.edit);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const view = useView((s) => s.view);
  const lock = useLockReason();
  const on = clip.effects ?? [];
  const end = clip.startUs + clip.durationUs;
  const shownUs = atUs >= clip.startUs && atUs < end ? atUs : clip.startUs + clip.durationUs / 2;

  /** The clip with the effect beside those it has, drawn at the playhead and playing on from it. */
  const look = (e: PluginEffect): TileSource => {
    const fromUs = Math.max(clip.startUs, Math.min(shownUs, end - PLAYED_US));
    const effects = on.some((o) => sameEffect(o, e)) ? on : [...on.slice(0, MAX_EFFECTS - 1), effectOf(e)];
    return {
      key: `effect ${epoch} ${revision} ${clip.id} ${shownUs} ${e.plugin}/${e.id}`,
      scene: () => ({ type: "edits", cmds: [{ type: "setEffects", clipId: clip.id, effects }], atUs: shownUs, fromUs, untilUs: Math.min(end, fromUs + PLAYED_US) }),
    };
  };
  /** Nothing once the effect is no longer there, so a double click never takes the next one off too. */
  const remove = (effect: Effect, index: number) =>
    void editClip(clip.id, (c) => {
      const now = c.effects ?? [];
      const still = now[index]?.plugin === effect.plugin && now[index].effect === effect.effect;
      return still ? { type: "setEffects", clipId: c.id, effects: now.filter((_, i) => i !== index) } : null;
    });
  const toggle = (e: PluginEffect) => {
    showAdjust();
    useEditor.getState().select([clip.id]);
    void editClip(clip.id, (c) => {
      const now = c.effects ?? [];
      const without = now.filter((o) => !sameEffect(o, e));
      return { type: "setEffects", clipId: c.id, effects: without.length < now.length ? without : [...now, effectOf(e)] };
    }).then((snap) => showSettings(snap, effectOf(e)));
  };
  const tile = (e: PluginEffect) => {
    const selected = on.some((o) => sameEffect(o, e));
    const why = e.error ? `Has an error: ${plainDetail(e.error)}` : !selected && on.length >= MAX_EFFECTS ? EFFECTS_FULL : undefined;
    return (
      <PresetTile
        key={`${e.plugin}/${e.id}`}
        label={e.name}
        selected={selected}
        disabled={!!why}
        title={why ?? (selected ? `Remove ${e.name}` : `Add ${e.name}`)}
        onClick={() => toggle(e)}
        picture={e.error ? null : look(e)}
      />
    );
  };

  const addHit = (effect: Effect) => {
    const { timeUs } = useEditor.getState();
    void edit((project) => hitEdit(project, effect, timeUs)).then((snap) => showSettings(snap, effect));
  };
  const hit = (effect: Effect): TileSource => ({
    key: `hit ${epoch} ${revision} ${atUs} ${effect.effect}`,
    scene: () => {
      const { project } = useEditor.getState().snap!;
      const cmd = hitEdit(project, effect, atUs);
      const until = cmd.startUs + (cmd.durationUs ?? 0);
      // A fifth of the way in, where each one is still strong.
      return { type: "edits", cmds: [cmd], atUs: cmd.startUs + (until - cmd.startUs) / 5, fromUs: Math.max(0, cmd.startUs - AROUND_US), untilUs: Math.min(projectDuration(project), until + AROUND_US) };
    },
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-col gap-2 px-3.5 pt-3.5 pb-2">
        {/* It only changes what the list shows, so it stays open while an agent edits. */}
        <LockReason.Provider value={null}>
          <Segmented
            label="Effects"
            value={view}
            onChange={(v) => useView.setState({ view: v })}
            options={[
              { id: "clip", label: "Whole clip", title: "Effects on for a whole clip" },
              { id: "moment", label: "At the playhead", title: "Effects that hit for half a second" },
            ]}
          />
        </LockReason.Provider>
        {view === "clip" && (
          <div className="flex min-h-6 flex-wrap items-center gap-1.5 text-[12px]" data-effects-on>
            <span className="max-w-full truncate text-muted">{on.length > 0 ? `On ${name}:` : name}</span>
            {on.map((e, i) => (
              <button
                key={`${i}:${e.plugin}/${e.effect}`}
                type="button"
                aria-label={`Remove ${e.name}`}
                title={lock ?? `Remove ${e.name}`}
                {...lockedProps(lock)}
                onClick={lock ? undefined : () => remove(e, i)}
                className="flex h-6 items-center gap-1 rounded-[7px] bg-white/[.08] pr-1.5 pl-2 text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.14] aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
              >
                {e.name}
                <X size={12} className="text-muted" />
              </button>
            ))}
          </div>
        )}
      </div>
      {/* A list of its own scroll, so the other one opens at its top. */}
      <div key={view} className="scroll-shown flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-3.5 pt-1.5 pb-3.5">
        {view === "moment" ? (
          <PictureGrid>
            {HITS.map((effect) => (
              <PresetTile
                key={effect.effect}
                label={effect.name}
                selected={false}
                title={`Add ${effect.name} for half a second`}
                onClick={() => addHit(effect)}
                picture={hit(effect)}
              />
            ))}
          </PictureGrid>
        ) : (
          <>
            <PictureGrid>{LOOKS.map(tile)}</PictureGrid>
            {plugins.length > 0 && (
              <section className="flex flex-col gap-2" aria-label="From plugins">
                <h3 className="text-[13px] font-semibold text-fg">From plugins</h3>
                <PictureGrid>{plugins.map(tile)}</PictureGrid>
              </section>
            )}
          </>
        )}
      </div>
    </div>
  );
}
