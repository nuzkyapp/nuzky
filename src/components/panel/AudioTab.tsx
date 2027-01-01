import { AudioLines, Music, Plus, Trash2, TriangleAlert } from "lucide-react";
import { useLayoutEffect } from "react";
import { type AudioTab as Tab, useReplacing, useSounds } from "../../lib/sounds";
import { silentSong } from "../../lib/songs";
import { useEditor } from "../../lib/store";
import { formatDuration } from "../../lib/time";
import type { Asset } from "../../lib/types";
import { SongAgain } from "../team/MissingSong";
import { Waveform } from "../timeline/Waveform";
import { Button, LockReason, ProgressBar, TabBar, TabPanel, lockedProps, useLockReason } from "../ui";
import { ImportPlaceholder, ImportTile, addAtPlayhead, assetDragHandler, pickAndImport, pickAndRelink, removeAsset } from "./assets";
import { CreditsBar, SoundLibrary } from "./SoundLibrary";

const TABS: { id: Tab; label: string }[] = [
  { id: "project", label: "In project" },
  { id: "music", label: "Music" },
  { id: "effects", label: "Sound effects" },
];

/** Round row action. */
const ACTION = "flex h-7 w-7 items-center justify-center rounded-full transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed aria-disabled:opacity-40";

function AudioItem({ asset }: { asset: Asset }) {
  const job = useEditor((s) => s.jobs[`audio:${asset.id}`]);
  const missing = useEditor((s) => !!s.snap?.missing.includes(asset.id));
  const lock = useLockReason();
  const silent = !!silentSong(asset);
  const replacing = useReplacing();
  const add = () => {
    if (!replacing) return addAtPlayhead(asset.id);
    useSounds.setState({ replacing: null });
    void useEditor.getState().edit({ type: "replaceClip", clipId: replacing.clipId, assetId: asset.id });
  };
  return (
    <div
      onPointerDown={assetDragHandler(asset.id)}
      onDoubleClick={() => addAtPlayhead(asset.id)}
      className="group relative flex cursor-grab items-center gap-2.5 rounded-xl p-1.5 hover:bg-raised active:cursor-grabbing"
      title={`${asset.name}${asset.credit ? `\nBy ${asset.credit.author}, ${asset.credit.license === "by" ? "CC BY" : "CC0"} ${asset.credit.licenseVersion}` : ""}\nDrag it onto the timeline or press +`}
    >
      <div className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-md ${missing || silent ? "bg-bg text-warn" : "bg-clip-audio text-fg"}`}>
        {missing || silent ? <TriangleAlert size={18} /> : <AudioLines size={18} />}
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-[13px] text-fg">{asset.name}</span>
        <div className="relative h-3.5">
          {missing ? (
            <span className="block text-[12px] leading-[14px] text-warn" title={`Missing from ${asset.path}`}>
              Missing
            </span>
          ) : silent ? (
            <span className="block truncate text-[12px] leading-[14px] text-warn">Missing song</span>
          ) : job?.status === "running" ? (
            <ProgressBar value={job.progress} label={job.label} className="mt-1" />
          ) : (
            <Waveform assetId={asset.id} sourceInUs={0} durationUs={asset.durationUs} speed={1} width={180} color="#5fd497" className="h-full" />
          )}
        </div>
      </div>
      {asset.credit?.license === "by" && (
        <span title="Needs credit in the video's description" className="shrink-0 rounded-[4px] px-[5px] py-px text-[11px] font-medium text-muted shadow-[inset_0_0_0_1px_rgb(255_255_255/.14)]">
          CC BY
        </span>
      )}
      {missing ? (
        <button
          type="button"
          aria-label={`Relink ${asset.name}`}
          title={lock ?? "Show Nuzky where the file is now"}
          onClick={() => void pickAndRelink(asset)}
          {...lockedProps(lock)}
          className="btn-prominent flex h-7 shrink-0 items-center rounded-full px-2.5 text-[12px] font-semibold aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
        >
          Relink…
        </button>
      ) : silent ? (
        <SongAgain asset={asset} className="flex h-7 shrink-0 items-center rounded-lg bg-white/[.09] px-2.5 text-[12px] font-medium text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.13] aria-disabled:cursor-not-allowed aria-disabled:opacity-40" />
      ) : (
        <span className="tabular shrink-0 text-[12px] text-muted">{formatDuration(asset.durationUs)}</span>
      )}
      {/* Shown on hover or focus. */}
      <div className={`items-center gap-1 ${silent ? "hidden shrink-0 group-focus-within:flex group-hover:flex" : "flex shrink-0 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"}`}>
        <button
          type="button"
          aria-label={`Remove ${asset.name}`}
          title="Remove from project, with its clips"
          onClick={() => removeAsset(asset)}
          {...lockedProps(lock)}
          className={`text-muted hover:bg-white/[.08] hover:text-danger aria-disabled:hover:bg-transparent aria-disabled:hover:text-muted ${ACTION}`}
        >
          <Trash2 size={14} />
        </button>
        <button
          type="button"
          aria-label={replacing ? `Put ${asset.name} in place of ${replacing.name}` : `Add ${asset.name} at playhead`}
          title={replacing ? `Put it in place of ${replacing.name}` : "Add at playhead"}
          onClick={add}
          {...lockedProps(lock)}
          className={`btn-prominent ${ACTION}`}
        >
          <Plus size={16} />
        </button>
      </div>
    </div>
  );
}

/** The project's own sound files, as the Audio panel always showed them. */
function InProject() {
  const assets = useEditor((s) => s.snap?.project.assets);
  const audio = (assets ?? []).filter((a) => a.kind === "audio");
  // Filtered outside the selector: a new array on every read makes React re-render without end.
  const importing = useEditor((s) => s.importing).filter((i) => i.kind === "audio");
  return (
    <>
      <ImportTile label="Add music or sound" onClick={() => pickAndImport(true)} className="mx-3.5" />
      {audio.length === 0 && importing.length === 0 ? (
        <div className="mx-3.5 mb-3.5 flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
          <Music size={28} className="text-muted" />
          <p className="text-[13px] text-fg">No music yet</p>
          <p className="max-w-[240px] text-[12px] text-balance text-muted" title="MP3, WAV, M4A, FLAC or OGG">Add a song, or pick one in Music or Sound effects.</p>
        </div>
      ) : (
        <div className="flex min-h-0 flex-col gap-0.5 overflow-y-auto px-2 pb-3.5">
          {audio.map((a) => (
            <AudioItem key={a.id} asset={a} />
          ))}
          {importing.map((i) => (
            <ImportPlaceholder key={i.key} name={i.name} compact />
          ))}
        </div>
      )}
    </>
  );
}

/** While the sound of a clip is being replaced: what the next one chosen takes the place of. */
function Replacing() {
  const replacing = useReplacing();
  if (!replacing) return null;
  return (
    <div role="status" data-replacing className="mx-3.5 mt-2.5 flex items-center gap-2 rounded-[10px] bg-accent/[.14] py-1.5 pr-1.5 pl-3 text-[12px] text-fg">
      <span className="min-w-0 flex-1">
        Choose what plays in place of <span className="font-semibold">{replacing.name}</span>
      </span>
      <LockReason.Provider value={null}>
        <Button variant="ghost" className="h-6 px-2 text-[12px]" onClick={() => useSounds.setState({ replacing: null })}>
          Cancel
        </Button>
      </LockReason.Provider>
    </div>
  );
}

export function AudioTab() {
  const tab = useSounds((s) => s.tab);
  useLayoutEffect(() => {
    const hasSound = useEditor.getState().snap?.project.assets.some((a) => a.kind === "audio");
    if (useSounds.getState().tab === "project" && !hasSound) useSounds.setState({ tab: "music" });
  }, []);
  return (
    <div className="flex min-h-0 flex-1 flex-col pt-3">
      <TabBar group="audio" label="Audio" tabs={TABS} value={tab} onChange={(id) => useSounds.setState({ tab: id })} />
      <Replacing />
      <TabPanel group="audio" id={tab} className="flex min-h-0 flex-1 flex-col gap-2 pt-2.5">
        {tab === "project" && <InProject />}
        {tab === "music" && <SoundLibrary kind="music" />}
        {tab === "effects" && <SoundLibrary kind="effect" />}
      </TabPanel>
      <CreditsBar />
    </div>
  );
}
