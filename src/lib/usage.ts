import type { Asset, Clip, Project } from "./types";

/** Music from YouTube, sounds AI made and the user's own have no credit; their files in the library are named after them. */
const KEPT_FILE = /^(youtube-[\w-]{11}|(?:openai|openrouter|elevenlabs)-[a-z\d]+|own-[\da-f]{32})\.\w+$/;

/** Ids of the library sounds the project already has. A credited video, such as one from YouTube, is no sound. */
export const librarySounds = (assets: Asset[]) =>
  new Set(
    assets.flatMap((a) => {
      if (a.kind !== "audio") return [];
      if (a.credit) return [`${a.credit.source}:${a.credit.id}`];
      const kept = KEPT_FILE.exec(a.path.split(/[\\/]/).pop() ?? "")?.[1];
      return kept ? [kept.replace("-", ":")] : [];
    }),
  );

/** The pictures a graphic's scene shows in its image nodes, in both of its layouts. */
export function sceneImages(scene: unknown): string[] {
  const found: string[] = [];
  const walk = (node: unknown) => {
    if (!node || typeof node !== "object") return;
    const n = node as { type?: unknown; assetId?: unknown; children?: unknown };
    if (n.type === "image" && typeof n.assetId === "string") found.push(n.assetId);
    if (Array.isArray(n.children)) n.children.forEach(walk);
  };
  const s = scene as { root?: unknown; portrait?: { root?: unknown } } | null;
  walk(s?.root);
  walk(s?.portrait?.root);
  return found;
}
/** The assets a clip shows: its media and the picture behind a person, or the pictures in a graphic. */
export const clipAssets = (c: Clip): string[] =>
  c.content.type === "media" ? [c.content.assetId, ...(c.content.background?.type === "image" ? [c.content.background.assetId] : [])] : c.content.type === "graphic" ? sceneImages(c.content.scene) : [];

/** How many clips show or play the asset, which go with it when it is removed. */
export const clipsOf = (project: Project, assetId: string) =>
  project.tracks
    .flatMap((t) => t.clips)
    .filter((c) => (c.content.type === "media" && c.content.assetId === assetId) || (c.content.type === "graphic" && sceneImages(c.content.scene).includes(assetId))).length;

/** What was removed, one item by its name or `several`, with how many clips went with it. */
export const removedText = (name: string, clips: number, several = false) =>
  clips > 0 ? `Removed ${name} and ${several ? "their" : "its"} ${clips === 1 ? "clip" : `${clips} clips`}` : `Removed ${name}`;

/** What on the timeline needs credit in the video's description, by kind: "1 video and 2 sounds need credit"; null when nothing does. */
export function creditsNeeded(project: Project): string | null {
  const used = new Set(
    project.tracks.flatMap((t) => t.clips.flatMap((c) => (c.content.type === "media" ? [c.content.assetId] : c.content.type === "graphic" ? sceneImages(c.content.scene) : []))),
  );
  const credited = project.assets.filter((a) => a.credit?.license === "by" && used.has(a.id));
  if (!credited.length) return null;
  const parts = (["video", "image", "audio"] as const)
    .map((kind) => [credited.filter((a) => a.kind === kind).length, { video: "video", image: "picture", audio: "sound" }[kind]] as const)
    .filter(([n]) => n > 0)
    .map(([n, word]) => `${n} ${word}${n === 1 ? "" : "s"}`);
  const what = parts.length > 1 ? `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}` : parts[0];
  return `${what} ${credited.length === 1 ? "needs" : "need"} credit`;
}
