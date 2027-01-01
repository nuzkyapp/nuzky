import { pickFiles } from "../../lib/pick";
import { AudioLines, Film, Image as ImageIcon, Plus, X } from "lucide-react";
import { api, errorText } from "../../lib/api";
import { zoomPlaced } from "../../lib/clicks";
import { followPointer } from "../../lib/drag";
import { runAutomatically } from "../../lib/plugins";
import { showAllMedia } from "../../lib/mediaView";
import { fileName, importFailures, relinkedText, withoutSound } from "../../lib/importText";
import { MAIN_TRACK, aiLocked, currentEpoch, findClip, soundStartUs, undoAction, useEditor } from "../../lib/store";
import type { Asset, EditCmd } from "../../lib/types";
import { fillShots } from "../../lib/templates";
import { openTimelineOf } from "../../lib/timelineViews";
import { clipsOf, removedText } from "../../lib/usage";
import { lockedProps, useLockReason } from "../ui";

export const AUDIO_EXTENSIONS = ["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "aif", "aiff", "wma", "caf", "amr"];
export const IMAGE_EXTENSIONS = ["png", "jpg", "jpeg", "heic", "heif", "webp", "gif", "bmp"];
export const VIDEO_EXTENSIONS = ["mp4", "mov", "m4v", "mkv", "webm", "avi", "mts"];
export const MEDIA_EXTENSIONS = [...VIDEO_EXTENSIONS, ...AUDIO_EXTENSIONS, ...IMAGE_EXTENSIONS];

/** One video the user picks, or null. */
export async function pickVideo(): Promise<string | null> {
  const picked = await pickFiles({ multiple: false, filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }] });
  return typeof picked === "string" ? picked : null;
}

const extension = (path: string) => path.split(".").pop()?.toLowerCase() ?? "";
export const mediaKind = (path: string): Asset["kind"] => (AUDIO_EXTENSIONS.includes(extension(path)) ? "audio" : IMAGE_EXTENSIONS.includes(extension(path)) ? "image" : "video");

let importKey = 0;
/** How long the engine shows a picture just added. */
const PICTURE_US = 3_000_000;

/** Says which files did not open, and which videos opened without their sound and why. */
export function toastImport(res: { failed: { path: string; error: string }[]; silent: { path: string; error: string }[] }) {
  const { toast } = useEditor.getState();
  if (res.failed.length > 0) toast({ kind: "error", text: importFailures(res.failed) });
  for (const text of withoutSound(res.silent)) toast({ kind: "warning", text });
}

/**
 * Imports files; optionally places them on the timeline one after another, or puts the first in a clip. Resolves to the ids of the new assets.
 * Then the plugins the user turned on for imports run, unless the file is for a clip, a background or a cover, which `plugins: false` says.
 */
export async function importPaths(paths: string[], place?: DropTarget | { replaceId: string }, { plugins = true } = {}): Promise<string[]> {
  const { setSnap, toast, edit } = useEditor.getState();
  if (paths.length === 0 || aiLocked()) return [];
  const epoch = currentEpoch();
  const on = openTimelineOf(useEditor.getState().snap)?.id;
  // Placeholders show at once, while the files are probed.
  const pending = paths.map((p) => ({ key: ++importKey, name: fileName(p), kind: mediaKind(p) }));
  useEditor.setState({ importing: [...useEditor.getState().importing, ...pending] });
  // No filter hides what was just brought in.
  showAllMedia();
  const done = () => useEditor.setState({ importing: useEditor.getState().importing.filter((i) => !pending.includes(i)) });
  try {
    const res = await api.importMedia(paths, epoch);
    setSnap(res.snapshot);
    done();
    toastImport(res);
    // Placing waits for the import; another project may have opened meanwhile.
    if (place && "fillId" in place && place.fillId) {
      if (currentEpoch() === epoch && openTimelineOf(useEditor.getState().snap)?.id === on) await fillShots(res.added, place.fillId);
    } else if (place && "replaceId" in place && place.replaceId) {
      if (currentEpoch() === epoch && res.added[0]) zoomPlaced(await edit({ type: "replaceClip", clipId: place.replaceId, assetId: res.added[0] }, undefined, on));
    } else if (place && "startUs" in place && currentEpoch() === epoch) {
      let startUs = place.startUs;
      for (const id of res.added) {
        if (currentEpoch() !== epoch) break;
        const asset = useEditor.getState().snap?.project.assets.find((a) => a.id === id);
        const snap = await edit(dropEdit(id, asset?.kind, { ...place, startUs }), undefined, on);
        zoomPlaced(snap);
        const added = snap && findClip(snap.project, snap.select[0]);
        // On a timeline left meanwhile the clip is not in the snapshot, so the next one goes after its whole file.
        if (added) startUs = added.clip.startUs + added.clip.durationUs;
        else if (snap) startUs += asset?.kind === "image" ? PICTURE_US : (asset?.durationUs ?? 0);
      }
    }
    if (plugins && res.added.length > 0 && !(place && "replaceId" in place) && currentEpoch() === epoch) void runAutomatically("import");
    return res.added;
  } catch (e) {
    toast({ kind: "error", text: errorText(e) });
    return [];
  } finally {
    done();
  }
}

