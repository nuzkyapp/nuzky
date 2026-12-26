import { clipOffset, cropAndMasks, keyframeTolerance, ownTransform, transformAt, transformAtPlayhead, transformEdits, upsertKeyframe } from "./keyframes";
import { LIMITS } from "./limits";
import { DEFAULT_TRANSFORM } from "./presets";
import { US } from "./time";
import type { Clip, CopiedClip, EditCmd, Project, RoomKind, TimeRange, Track, Transform } from "./types";

// What a project holds and the edits the actions on its clips make, without the app around them: the phone's editor
// (mobile/src/editor) uses these too, so nothing here may reach for Tauri, the page or the store.

/**
 * Caches a value derived from a project. Snapshots are never changed in place, so a new value means a new
 * project object. Selectors run on every playback frame (the store holds the playhead), so what they derive
 * from the whole project must not be rebuilt each time.
 */
export function perProject<T>(derive: (project: Project) => T): (project: Project) => T {
  const cache = new WeakMap<Project, T>();
  return (project) => {
    if (!cache.has(project)) cache.set(project, derive(project));
    return cache.get(project) as T;
  };
}

export const allClips: (project: Project) => Clip[] = perProject((project) => project.tracks.flatMap((t) => t.clips));

export const lockedClips: (project: Project) => Set<string> = perProject((project) => new Set(project.tracks.flatMap((t) => (t.locked ? t.clips.map((c) => c.id) : []))));

const lockedMain = (project: Project) => project.tracks.find((t) => t.id === MAIN_TRACK && t.locked);

/** How long each room rings on after its clip, as in the engine (`Room::tail_us`). */
export const ROOM_TAIL_US: Record<RoomKind, number> = { none: 0, echo: 2_000_000, smallRoom: 400_000, largeRoom: 1_000_000, hall: 2_300_000 };

/** How long the clip's sound rings on after it. */
export const tailUs = ({ content: c }: Clip) => (c.type === "media" && c.volume > 0 ? ROOM_TAIL_US[c.room?.kind ?? "none"] : 0);

/**
 * Where the video ends: at the last picture or text, or at the last sound when there is no
 * picture. Music running past the picture is cut, like the engine's `Project::duration_us`.
 */
export const projectDuration: (project: Project) => number = perProject((project) => {
  const end = (audio: boolean) =>
    project.tracks
      .filter((t) => (t.kind === "audio") === audio)
      .reduce((m, t) => t.clips.reduce((n, c) => Math.max(n, c.startUs + c.durationUs + (audio ? tailUs(c) : 0)), m), 0);
  return end(false) || end(true);
});

/**
 * Every start and end of a clip on any track, captions included, and the start of the video, in order. Music
 * running past the video's end has no edge there, as the playhead cannot go past it.
 */
export const clipEdges: (project: Project) => number[] = perProject((project) =>
  [...new Set([0, ...allClips(project).flatMap((c) => [c.startUs, c.startUs + c.durationUs])])]
    .filter((e) => e <= projectDuration(project))
    .sort((a, b) => a - b),
);

/** The edge of a clip before (`dir` -1) or after (1) `timeUs`, else null. */
export function edgeBeside(project: Project, timeUs: number, dir: 1 | -1): number | null {
  const edges = clipEdges(project);
  return (dir > 0 ? edges.find((e) => e > timeUs) : edges.findLast((e) => e < timeUs)) ?? null;
}

/** The end of the last clip of any kind, so the timeline also shows music past the video's end. */
export const contentEnd: (project: Project) => number = perProject((project) => allClips(project).reduce((m, c) => Math.max(m, c.startUs + c.durationUs), 0));

export function findClip(project: Project, id: string): { clip: Clip; track: Track } | null {
  for (const track of project.tracks) {
    const clip = track.clips.find((c) => c.id === id);
    if (clip) return { clip, track };
  }
  return null;
}

/** Display order: overlays and text above the main track, audio below. */
export function displayTracks(project: Project): Track[] {
  const visual = project.tracks.filter((t) => t.kind !== "audio").reverse();
  const audio = project.tracks.filter((t) => t.kind === "audio");
  return [...visual, ...audio];
}

export const MAIN_TRACK = "main";

/** The widest zoom, in pixels per second: a two-hour video still fits the timeline. */
export const MIN_ZOOM = 0.1;

export function isCaptionTrack(track: Track) {
  return track.kind === "text" && track.name === "Captions";
}

/** Captions made from the transcript, not a translation of them (`Track.translation`). */
export function isSpeechCaptionTrack(track: Track) {
  return isCaptionTrack(track) && !track.translation;
}

