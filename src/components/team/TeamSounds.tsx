import { useState } from "react";
import { AudioLines, Check, CloudUpload, Ellipsis, FolderPlus, Loader2, Pause, Play, Plus } from "lucide-react";
import { api } from "../../lib/api";
import { previewSound, stopPreview, togglePreview, useReplacing, useSounds } from "../../lib/sounds";
import { useEditor } from "../../lib/store";
import { addTeamItem, metaNumber, metaText, useTeamEntries, useUsing } from "../../lib/teamItems";
import { pickForTeam } from "../../lib/teamShare";
import { asAccount } from "../../lib/teams";
import { formatDuration } from "../../lib/time";
import type { Credit, SoundKind, TeamEntry, TeamView } from "../../lib/types";
import { librarySounds } from "../../lib/usage";
import { BrandIcon, brandColor } from "../BrandIcons";
import { Button, LockReason, lockedProps, useLockReason, type MenuEntry } from "../ui";
import { stateOf, TeamHead, useTeamMenu } from "./TeamParts";

const ACTION = "flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed aria-disabled:opacity-40";
const FIRST = 4;

/** The id of the sound in the project's library names: a song's YouTube id, or the copy projects use of a team's file. */
const usedAs = (entry: TeamEntry) => (entry.item.kind === "youtube-song" ? `youtube:${metaText(entry, "videoId")}` : `own:${entry.item.sha256?.slice(0, 32)}`);

