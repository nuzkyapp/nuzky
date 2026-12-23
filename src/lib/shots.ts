import { perProject, projectDuration } from "./project";
import type { Asset, Clip, EditCmd, Project } from "./types";

// The empty shots of a project made from a template, and how footage goes in them.

/** A place a template keeps for the user's own footage; its picture's name says what belongs there. */
export interface EmptyShot {
  clip: Clip;
  asset: Asset;
}

/** The slowest a shorter video plays to fill its shot, as the engine's `MIN_FILL_SPEED`. */
const MIN_FILL_SPEED = 0.5;

/** The empty shots in the order they play; layer copies over one count as it, as the engine's `Project::empty_shots`. */
export const emptyShots: (project: Project) => EmptyShot[] = perProject((project) => {
  const empty = new Map(project.assets.filter((a) => a.emptyShot).map((a) => [a.id, a]));
  if (empty.size === 0) return [];
  const shots: EmptyShot[] = [];
  for (const clip of project.tracks.flatMap((t) => t.clips)) {
    const asset = clip.content.type === "media" ? empty.get(clip.content.assetId) : undefined;
    if (asset && !shots.some((s) => s.asset === asset && s.clip.startUs === clip.startUs && s.clip.durationUs === clip.durationUs)) shots.push({ clip, asset });
  }
  return shots.sort((a, b) => a.clip.startUs - b.clip.startUs);
});

/** The empty shot the clip `id` shows, itself or as the copy over one. */
export function shotOf(project: Project, id: string): EmptyShot | undefined {
  const clip = project.tracks.flatMap((t) => t.clips).find((c) => c.id === id);
  const content = clip?.content;
  if (!clip || content?.type !== "media") return undefined;
  return emptyShots(project).find((s) => s.asset.id === content.assetId && s.clip.startUs === clip.startUs);
}

/** The empty shot the preview shows at `timeUs`: the highest one there. */
export function shotAt(project: Project, timeUs: number): EmptyShot | undefined {
  const t = Math.min(timeUs, projectDuration(project) - 1);
  const here = emptyShots(project).filter((s) => s.clip.startUs <= t && t < s.clip.startUs + s.clip.durationUs);
  const layer = (s: EmptyShot) => project.tracks.findIndex((track) => track.clips.includes(s.clip));
  return here.sort((a, b) => layer(b) - layer(a))[0];
}

/** Whether the media can fill the shot: a picture always, a video when it is long enough at half speed. */
export function fillsShot(media: Pick<Asset, "kind"> & { durationUs?: number }, { clip }: EmptyShot): boolean {
  if (media.kind === "audio") return false;
  if (media.kind === "image" || media.durationUs === undefined) return true;
  return media.durationUs >= clip.durationUs * MIN_FILL_SPEED;
}

/**
 * Puts the media in the empty shots one after another, from the shot of the clip `from` on and then from the first one,
 * each in the next shot it is long enough for. Also what is left over: too short for every shot left, or more than there are.
 */
export function planFill(project: Project, media: Asset[], from: string | null): { edits: EditCmd[]; short: Asset[]; extra: Asset[] } {
  const shots = emptyShots(project);
  const first = from === null ? 0 : Math.max(0, shots.findIndex((s) => s.clip.id === (shotOf(project, from)?.clip.id ?? from)));
  const open = [...shots.slice(first), ...shots.slice(0, first)];
  const edits: EditCmd[] = [];
  const [short, extra]: [Asset[], Asset[]] = [[], []];
  for (const asset of media.filter((a) => a.kind !== "audio")) {
    if (open.length === 0) {
      extra.push(asset);
      continue;
    }
    const at = open.findIndex((s) => fillsShot(asset, s));
    if (at < 0) short.push(asset);
    else edits.push({ type: "replaceClip", clipId: open.splice(at, 1)[0].clip.id, assetId: asset.id });
  }
  return { edits, short, extra };
}