export function mainClips(project: Project): Clip[] {
  return project.tracks.find((t) => t.id === MAIN_TRACK)?.clips ?? [];
}

/** The playhead is inside the clip with at least one frame left on each side. */
export function canSplitClip(clip: Clip, timeUs: number, fps: number) {
  const min = US / fps;
  return timeUs > clip.startUs + min && timeUs < clip.startUs + clip.durationUs - min;
}

/**
 * Selected clips under the playhead, or the main-track clip under it when no selected clip is.
 * A selected clip that the playhead only touches at its edge keeps the action on itself, so it
 * does nothing rather than cutting the main track instead.
 */
export function splitTargets(project: Project, selection: string[], timeUs: number): Clip[] {
  const touched = allClips(project).filter((c) => selection.includes(c.id) && timeUs >= c.startUs && timeUs <= c.startUs + c.durationUs);
  const under = (c: Clip) => canSplitClip(c, timeUs, project.canvas.fps);
  return (touched.length > 0 ? touched : lockedMain(project) ? [] : mainClips(project)).filter(under);
}

/** Why `S`, `Q` and `W` have no clip to act on, as what to do next; null when they have one. */
export function splitBlocker(project: Project, selection: string[], timeUs: number): string | null {
  if (splitTargets(project, selection, timeUs).length > 0) return null;
  const main = lockedMain(project);
  const touched = allClips(project).some((c) => selection.includes(c.id) && timeUs >= c.startUs && timeUs <= c.startUs + c.durationUs);
  if (main && !touched && main.clips.some((c) => canSplitClip(c, timeUs, project.canvas.fps))) return `unlock the ${main.name || "Video"} track`;
  const candidates = [...allClips(project).filter((c) => selection.includes(c.id)), ...mainClips(project)];
  const atEdge = candidates.some((c) => timeUs >= c.startUs && timeUs <= c.startUs + c.durationUs);
  return atEdge ? "move the playhead at least a frame away from the clip's edge" : "move the playhead over a clip";
}

/** A video clip at speed 0: the frame at its source in, held for the whole clip, silent. */
export const isFreeze = (clip: Clip) => clip.content.type === "media" && clip.content.speed === 0;

export const onVideoTrack = (project: Project, id: string) => findClip(project, id)?.track.kind === "video";

/** The clips in `ids` as copied, with their tracks, earliest first. */
export function copiesOf(project: Project, ids: string[]): CopiedClip[] {
  return project.tracks
    .flatMap((t) => t.clips.filter((c) => ids.includes(c.id)).map((clip) => ({ clip, trackId: t.id, trackKind: t.kind, keepInPlace: t.keepInPlace })))
    .sort((a, b) => a.clip.startUs - b.clip.startUs);
}

/** Which clips share a look: those on a kind of track, but a shape, an adjustment layer or a graphic only with its own kind, as the engine pastes. */
const lookOf = (trackKind: Track["kind"], content: Clip["content"]) => (content.type === "shape" || content.type === "adjustment" || content.type === "graphic" ? content.type : trackKind);

/** Each selected clip with the copied clip it takes its attributes from: the earliest copied clip of its kind. */
export function attributeTargets(project: Project, selection: string[], clipboard: CopiedClip[] | null): { source: CopiedClip; clipIds: string[] }[] {
  const groups = new Map<string, { source: CopiedClip; clipIds: string[] }>();
  for (const id of selection) {
    const found = findClip(project, id);
    const kind = found && lookOf(found.track.kind, found.clip.content);
    const source = clipboard?.find((c) => lookOf(c.trackKind, c.clip.content) === kind);
    if (!kind || !source) continue;
    groups.set(kind, { source, clipIds: [...(groups.get(kind)?.clipIds ?? []), id] });
  }
  return [...groups.values()];
}

/** Why a clip's sound cannot be detached, or null when it can. */
export function detachBlocker(project: Project, clip: Clip): string | null {
  const c = clip.content;
  if (c.type !== "media") return "Text clips have no sound";
  const asset = project.assets.find((a) => a.id === c.assetId);
  if (!asset || asset.kind !== "video" || findClip(project, clip.id)?.track.kind === "audio") return "Only video clips have sound to detach";
  if (isFreeze(clip)) return "A freeze frame has no sound";
  if (!asset.hasAudio) return "This video has no sound";
  if (c.volume <= 0) return "Sound is already detached or muted";
  return null;
}

