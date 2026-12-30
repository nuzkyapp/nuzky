import { memo, useMemo, type ReactNode } from "react";
import { AudioLines, Captions, Eye, EyeOff, Image as ImageIcon, Layers2, Lock, LockOpen, Music2, Shapes, SlidersHorizontal, Type, Volume2, VolumeX } from "lucide-react";
import { languageName } from "../../lib/transcript";
import { AI_EDITING, MAIN_TRACK, isCaptionTrack, useEditor, useLockWhy } from "../../lib/store";
import { CoverTile } from "../cover/CoverTile";
import type { Track } from "../../lib/types";

/** Track header toggle. Off states swap the icon and brighten it; accent stays for selection. */
function TrackToggle({ off, label, onIcon, offIcon, onClick, locked }: { off: boolean; label: string; onIcon: ReactNode; offIcon: ReactNode; onClick: () => void; locked: boolean }) {
  const lockWhy = useLockWhy() ?? AI_EDITING;
  return (
    <button
      type="button"
      aria-label={locked ? `${label}: ${lockWhy === AI_EDITING ? "the AI is editing" : lockWhy}` : label}
      title={locked ? lockWhy : label}
      aria-pressed={off}
      // Focusable while locked, so the keyboard reaches it and its reason.
      aria-disabled={locked || undefined}
      onClick={locked ? undefined : onClick}
      className={`inline-flex size-5 shrink-0 items-center justify-center rounded-[5px] transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed aria-disabled:opacity-40 ${off ? "bg-raised text-fg" : locked ? "text-subtle" : "text-subtle hover:bg-white/[.08] hover:text-fg"}`}
    >
      {off ? offIcon : onIcon}
    </button>
  );
}

/**
 * Kind icon, name, and the lock, hide and mute toggles of a track, pinned left while the lanes scroll.
 * It fills its whole row, gap included, and sits above the playhead (z 45), so the header column
 * stays unbroken and nothing scrolled under it shows through.
 */
export const TrackHeader = memo(function TrackHeader({ track, width, locked }: { track: Track; width: number; locked: boolean }) {
  const { edit, select } = useEditor.getState();
  const only = (type: "adjustment" | "shape") => track.kind === "video" && track.clips.length > 0 && track.clips.every((c) => c.content.type === type);
  const [adjusting, shaped] = [only("adjustment"), only("shape")];
  const assets = useEditor((s) => s.snap?.project.assets);
  const sources = useMemo(() => {
    if (!assets || track.clips.length === 0 || track.kind === "text") return null;
    const kindOf = new Map(assets.map((a) => [a.id, a.kind]));
    const kinds = track.clips.map((c) => (c.content.type === "media" ? kindOf.get(c.content.assetId) : undefined));
    if (track.kind === "video" && kinds.every((k) => k === "image")) return "image";
    return track.kind === "audio" && kinds.every((k) => k === "video") ? "detached" : null;
  }, [assets, track]);
  // Translated captions go by their language, so the two caption tracks read apart.
  const name = track.translation ? languageName(track.translation) : track.name || track.kind;
  const kind = track.kind === "audio" ? (sources === "detached" ? "sound" : "music") : track.kind === "text" ? (isCaptionTrack(track) ? "captions" : "text") : adjusting ? "adjustment" : shaped ? "shape" : sources === "image" ? "image" : "video";
  const KindIcon = { sound: AudioLines, music: Music2, captions: Captions, text: Type, adjustment: SlidersHorizontal, shape: Shapes, image: ImageIcon, video: Layers2 }[kind];
  const main = track.id === MAIN_TRACK;
  const hide = track.kind !== "audio" && (
    <TrackToggle
      off={track.hidden}
      label={track.hidden ? `Show ${name}` : `Hide ${name}`}
      onIcon={<Eye size={16} />}
      offIcon={<EyeOff size={16} />}
      onClick={() => edit({ type: "updateTrack", trackId: track.id, hidden: !track.hidden })}
      locked={locked}
    />
  );
  const mute = track.kind !== "text" && !adjusting && (
    <TrackToggle
      off={track.muted}
      label={track.muted ? `Unmute ${track.name}` : `Mute ${track.name}`}
      onIcon={<Volume2 size={16} />}
      offIcon={<VolumeX size={16} />}
      onClick={() => edit({ type: "updateTrack", trackId: track.id, muted: !track.muted })}
      locked={locked}
    />
  );
  const padlock = (
    <TrackToggle
      off={!!track.locked}
      label={track.locked ? `Unlock ${name}` : `Lock ${name}`}
      onIcon={<LockOpen size={14} />}
      offIcon={<Lock size={14} />}
      onClick={() => edit({ type: "updateTrack", trackId: track.id, locked: !track.locked })}
      locked={locked}
    />
  );
  const selectAll = track.locked ? `Select all on ${name}: unlock the track first` : `Select all on ${name}`;
  return (
    <div data-arrives="inside" className="sticky left-0 z-[47] flex shrink-0 items-center gap-1 bg-well pr-[7px] pl-[9px]" style={{ width }}>
      {main ? (
        <span className="flex min-w-0 flex-1 items-center gap-1.5">
          <CoverTile />
          <span className="flex min-w-0 flex-1 flex-col gap-1">
            <span className="min-w-0 truncate text-[13px] font-medium text-fg/95">{track.name || "Video"}</span>
            <span className="-ml-[3px] flex gap-0.5">
              {padlock}
              {hide}
              {mute}
            </span>
          </span>
        </span>
      ) : (
        <>
          <button
            type="button"
            data-track-tile={track.id}
            data-kind={kind}
            aria-label={selectAll}
            title={selectAll}
            onClick={() => select(track.clips.map((c) => c.id))}
            className="group/tile flex min-w-0 flex-1 items-center gap-1.5 self-stretch text-left"
          >
            <KindIcon size={16} className="shrink-0 text-fg/75 transition-colors duration-[120ms] ease-out group-hover/tile:text-fg" />
            <span className="min-w-0 truncate text-[13px] font-medium text-fg/95 transition-colors duration-[120ms] ease-out group-hover/tile:text-fg">{name}</span>
          </button>
          <span className="flex shrink-0 items-center gap-0.5">
            {padlock}
            <span className={`flex ${hide && mute ? "flex-col" : ""}`}>
              {hide}
              {mute}
            </span>
          </span>
        </>
      )}
    </div>
  );
});
