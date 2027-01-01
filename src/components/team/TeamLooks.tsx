import { Fragment, type ReactNode } from "react";
import { Ellipsis, Loader2, Plus } from "lucide-react";
import { lutOf, useColorPreviews, type ColorLook } from "../../lib/color";
import { useEditor } from "../../lib/store";
import { applyTeamLut, metaText, useTeamEntries, useTeamStyles } from "../../lib/teamItems";
import { pickForTeam } from "../../lib/teamShare";
import type { CaptionPreset, LogProfile, Lut, TeamView } from "../../lib/types";
import { Button, LockReason, PictureGrid, PresetTile, useLockReason, type MenuEntry } from "../ui";
import { stateOf, TeamHead, useTeamMenu } from "./TeamParts";

/** The team's caption styles, first where styles are chosen. `tile` draws one, as for the person's own. */
export function TeamStyles({ team, use, tile }: { team: TeamView; /** What choosing one does, for its menu. */ use: (preset: CaptionPreset) => MenuEntry; tile: (preset: CaptionPreset) => ReactNode }) {
  const styles = useTeamStyles(team);
  const menu = useTeamMenu(team);
  return (
    <section aria-label={`${team.team.name}'s caption styles`} data-team-section className="flex flex-col gap-2">
      <TeamHead team={team} entries={styles.map(({ entry }) => entry)} kind="caption-style" />
      {menu.field}
      {styles.length === 0 ? (
        <p className="text-[12px] text-muted">None yet. Save a style of your own, then add it from its menu.</p>
      ) : (
        <PictureGrid>
          {styles.map(({ entry, preset, error }) => {
            const { item } = entry;
            const uses = preset && use(preset);
            const state = stateOf(entry, team);
            return (
              <div key={item.id} data-team-style={item.name} className="group/team relative min-w-0" title={state?.why ?? state?.text} {...menu.on(entry, uses)}>
                {preset ? (
                  <Fragment>{tile(preset)}</Fragment>
                ) : (
                  <PresetTile label={item.name} selected={false} disabled canvas title={error ?? "Getting it ready"} onClick={() => {}}>
                    {!error && (
                      <span className="absolute inset-0 flex items-center justify-center text-muted">
                        <Loader2 size={16} className="animate-spin" />
                      </span>
                    )}
                  </PresetTile>
                )}
                <button
                  type="button"
                  tabIndex={-1}
                  aria-hidden
                  title="More"
                  onClick={menu.under(entry, uses)}
                  className="absolute top-1.5 left-1.5 flex h-5 w-5 items-center justify-center rounded-full bg-black/55 text-fg opacity-0 transition-opacity duration-[120ms] group-hover/team:opacity-100 hover:bg-black/75"
                >
                  <Ellipsis size={12} />
                </button>
              </div>
            );
          })}
        </PictureGrid>
      )}
      {menu.menu}
    </section>
  );
}

/** The team's LUTs, first in Filters, over the colour the clip's log profile gives. */
export function TeamLuts({ team, clipId, assetId, log, lut, before, noClip, grid, look }: { team: TeamView; clipId: string | null; assetId: string | null; log: LogProfile; lut: Lut | null; before: string | null; /** Why none can be put on now, with no clip selected. */ noClip: string; grid: string; look: (before: string | null, after: string | null | undefined) => ReactNode }) {
  const entries = useTeamEntries(team, "lut");
  const edit = useEditor((s) => s.edit);
  const lock = useLockReason();
  const menu = useTeamMenu(team);
  const looks: ColorLook[] = entries.map((entry) => ({ log, lut: entry.file === "here" ? metaText(entry, "lutId") : null, strength: 1 }));
  const previews = useColorPreviews(assetId, looks);
  const current = lutOf(lut ?? undefined);
  return (
    <section aria-label={`${team.team.name}'s filters`} data-team-section className="flex flex-col gap-2">
      <TeamHead team={team} entries={entries} kind="lut">
        <Button variant="ghost" className="h-6 gap-1 px-1 text-[12px] text-accent! hover:text-accent!" onClick={() => void pickForTeam(team.team.id, "lut")}>
          <Plus size={13} /> Import
        </Button>
      </TeamHead>
      {menu.field}
      <div className={grid}>
        {entries.map((entry, i) => {
          const { item } = entry;
          const state = stateOf(entry, team);
          const selected = !!current && current.id === metaText(entry, "lutId");
          const why = !clipId ? noClip : entry.file !== "here" ? (state?.why ?? state?.text ?? null) : null;
          const apply = () => {
            if (!clipId) return;
            if (selected) void edit({ type: "updateClip", clipId, lut: { type: "none" } });
            else void applyTeamLut(team.team.id, entry, clipId);
          };
          const uses: MenuEntry = { label: selected ? "Take it off the clip" : "Use it on the clip", icon: <Plus size={15} />, run: apply, disabled: lock ?? why };
          return (
            <div key={item.id} data-team-lut={item.name} className="group/team relative grid min-w-0" {...menu.on(entry, uses)}>
              <PresetTile label={item.name} selected={selected} disabled={!!why} title={why ?? `${selected ? `Remove ${item.name} from the clip` : `Apply ${item.name}`}${state ? `\n${state.text}` : ""}`} onClick={apply}>
                {look(before, entry.file === "here" ? previews[i] : null)}
              </PresetTile>
              <span className="pointer-events-none absolute inset-x-0 top-0 aspect-[4/3]">
                <button
                  type="button"
                  tabIndex={-1}
                  aria-hidden
                  title="More"
                  onClick={menu.under(entry, uses)}
                  className="pointer-events-auto absolute right-1 bottom-1 flex h-5 w-5 items-center justify-center rounded-full bg-black/55 text-fg opacity-0 transition-opacity duration-[120ms] group-hover/team:opacity-100 hover:bg-black/75"
                >
                  <Ellipsis size={12} />
                </button>
              </span>
            </div>
          );
        })}
      </div>
      {entries.length === 0 && (
        <LockReason.Provider value={null}>
          <p className="text-[12px] text-muted">None yet. Import a .cube file for everyone, or add one of yours from its menu.</p>
        </LockReason.Provider>
      )}
      {menu.menu}
    </section>
  );
}