/** Why a clip's sound cannot be split into voice and background, or null when it can. */
export function splitSoundBlocker(project: Project, clip: Clip): string | null {
  const c = clip.content;
  if (c.type !== "media") return "Only clips with sound split into voice and background";
  if (isFreeze(clip)) return "A freeze frame has no sound";
  if (!project.assets.find((a) => a.id === c.assetId)?.hasAudio) return "This clip has no sound";
  if ((c.stem ?? "full") !== "full") return "This sound is already split";
  if (c.volume <= 0) return findClip(project, clip.id)?.track.kind === "audio" ? "This clip is muted" : "Sound is already on its own track or muted";
  return null;
}

/** What a clip that plays a part of its file's sound is called, null for the whole. */
export const stemName = (clip: Clip) => (clip.content.type !== "media" ? null : clip.content.stem === "voice" ? "Voice" : clip.content.stem === "background" ? "Background" : null);

/** Sound fades move in steps of 0.1 s, in the inspector and on the timeline alike. */
export const FADE_STEP_US = US / 10;

/** The longest sound fade at each end of a clip: half its length, at most 10 s, on a whole step. */
export const maxFadeUs = (durationUs: number) => Math.min(10 * US, Math.floor(durationUs / 2 / FADE_STEP_US) * FADE_STEP_US);

/** The longest entry or exit animation of a clip: its length, at most 5 s, in whole steps of 0.1 s. */
export const maxAnimationUs = (durationUs: number) => Math.min(5 * US, Math.max(1, Math.floor(durationUs / (US / 10))) * (US / 10));

/** The kinds of clips a look copied from `clipboard` goes onto: "a text clip or an audio clip". */
export function lookNames(clipboard: CopiedClip[]): string {
  const names = { text: "a text clip", video: "a video or image clip", audio: "an audio clip", shape: "a shape", adjustment: "an adjustment layer", graphic: "a graphic" };
  return [...new Set(clipboard.map((c) => names[lookOf(c.trackKind, c.clip.content)]))].join(" or ");
}

/** The edits that copy the clips `ids`: main-track copies first, as each pushes what follows it on the other tracks along, which must not take a copy made before it. */
export function duplicateEdits(project: Project, ids: string[]): EditCmd[] {
  const onMain = (id: string) => mainClips(project).some((c) => c.id === id);
  return [...ids.filter(onMain), ...ids.filter((id) => !onMain(id))].map((clipId) => ({ type: "duplicateClip", clipId }));
}

/** The edits that split those of the clips `ids` that `atUs` can split. */
export function splitEdits(project: Project, ids: string[], atUs: number): EditCmd[] {
  return ids.flatMap((id): EditCmd[] => {
    const found = findClip(project, id);
    return found && canSplitClip(found.clip, atUs, project.canvas.fps) ? [{ type: "splitClip", clipId: id, atUs }] : [];
  });
}

/**
 * The edits that delete the part of the clips `ids` left or right of `atUs`, and where the first part cut from the left
 * of a main-track clip began: what was right of the playhead starts there now.
 */
export function sideEdits(project: Project, ids: string[], side: "left" | "right", atUs: number): { cmds: EditCmd[]; cutAtUs: number | null } {
  const trims: EditCmd[] = [];
  const ranges: TimeRange[] = [];
  let cutAtUs: number | null = null;
  for (const id of ids) {
    const found = findClip(project, id);
    if (!found || !canSplitClip(found.clip, atUs, project.canvas.fps)) continue;
    const { clip, track } = found;
    const end = clip.startUs + clip.durationUs;
    const c = clip.content;
    if (track.id === MAIN_TRACK) {
      ranges.push(side === "left" ? { startUs: clip.startUs, endUs: atUs } : { startUs: atUs, endUs: end });
      if (side === "left") cutAtUs = Math.min(cutAtUs ?? clip.startUs, clip.startUs);
    } else if (side === "right") {
      trims.push({ type: "trimClip", clipId: id, startUs: clip.startUs, durationUs: atUs - clip.startUs, sourceInUs: null });
    } else {
      const sourceInUs = c.type === "media" ? c.sourceInUs + Math.round((atUs - clip.startUs) * c.speed) : null;
      trims.push({ type: "trimClip", clipId: id, startUs: atUs, durationUs: end - atUs, sourceInUs });
    }
  }
  // Trims first, at today's positions; the ripple then moves everything after the cut.
  const keepTrackIds = project.unlinked ? project.tracks.filter((t) => t.id !== MAIN_TRACK).map((t) => t.id) : null;
  return { cmds: ranges.length > 0 ? [...trims, { type: "rippleDeleteRanges", ranges, keepTrackIds }] : trims, cutAtUs };
}