/** A file being imported: the name and a skeleton where its thumbnail will be. */
export function ImportPlaceholder({ name, compact, onStop }: { name: string; compact?: boolean; onStop?: () => void }) {
  if (compact)
    return (
      <div className="flex items-center gap-2 rounded-xl p-1.5" role="status" aria-label={`Importing ${name}`}>
        <div className="skeleton h-10 w-10 shrink-0 rounded-md" />
        <span className="min-w-0 flex-1 truncate text-[13px] text-muted">{name}</span>
      </div>
    );
  return (
    <div className="flex min-w-0 flex-col gap-1.5" role="status" aria-label={`Importing ${name}`}>
      <div className="skeleton relative aspect-square rounded-[10px]">
        {onStop && (
          <button
            type="button"
            aria-label={`Stop adding ${name}`}
            title="Stop"
            onClick={onStop}
            className="absolute right-1.5 bottom-1.5 flex h-[26px] w-[26px] items-center justify-center rounded-full bg-black/55 text-white shadow-[inset_0_0_0_1px_rgb(255_255_255/.18)] hover:bg-black/75"
          >
            <X size={14} />
          </button>
        )}
      </div>
      <span className="truncate text-[11px] leading-[13px] text-muted">{name}</span>
    </div>
  );
}

/** The calm full-width tile on top of Media and Audio that opens the file picker. */
export function ImportTile({
  label,
  hint,
  shortcut,
  onClick,
  className = "",
  ...rest
}: { label: string; hint?: string; shortcut?: string; onClick: () => void; className?: string; title?: string; [data: `data-${string}`]: boolean | string }) {
  const lock = useLockReason();
  return (
    <button
      type="button"
      {...rest}
      aria-keyshortcuts={shortcut}
      onClick={onClick}
      {...lockedProps(lock)}
      className={`flex h-9 shrink-0 items-center justify-center gap-2 rounded-[10px] bg-white/[.055] text-[13px] font-semibold text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] transition-colors duration-[120ms] ease-out hover:bg-white/[.09] aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-white/[.055] ${className}`}
    >
      <Plus size={16} className="text-accent" />
      {label}
      {hint && (
        <kbd aria-hidden className="ml-0.5 rounded-[5px] bg-white/[.055] px-[5px] py-0.5 font-sans text-[11px] leading-[13px] font-medium text-muted">
          {hint}
        </kbd>
      )}
    </button>
  );
}

export async function pickAndImport(audioOnly = false) {
  if (aiLocked()) return;
  const picked = await pickFiles({
    multiple: true,
    filters: [audioOnly ? { name: "Audio", extensions: AUDIO_EXTENSIONS } : { name: "Video, audio and images", extensions: MEDIA_EXTENSIONS }],
  });
  if (picked) await importPaths(Array.isArray(picked) ? picked : [picked]);
}

/** Opens the file picker for media to put in a clip, keeping everything else about the clip. */
export async function pickAndReplace(clipId: string, audioOnly: boolean) {
  if (aiLocked()) return;
  const epoch = currentEpoch();
  const picked = await pickFiles({
    multiple: false,
    filters: [audioOnly ? { name: "Audio", extensions: [...AUDIO_EXTENSIONS, ...VIDEO_EXTENSIONS] } : { name: "Video and images", extensions: [...VIDEO_EXTENSIONS, ...IMAGE_EXTENSIONS] }],
  });
  if (typeof picked === "string" && currentEpoch() === epoch) await importPaths([picked], { replaceId: clipId });
}

