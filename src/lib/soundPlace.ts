import { projectDuration } from "./project";
import { US, lastFrame } from "./time";
import type { Asset, Clip, MicWarning, Project } from "./types";

/** Where the last picture or text ends; sound after it is not exported. */
export const pictureEndUs = (project: Project) => project.tracks.filter((t) => t.kind !== "audio").reduce((m, t) => t.clips.reduce((n, c) => Math.max(n, c.startUs + c.durationUs), m), 0);

/** Where sound added at the playhead `timeUs` starts: there, or at the start of the video while the playhead stands at its end. */
export function soundStart(project: Project, timeUs: number): number {
  const end = pictureEndUs(project);
  return end > 0 && timeUs >= lastFrame(end, project.canvas.fps) ? 0 : timeUs;
}

/** How long a sound taking the place of the sound clip has to be: up to the end of the video, past which nothing is heard. */
export const heardUs = (project: Project, clip: Clip) => Math.min(clip.durationUs, Math.max(0, projectDuration(project) - clip.startUs));

/** In the last frame of the picture; a timeline of sound alone has no picture to end. */
export function atPictureEnd(project: Project, timeUs: number) {
  const end = pictureEndUs(project);
  return end > 0 && timeUs >= end - US / project.canvas.fps;
}

/**
 * Why a take cannot start at the playhead: at the end of a video with picture, as sound after the picture is not
 * exported. A timeline of sound alone grows with the take.
 */
export function videoEndReason(project: Project | undefined, timeUs: number) {
  return project && atPictureEnd(project, timeUs) ? "The video ends here. Move the playhead to where the voiceover starts." : null;
}

/** A take Nuzky recorded or a dub, which is a voice, never a song to cut to. */
export const isRecordedVoiceover = (asset: Asset | undefined) => !!asset && /[\\/]recordings[\\/]voiceover-[^\\/]+\.(wav|flac)$/.test(asset.path);

/** What the microphone's warning asks for, in one line. */
export const MIC_ADVICE: Record<MicWarning, string> = {
  loud: "Too loud, move back a little",
  quiet: "Too quiet, move closer",
  silent: "Nuzky hears nothing",
};
