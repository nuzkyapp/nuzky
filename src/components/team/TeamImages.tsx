import { useState } from "react";
import { Ellipsis, ImageOff, Loader2, Plus } from "lucide-react";
import { addTeamItem, useTeamEntries, useTeamPicture, useUsing } from "../../lib/teamItems";
import { pickForTeam } from "../../lib/teamShare";
import type { TeamEntry, TeamView } from "../../lib/types";
import { Button, FadeImg, LockReason, lockedProps, useLockReason, type MenuEntry } from "../ui";
import { stateOf, TeamHead, useTeamMenu } from "./TeamParts";

const STRIP = 4;

function Tile({ team, entry, menu, named }: { team: TeamView; entry: TeamEntry; menu: ReturnType<typeof useTeamMenu>; named: boolean }) {
  const picture = useTeamPicture(team.team.id, entry);
  const using = useUsing((s) => s.items.includes(entry.item.id));
  const lock = useLockReason();
  const { name } = entry.item;
  const state = stateOf(entry, team);
  const why = lock ?? (entry.file === "here" ? null : (state?.why ?? state?.text ?? null));
  const use = () => void addTeamItem(team.team.id, entry);
  const entryUse: MenuEntry = { label: "Add at playhead", icon: <Plus size={15} />, run: use, disabled: why };
  return (
    <div className="group relative flex min-w-0 flex-col gap-1.5" {...menu.on(entry, entryUse)}>
      <button
        type="button"
        data-team-image={name}
        aria-label={`Add ${name} at playhead`}
        title={why ?? `${name}${state ? `\n${state.text}` : ""}\nAdd it over the video at the playhead`}
        onClick={use}
        {...lockedProps(why)}
        className="relative block aspect-square w-full overflow-hidden rounded-[10px] bg-raised outline-1 -outline-offset-1 outline-white/[.08] transition-colors duration-[120ms] group-hover:outline-white/[.22] focus-visible:outline-2 focus-visible:outline-offset-0 focus-visible:outline-accent aria-disabled:cursor-not-allowed"
      >
        {entry.file === "coming" || using ? (
          <span className="flex h-full items-center justify-center text-muted">
            <Loader2 size={18} className={team.sync.state === "offline" && !using ? "hidden" : "animate-spin"} />
          </span>
        ) : picture ? (
          <FadeImg src={picture} alt="" draggable={false} className={`h-full w-full object-contain p-1.5 ${why ? "opacity-40" : ""}`} />
        ) : picture === undefined && entry.file === "here" ? (
          <span className="skeleton block h-full w-full" />
        ) : (
          <span className="flex h-full items-center justify-center text-muted">
            <ImageOff size={18} />
          </span>
        )}
        {!why && !using && (
          <span aria-hidden className="btn-prominent absolute bottom-1.5 left-1.5 flex h-[22px] w-[22px] items-center justify-center rounded-full opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
            <Plus size={14} />
          </span>
        )}
      </button>
      <button
        type="button"
        tabIndex={-1}
        aria-hidden
        title="More"
        onClick={menu.under(entry, entryUse)}
        className="absolute top-1.5 right-1.5 flex h-5 w-5 items-center justify-center rounded-full bg-black/55 text-fg opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100 hover:bg-black/75"
      >
        <Ellipsis size={12} />
      </button>
      {named && <span className="line-clamp-2 text-[11px] leading-[14px] break-words text-fg/85">{name}</span>}
    </div>
  );
}

/** The team's logos and pictures above the video's own media: one row until Show all. */
export function TeamImages({ team }: { team: TeamView }) {
  const images = useTeamEntries(team, "image");
  const [whole, setWhole] = useState(false);
  const menu = useTeamMenu(team);
  const shown = whole ? images : images.slice(0, STRIP);
  return (
    <section aria-label={`${team.team.name}'s images`} data-team-section className="flex flex-col gap-2 border-b border-white/[.07] pb-3.5">
      <TeamHead team={team} entries={images} kind="image">
        {images.length > STRIP && (
          <Button variant="ghost" aria-expanded={whole} className="h-6 px-1 text-[12px] text-accent! hover:text-accent!" onClick={() => setWhole(!whole)}>
            {whole ? "Show fewer" : "Show all"}
          </Button>
        )}
      </TeamHead>
      {menu.field}
      {images.length > 0 ? (
        <div className="grid grid-cols-4 gap-2">
          {shown.map((entry) => (
            <Tile key={entry.item.id} team={team} entry={entry} menu={menu} named={whole} />
          ))}
        </div>
      ) : (
        <LockReason.Provider value={null}>
          <button type="button" onClick={() => void pickForTeam(team.team.id, "image")} className="flex h-14 items-center justify-center gap-1.5 rounded-[10px] border border-dashed border-white/[.15] text-[12px] text-muted transition-colors duration-[120ms] hover:border-white/30 hover:text-fg">
            <Plus size={13} /> Add the team's logo
          </button>
        </LockReason.Provider>
      )}
      {menu.menu}
    </section>
  );
}