/** Opens the file picker for footage of the empty shots, from the one of the clip `from` on; one file for one shot, or several in a row. */
export async function pickAndFill(from: string, multiple: boolean) {
  if (aiLocked()) return;
  const epoch = currentEpoch();
  const picked = await pickFiles({ multiple, filters: [{ name: "Video and images", extensions: [...VIDEO_EXTENSIONS, ...IMAGE_EXTENSIONS] }] });
  if (picked && currentEpoch() === epoch) await importPaths(Array.isArray(picked) ? picked : [picked], { trackId: null, startUs: 0, replaceId: null, fillId: from });
}

const KIND_EXTENSIONS = { video: VIDEO_EXTENSIONS, audio: AUDIO_EXTENSIONS, image: IMAGE_EXTENSIONS };

/** Reads again which media files are gone, as a folder renamed while the project was open leaves them. */
export async function refreshMissing() {
  const before = useEditor.getState().snap;
  if (!before) return;
  const missing = await api.missingMedia(before.sessionEpoch).catch(() => null);
  const now = useEditor.getState().snap;
  if (missing && now && now.sessionEpoch === before.sessionEpoch && now.revision === before.revision && missing.join() !== now.missing.join()) {
    useEditor.setState({ snap: { ...now, missing } });
  }
}

/** Asks where the missing file of `asset` is now, then relinks it. */
export async function pickAndRelink(asset: Asset) {
  if (aiLocked()) return;
  const epoch = currentEpoch();
  const picked = await pickFiles({
    multiple: false,
    title: `Where is ${asset.name} now?`,
    filters: [{ name: asset.name, extensions: [...new Set([...KIND_EXTENSIONS[asset.kind], extension(asset.path)])] }],
  });
  if (typeof picked === "string") await relinkPath(asset.id, picked, epoch);
}

let relinking = Promise.resolve();

/**
 * Points missing media at `path`, with the other missing media found where it moved, and says how many are still missing.
 * One relink at a time, so the next looks for what is still missing after the one before.
 */
export function relinkPath(assetId: string, path: string, epoch = currentEpoch()) {
  relinking = relinking.then(() => relink(assetId, path, epoch));
  return relinking;
}

async function relink(assetId: string, path: string, epoch: string | undefined) {
  const { setSnap, toast } = useEditor.getState();
  if (aiLocked()) return;
  try {
    const { snapshot, relinked } = await api.relinkMedia(assetId, path, epoch);
    setSnap(snapshot);
    if (currentEpoch() !== epoch) return;
    const name = snapshot.project.assets.find((a) => a.id === assetId)?.name ?? fileName(path);
    toast({ kind: "info", text: relinkedText(name, relinked.length - 1, snapshot.missing.length), action: undoAction(snapshot) });
  } catch (e) {
    const text = errorText(e);
    if (!text.startsWith("EPOCH_CHANGED")) toast({ kind: "error", text });
    void refreshMissing();
  }
}

export async function addAtPlayhead(assetId: string) {
  const { edit, seek, snap: before, timeUs } = useEditor.getState();
  const sound = before?.project.assets.find((a) => a.id === assetId)?.kind === "audio";
  const snap = await edit({ type: "addClip", assetId, startUs: sound ? soundStartUs() : timeUs, trackId: null });
  zoomPlaced(snap);
  // Like CapCut, the playhead jumps past a clip added to the main track, so repeated adds append in order.
  const added = snap && findClip(snap.project, snap.select[0]);
  if (added && added.track.id === MAIN_TRACK) seek(added.clip.startUs + added.clip.durationUs);
}

/** Puts a video or image in a small rounded window in the corner, from the playhead, above the main track. */
export function addPictureInPicture(assetId: string) {
  const { edit, timeUs } = useEditor.getState();
  return edit({ type: "addPictureInPicture", assetId, startUs: Math.round(timeUs), durationUs: null });
}

