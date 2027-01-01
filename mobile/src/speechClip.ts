import type { Clip, Project } from './types';

/** The clip and the text and voice it was read with, when Nuzky read it aloud. */
export function spokenClip(project: Project, clipId: string) {
  const clip = project.tracks.flatMap((t) => t.clips).find((c) => c.id === clipId);
  const speech = clip && speechOf(project, clip);
  return clip && speech ? { clip, speech } : null;
}

export function speechOf(project: Project, { content }: Clip) {
  return content.type === 'media' ? project.assets.find((a) => a.id === content.assetId)?.speech : undefined;
}