/** The edits that turn a picture or text a quarter turn clockwise, its keyframes by the same angle; null for what cannot turn. */
export function rotateEdits(clip: Clip, track: Track): EditCmd[] | null {
  if (track.kind === "audio" || clip.content.type === "adjustment") return null;
  // Past 180° the clip's own angle goes the short way round; keyframes move by the same amount so their sweep stays.
  const turn = clip.content.transform.rotation + 90 > 180 ? -270 : 90;
  return transformEdits(clip, (t) => ({ ...t, rotation: t.rotation + turn }));
}

/** Where captions nobody moved sit and how large, as the engine's `caption_layout`. */
export function captionPlace(canvas: Project["canvas"]) {
  const { vertical, wide, other } = LIMITS.captionLayouts;
  const { y, scale } = canvas.safeArea ? vertical : canvas.width >= canvas.height * 1.3 ? wide : other;
  return { y, scale };
}

/**
 * The edits that put a picture or text back where a new one goes and take its keyframes off. New text is centred;
 * captions sit low in the frame, where the engine puts them. The crop and masks at `timeUs` stay: they have sections and
 * resets of their own. A flipped picture shows as recorded again.
 */
export function resetEdits(clip: Clip, track: Track, timeUs: number, canvas: Project["canvas"]): EditCmd[] {
  const transform = { ...DEFAULT_TRANSFORM, ...(isCaptionTrack(track) ? captionPlace(canvas) : {}), ...cropAndMasks(transformAtPlayhead(clip, timeUs)) };
  return [
    { type: "updateClip", clipId: clip.id, transform, ...(clip.content.type === "media" && { flipHorizontal: false, flipVertical: false }) },
    { type: "setKeyframes", clipId: clip.id, keyframes: [] },
  ];
}

/**
 * The edit that moves the clips `ids` of `track` a layer up or down: onto a new track right past the next video or text
 * track. Null for sound and the main track, and where there is no layer to go past; nothing goes below the main track.
 */
export function restackEdit(project: Project, track: Track, ids: string[], up: boolean): EditCmd | null {
  if (track.kind === "audio" || track.id === MAIN_TRACK) return null;
  const visual = project.tracks.filter((t) => t.kind !== "audio");
  const past = visual[visual.findIndex((t) => t.id === track.id) + (up ? 1 : -1)];
  const first = track.clips.find((c) => c.id === ids[0]);
  if (!past || !first || (!up && past.id === MAIN_TRACK)) return null;
  const newTrack = up ? "above" : "below";
  return ids.length > 1
    ? { type: "moveClips", clipIds: ids, offsetUs: 0, trackId: past.id, newTrack }
    : { type: "moveClip", clipId: first.id, trackId: past.id, startUs: first.startUs, newTrack };
}

/** What a clip offers to a shared edit. */
export function clipFacts(project: Project, { clip, track }: { clip: Clip; track: Track }) {
  const c = clip.content;
  const asset = c.type === "media" ? project.assets.find((a) => a.id === c.assetId) : undefined;
  const onAudioTrack = track.kind === "audio";
  return {
    transform: !onAudioTrack && c.type !== "adjustment",
    adjust: c.type === "media" && !onAudioTrack && asset?.kind !== "audio",
    sound: c.type === "media" && c.speed !== 0 && (onAudioTrack || !!asset?.hasAudio),
    speed: c.type === "media" && c.speed !== 0 && !c.ramp?.length && asset?.kind !== "image",
    text: c.type === "text",
    kind: c.type === "text" ? (isCaptionTrack(track) ? "caption" : "text") : c.type === "adjustment" || c.type === "shape" || c.type === "graphic" ? c.type : onAudioTrack ? "audio" : (asset?.kind ?? "video"),
  };
}

export type TransformPatch = Partial<Transform> | ((current: Transform) => Partial<Transform>);

/**
 * The edit that writes a transform the way CapCut does: a clip with keyframes gets a keyframe at `timeUs`, a clip
 * without keyframes changes its single transform. `patch` is merged into the transform there as it is when the edit is
 * sent, so quick edits never undo each other.
 */
export function transformEdit(clip: Clip, project: Project, timeUs: number, patch: TransformPatch): EditCmd {
  const offset = clipOffset(clip, timeUs);
  const current = transformAt(clip, ownTransform(clip), offset);
  const transform = { ...current, ...(typeof patch === "function" ? patch(current) : patch) };
  if (clip.keyframes.length === 0) return { type: "updateClip", clipId: clip.id, transform };
  return { type: "setKeyframes", clipId: clip.id, keyframes: upsertKeyframe(clip, offset, transform, keyframeTolerance(project.canvas.fps)) };
}