/** Puts a video or image over the whole picture, from the playhead, above the main track. */
export async function addOverlay(assetId: string) {
  const { edit, timeUs } = useEditor.getState();
  const snap = await edit({ type: "addOverlay", assetId, startUs: Math.round(timeUs), durationUs: null });
  zoomPlaced(snap);
  return snap;
}

/** Where media dropped at a point lands: on a track at a time, over the video, or in the clip it replaces. */
export interface DropTarget {
  trackId: string | null;
  startUs: number;
  replaceId: string | null;
  over?: "overlay" | "pictureInPicture";
  /** The clip of the empty shot it fills; several files go in the shots after it. */
  fillId?: string;
}

/** The edit that puts dropped media where the target says. Sound has no picture to put over the video. */
export function dropEdit(assetId: string, kind: Asset["kind"] | undefined, target: DropTarget): EditCmd {
  if (target.replaceId) return { type: "replaceClip", clipId: target.replaceId, assetId };
  if (target.over === "overlay" && kind !== "audio") return { type: "addOverlay", assetId, startUs: target.startUs, durationUs: null };
  if (target.over === "pictureInPicture" && kind !== "audio") return { type: "addPictureInPicture", assetId, startUs: target.startUs, durationUs: null };
  return { type: "addClip", assetId, startUs: target.startUs, trackId: target.trackId };
}
/** What is dragged, so the timeline knows which clips it can replace. */
export interface DropMedia {
  kind: Asset["kind"];
  /** Unknown for a file not imported yet. */
  hasAudio?: boolean;
  durationUs?: number;
  /** Several files at once, which go in one after another and never replace a clip. */
  several?: boolean;
  /** The picture's size; unknown for a file not imported yet. */
  width?: number;
  height?: number;
}
type DropResolver = (x: number, y: number, media: DropMedia | null) => DropTarget | null;
const dropResolvers = new Set<DropResolver>();
/** Lets a place that takes media, the timeline or the preview, say where media dropped at a point lands. */
export function addDropResolver(fn: DropResolver) {
  dropResolvers.add(fn);
  return () => void dropResolvers.delete(fn);
}
export function resolveDrop(x: number, y: number, media: DropMedia | null) {
  for (const fn of dropResolvers) {
    const target = fn(x, y, media);
    if (target) return target;
  }
  return null;
}

/** Pointer handler that drags an asset from the panel onto a timeline track. */
export function assetDragHandler(assetId: string) {
  return (e: React.PointerEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    const start = { x: e.clientX, y: e.clientY };
    let dragging = false;
    const move = (ev: PointerEvent) => {
      if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) > 4) dragging = true;
      if (dragging) useEditor.setState({ assetDrag: { assetId, x: ev.clientX, y: ev.clientY } });
    };
    const up = (ev: PointerEvent) => {
      const drag = useEditor.getState().assetDrag;
      useEditor.setState({ assetDrag: null });
      if (!dragging || !drag) return;
      const asset = useEditor.getState().snap?.project.assets.find((a) => a.id === assetId);
      const target = resolveDrop(ev.clientX, ev.clientY, asset ?? null);
      if (target?.fillId) void fillShots([assetId], target.fillId);
      else if (target) void useEditor.getState().edit(dropEdit(assetId, asset?.kind, target)).then(zoomPlaced);
    };
    // A cancelled drag drops nothing.
    followPointer({ move, up, cancel: () => useEditor.setState({ assetDrag: null }) });
  };
}

export function KindIcon({ kind, size = 14 }: { kind: Asset["kind"]; size?: number }) {
  if (kind === "audio") return <AudioLines size={size} />;
  if (kind === "image") return <ImageIcon size={size} />;
  return <Film size={size} />;
}

/** Removes an asset and its clips at once; the toast's Undo brings both back. */
export async function removeAsset(asset: Asset) {
  const { snap: before, edit, toast } = useEditor.getState();
  const n = before ? clipsOf(before.project, asset.id) : 0;
  const others = (before?.timelines ?? []).filter((t) => !t.open && t.assetIds.includes(asset.id)).map((t) => t.name);
  const snap = await edit({ type: "removeAsset", assetId: asset.id });
  if (snap) toast({ kind: "info", text: `${removedText(asset.name, n)}${others.length ? `, also from ${others.map((name) => `“${name}”`).join(", ")}` : ""}`, action: undoAction(snap) });
}
