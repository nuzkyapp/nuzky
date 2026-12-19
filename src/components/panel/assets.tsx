import { open } from "@tauri-apps/plugin-dialog";
import { AudioLines, Film, Image as ImageIcon, Plus, X } from "lucide-react";
import { api, errorText } from "../../lib/api";
import { zoomPlaced } from "../../lib/clicks";
import { followPointer } from "../../lib/drag";
import { runAutomatically } from "../../lib/plugins";
import { MAIN_TRACK, aiLocked, allClips, currentEpoch, findClip, sceneImages, soundStartUs, undoAction, useEditor } from "../../lib/store";
import type { Asset, EditCmd } from "../../lib/types";
import { lockedProps, useLockReason } from "../ui";

export const AUDIO_EXTENSIONS = ["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus"];
export const IMAGE_EXTENSIONS = ["png", "jpg", "jpeg", "heic", "heif", "webp", "gif", "bmp"];
export const VIDEO_EXTENSIONS = ["mp4", "mov", "m4v", "mkv", "webm", "avi", "mts"];
export const MEDIA_EXTENSIONS = [...VIDEO_EXTENSIONS, ...AUDIO_EXTENSIONS, ...IMAGE_EXTENSIONS];

const fileName = (path: string) => path.split(/[\\/]/).pop() || path;
const extension = (path: string) => path.split(".").pop()?.toLowerCase() ?? "";
export const mediaKind = (path: string): Asset["kind"] => (AUDIO_EXTENSIONS.includes(extension(path)) ? "audio" : IMAGE_EXTENSIONS.includes(extension(path)) ? "image" : "video");

let importKey = 0;

/**
 * One short line for the files that failed: the name only, never the full path or FFmpeg's wording.
 * The engine's error ends with the reason, after "Cannot open <path>: ".
 */
export function importFailures(failed: { path: string; error: string }[]) {
  // The reason is what follows the path, so a file name such as "has no video.mp4" cannot match.
  const reason = (f: { path: string; error: string }) => {
    const at = f.error.lastIndexOf(f.path);
    return (at >= 0 ? f.error.slice(at + f.path.length) : f.error).replace(/^:\s*/, "");
  };
  const undecodable = (f: { path: string; error: string }) => /Invalid data found|has no video or audio/.test(reason(f));
  const bad = failed.filter(undecodable).map((f) => fileName(f.path));
  const other = failed.filter((f) => !undecodable(f)).map((f) => `Could not import ${fileName(f.path)}: ${reason(f).split(": ").pop()}`);
  const lead = bad.length === 1 ? `${bad[0]} is not a video, audio or image file` : bad.length > 1 ? `${bad.join(", ")} are not video, audio or image files` : null;
  return [lead, ...other].filter(Boolean).join(". ");
}

/** Says which files did not open, and which videos opened without their sound and why. */
export function toastImport(res: { failed: { path: string; error: string }[]; silent: { path: string; error: string }[] }) {
  const { toast } = useEditor.getState();
  if (res.failed.length > 0) toast({ kind: "error", text: importFailures(res.failed) });
  for (const reason of new Set(res.silent.map((f) => f.error))) {
    const names = res.silent.filter((f) => f.error === reason).map((f) => fileName(f.path));
    toast({ kind: "warning", text: `${names.join(", ")} ${names.length === 1 ? "is" : "are"} added without sound. ${reason}.` });
  }
}

/**
 * Imports files; optionally places them on the timeline one after another, or puts the first in a clip. Resolves to the ids of the new assets.
 * Then the plugins the user turned on for imports run, unless the file is for a clip, a background or a cover, which `plugins: false` says.
 */
export async function importPaths(paths: string[], place?: DropTarget | { replaceId: string }, { plugins = true } = {}): Promise<string[]> {
  const { setSnap, toast, edit } = useEditor.getState();
  if (paths.length === 0 || aiLocked()) return [];
  const epoch = currentEpoch();
  // Placeholders show at once, while the files are probed.
  const pending = paths.map((p) => ({ key: ++importKey, name: fileName(p), kind: mediaKind(p) }));
  useEditor.setState({ importing: [...useEditor.getState().importing, ...pending] });
  const done = () => useEditor.setState({ importing: useEditor.getState().importing.filter((i) => !pending.includes(i)) });
  try {
    const res = await api.importMedia(paths, epoch);
    setSnap(res.snapshot);
    done();
    toastImport(res);
    // Placing waits for the import; another project may have opened meanwhile.
    if (place && "replaceId" in place && place.replaceId) {
      if (currentEpoch() === epoch && res.added[0]) zoomPlaced(await edit({ type: "replaceClip", clipId: place.replaceId, assetId: res.added[0] }));
    } else if (place && "startUs" in place && currentEpoch() === epoch) {
      let startUs = place.startUs;
      for (const id of res.added) {
        if (currentEpoch() !== epoch) break;
        const kind = useEditor.getState().snap?.project.assets.find((a) => a.id === id)?.kind;
        const snap = await edit(dropEdit(id, kind, { ...place, startUs }));
        zoomPlaced(snap);
        const added = snap && findClip(snap.project, snap.select[0]);
        if (added) startUs = added.clip.startUs + added.clip.durationUs;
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
  const picked = await open({
    multiple: true,
    filters: [audioOnly ? { name: "Audio", extensions: AUDIO_EXTENSIONS } : { name: "Video, audio and images", extensions: MEDIA_EXTENSIONS }],
  });
  if (picked) await importPaths(Array.isArray(picked) ? picked : [picked]);
}

/** Opens the file picker for media to put in a clip, keeping everything else about the clip. */
export async function pickAndReplace(clipId: string, audioOnly: boolean) {
  if (aiLocked()) return;
  const epoch = currentEpoch();
  const picked = await open({
    multiple: false,
    filters: [audioOnly ? { name: "Audio", extensions: [...AUDIO_EXTENSIONS, ...VIDEO_EXTENSIONS] } : { name: "Video and images", extensions: [...VIDEO_EXTENSIONS, ...IMAGE_EXTENSIONS] }],
  });
  if (typeof picked === "string" && currentEpoch() === epoch) await importPaths([picked], { replaceId: clipId });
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
  const picked = await open({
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
    const more = relinked.length - 1;
    const left = snapshot.missing.length;
    const found = more > 0 ? ` and found ${more} more missing ${more === 1 ? "file" : "files"} there` : "";
    const still = left > 0 ? ` ${left} ${left === 1 ? "file is" : "files are"} still missing.` : "";
    toast({ kind: "info", text: `Relinked ${name}${found}.${still}`, action: undoAction(snapshot) });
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
      if (target) void useEditor.getState().edit(dropEdit(assetId, asset?.kind, target)).then(zoomPlaced);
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
  const n = before ? allClips(before.project).filter((c) => (c.content.type === "media" && c.content.assetId === asset.id) || (c.content.type === "graphic" && sceneImages(c.content.scene).includes(asset.id))).length : 0;
  const snap = await edit({ type: "removeAsset", assetId: asset.id });
  if (snap) toast({ kind: "info", text: n > 0 ? `Removed ${asset.name} and its ${n === 1 ? "clip" : `${n} clips`}` : `Removed ${asset.name}`, action: undoAction(snap) });
}