function Row({ team, entry, menu }: { team: TeamView; entry: TeamEntry; menu: ReturnType<typeof useTeamMenu> }) {
  const { item } = entry;
  const song = item.kind === "youtube-song";
  const songId = `youtube:${metaText(entry, "videoId")}`;
  const id = song ? songId : `team:${item.id}`;
  const preview = useSounds((s) => (s.preview?.id === id ? s.preview : null));
  const songHere = useSounds((s) => song && s.downloaded.some((sound) => sound.id === songId));
  const progress = useSounds((s) => s.progress[item.id] ?? 0);
  const using = useUsing((s) => s.items.includes(item.id));
  const inProject = useEditor((s) => !!s.snap && librarySounds(s.snap.project.assets).has(usedAs(entry)));
  const replacing = useReplacing();
  const lock = useLockReason();
  const state = stateOf(entry, team);
  const here = song ? songHere : entry.file === "here";
  const credit = item.meta.credit as Credit | undefined;
  const play = () => {
    if (preview) return stopPreview();
    if (song) return void togglePreview({ id: songId } as Parameters<typeof togglePreview>[0]);
    void previewSound(id, () => asAccount((account) => api.teamSoundPreview(account, team.team.id, item.id)));
  };
  const use = () => void addTeamItem(team.team.id, entry);
  const usable = song || entry.file === "here";
  const useLabel = replacing ? `Put it in place of ${replacing.name}` : "Add at playhead";
  const entryUse: MenuEntry = { label: useLabel, icon: <Plus size={15} />, run: use, disabled: lock ?? (usable ? null : (state?.why ?? state?.text ?? null)) };
  const length = metaNumber(entry, "durationUs");
  return (
    <div
      data-team-sound={item.name}
      {...menu.on(entry, entryUse)}
      onClick={(e) => here && e.detail === 1 && !(e.target as Element).closest("button") && play()}
      onDoubleClick={(e) => !lock && usable && !(e.target as Element).closest("button") && use()}
      className={`group relative flex items-center gap-2.5 rounded-xl p-1.5 focus-within:bg-raised hover:bg-raised ${here ? "cursor-pointer" : ""} ${preview ? "bg-raised" : ""}`}
    >
      <button
        type="button"
        aria-label={preview ? `Stop ${item.name}` : `Play ${item.name}`}
        aria-pressed={!!preview}
        title={here ? (preview ? "Stop" : "Play") : song ? "Download it to listen to it" : (state?.why ?? state?.text)}
        aria-disabled={!here || undefined}
        onClick={here ? play : undefined}
        className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-md text-fg ${metaText(entry, "role") === "effect" ? "bg-white/[.07]" : "bg-clip-audio"} ${here ? "" : "cursor-default opacity-60"}`}
      >
        {preview?.loading ? (
          <Loader2 size={16} className="animate-spin" />
        ) : preview ? (
          <Pause size={16} fill="currentColor" />
        ) : (
          <>
            <AudioLines size={18} className={here ? "group-focus-within:hidden group-hover:hidden" : ""} />
            {here && <Play size={16} fill="currentColor" className="hidden group-focus-within:block group-hover:block" />}
          </>
        )}
      </button>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className={`truncate text-[13px] ${usable ? "text-fg" : "text-muted"}`} title={item.name}>
          {item.name}
        </span>
        <span className={`flex min-w-0 items-center gap-1 text-[12px] ${state?.warn ? "text-warn" : "text-muted"}`} title={state?.why}>
          {state ? (
            <>
              {entry.waiting && !entry.refused && <CloudUpload size={13} className="shrink-0" />}
              <span className="truncate">{state.text}</span>
            </>
          ) : song ? (
            <>
              <BrandIcon brand="youtube" size={13} color={brandColor("youtube")} />
              <span className="truncate">From YouTube</span>
            </>
          ) : (
            <span className="truncate">{credit?.author ? credit.author : `Added by ${item.author || "you"}`}</span>
          )}
        </span>
      </div>
      {credit?.license === "by" && (
        <span title="Needs credit in the video's description" className="shrink-0 rounded-[4px] px-[5px] py-px text-[11px] font-medium text-muted shadow-[inset_0_0_0_1px_rgb(255_255_255/.14)]">
          CC BY
        </span>
      )}
      <span className={`shrink-0 items-center justify-items-end ${song && !here ? "hidden group-focus-within:grid group-hover:grid" : "grid"}`}>
        {(!song || here) && <span className="tabular text-[12px] text-muted [grid-area:1/1] group-focus-within:opacity-0 group-hover:opacity-0">{length > 0 ? formatDuration(length) : ""}</span>}
        <button type="button" aria-label={`More about ${item.name}`} aria-haspopup="menu" title="More" onClick={menu.under(entry, entryUse)} className={`text-muted opacity-0 [grid-area:1/1] group-focus-within:opacity-100 group-hover:opacity-100 hover:bg-white/[.08] hover:text-fg ${ACTION}`}>
          <Ellipsis size={15} />
        </button>
      </span>
      {using ? (
        <button
          type="button"
          aria-label={`Stop adding ${item.name}`}
          title={song ? "Downloading. Click to stop." : "Adding. Click to stop."}
          onClick={(e) => e.detail < 2 && void api.teamCancel()}
          className={`text-muted shadow-[inset_0_0_0_1.5px_rgb(255_255_255/.14)] hover:text-fg ${ACTION}`}
        >
          {progress > 0 && progress < 1 ? <span className="tabular text-[11px]">{Math.round(progress * 100)}%</span> : <Loader2 size={15} className="animate-spin" />}
        </button>
      ) : song && !here ? (
        <button
          type="button"
          title={lock ?? "Download it and add it at the playhead"}
          onClick={use}
          {...lockedProps(lock)}
          className="flex h-7 shrink-0 items-center gap-1.5 rounded-lg bg-white/[.09] px-2.5 text-[12px] font-medium text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.13] aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
        >
          Download
        </button>
      ) : (
        usable && (
          <>
            {inProject && (
              <span aria-hidden className="flex h-7 w-7 shrink-0 items-center justify-center text-ok group-focus-within:hidden group-hover:hidden" title="In this project">
                <Check size={16} />
              </span>
            )}
            <button
              type="button"
              aria-label={replacing ? `Put ${item.name} in place of ${replacing.name}` : `Add ${item.name} at playhead`}
              title={useLabel}
              onClick={use}
              {...lockedProps(lock)}
              className={`btn-prominent ${ACTION} ${inProject ? "hidden group-focus-within:flex group-hover:flex" : "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"}`}
            >
              <Plus size={16} />
            </button>
          </>
        )
      )}
    </div>
  );
}

/** The team's music or sound effects, first in their panel, and where more is added to it. */
export function TeamSounds({ team, kind, words }: { team: TeamView; kind: SoundKind; words: string }) {
  const all = useTeamEntries(team, "sound", "youtube-song").filter((entry) => (entry.item.kind === "youtube-song" ? kind === "music" : (metaText(entry, "role") === "effect") === (kind === "effect")));
  const found = all.filter((entry) => !words || [entry.item.name, metaText(entry, "artist")].some((text) => text.toLowerCase().includes(words)));
  const [whole, setWhole] = useState(false);
  const menu = useTeamMenu(team);
  if (words && found.length === 0) return null;
  const shown = whole || words ? found : found.slice(0, FIRST);
  const what = kind === "music" ? "music" : "sounds";
  return (
    <section aria-label={`${team.team.name}'s ${what}`} data-team-section className="mb-2 flex flex-col gap-0.5 border-b border-white/[.07] pb-2">
      <TeamHead team={team} entries={found} kind="sound" className="px-1.5 pb-1" />
      {menu.field && <div className="px-1.5 pb-1">{menu.field}</div>}
      {shown.map((entry) => (
        <Row key={entry.item.id} team={team} entry={entry} menu={menu} />
      ))}
      {!words && found.length > FIRST && (
        <LockReason.Provider value={null}>
          <Button variant="ghost" aria-expanded={whole} className="ml-0.5 h-7 self-start px-1.5 text-[12px] text-accent! hover:text-accent!" onClick={() => setWhole(!whole)}>
            {whole ? "Show fewer" : `Show all ${found.length}`}
          </Button>
        </LockReason.Provider>
      )}
      {!words && (
        <button type="button" onClick={() => void pickForTeam(team.team.id, "sound", kind)} className="flex w-full items-center gap-2.5 rounded-xl p-1.5 text-left transition-colors duration-[120ms] ease-out hover:bg-raised">
          <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-md bg-white/[.07] text-fg">
            <FolderPlus size={18} />
          </span>
          <span className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="truncate text-[13px] text-fg">{`Add ${what} to ${team.team.name}`}</span>
            <span className="truncate text-[12px] text-muted">{all.length === 0 ? "Everyone in the team can then use it" : "MP3, WAV, M4A and more"}</span>
          </span>
        </button>
      )}
      {menu.menu}
    </section>
  );
}
