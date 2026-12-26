import { COVER_FORMATS, frameGone, thumbnailOf } from "./coverParts";
import { CAPTION_STYLES, canvasUnit, isLook } from "./presets";
import { isCaptionTrack, mainClips } from "./project";
import { isRecordedVoiceover } from "./soundPlace";
import { removablePauses, speechBlocker } from "./transcript";
import type { Clip, Project, TranscriptView } from "./types";

// Which steps of a finished video a project has, for Tools on the computer and Project on the phone, so nothing here may
// reach for Tauri, the page or the store.

export const counted = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

/** What is left to do about the speech: recognise it, cut what the transcript found, or read there why it cannot be shown. */
export type SpeechStatus = { detail: string; done?: boolean; next?: "transcribe" | "cleanUp" | "open" };

/** `view` is null until the transcript is read; `error` is why it could not be. */
export function speechStatus(project: Project, view: TranscriptView | null, error: string | null): SpeechStatus {
  const blocker = speechBlocker(project);
  if (blocker) return { detail: blocker };
  if (error) return { detail: error, next: "open" };
  if (!view) return { detail: "Checking…" };
  if (view.unavailable.length > 0) return { detail: view.unavailable[0].reason, next: "open" };
  if (view.untranscribed.length > 0) return { detail: view.words.length ? "Partly transcribed" : "Not transcribed", next: "transcribe" };
  if (view.words.length === 0) return { detail: "No words recognised" };
  const left = [
    view.retakes && counted(view.retakes, "retake"),
    view.fillers && counted(view.fillers, "filler word"),
    view.hesitations.length && counted(view.hesitations.length, "hesitation"),
    removablePauses(view).count && counted(removablePauses(view).count, "pause"),
  ].filter(Boolean);
  return left.length ? { detail: left.join(", "), next: "cleanUp" } : { detail: "Nothing left to cut", done: true };
}

/** Whether every heard clip is transcribed, which suggesting zooms waits for as cuts do. */
export const transcribed = (view: TranscriptView | null) => !!view?.words.length && !view.untranscribed.length;

/** How many captions there are, and the built-in style all of them have. */
export function captionsOf(project: Project) {
  const clips = project.tracks.filter(isCaptionTrack).flatMap((t) => t.clips);
  const looks = clips.map(({ content: c, animIn, animOut }) => (c.type === "text" ? CAPTION_STYLES.find((p) => isLook(p, c.style, animIn, animOut, canvasUnit(project.canvas))) : undefined));
  const style = looks.every((l) => l === looks[0]) ? looks[0]?.name : undefined;
  return { count: clips.length, style };
}

/** The names of the sounds on the sound tracks, without recorded voiceovers. */
export function soundsOf(project: Project) {
  return project.tracks
    .filter((t) => t.kind === "audio")
    .flatMap((t) => t.clips)
    .flatMap((c) => {
      const content = c.content;
      const asset = content.type === "media" ? project.assets.find((a) => a.id === content.assetId) : undefined;
      return asset?.kind === "audio" && !isRecordedVoiceover(asset) ? [asset.name] : [];
    });
}

/**
 * Main-track clips that zoom: a punch-in scales a piece above the clips around it, a camera move keys its transform.
 * Framing the whole video bigger alike is not a zoom.
 */
export function zoomedClips(project: Project) {
  const clips = mainClips(project).filter((c) => c.content.type === "media");
  const scaleOf = (c: Clip) => (c.content.type === "media" ? c.content.transform.scale : 1);
  const base = Math.min(...clips.filter((c) => !c.keyframes.length).map(scaleOf));
  return clips.filter((c) => c.keyframes.length || scaleOf(c) > base + 0.005).length;
}

/** The formats that have a cover, and whether each still has its frame, which a cut can take out of the video. */
export function coversOf(project: Project) {
  const formats = COVER_FORMATS.filter((f) => thumbnailOf(project, f.id));
  const gone = formats.filter((f) => frameGone(project, thumbnailOf(project, f.id)!));
  const names = (of: typeof formats) => of.map((f) => f.short).join(" and ");
  const detail = gone.length ? `${names(gone)} ${gone.length > 1 ? "need" : "needs"} another frame` : names(formats) || "None";
  return { formats, done: formats.length > 0 && gone.length === 0, detail };
}

/** The song a beat cut goes to: a sound on a music track, the one an agent's cut_to_beats would take when it is alone. */
export function musicClipOf(project: Project): { trackId: string; clipId: string; name: string } | null {
  for (const track of project.tracks) {
    if (track.kind !== "audio" || !track.keepInPlace) continue;
    for (const clip of track.clips) {
      const c = clip.content;
      const asset = c.type === "media" ? project.assets.find((a) => a.id === c.assetId) : undefined;
      if (asset?.hasAudio && !isRecordedVoiceover(asset)) return { trackId: track.id, clipId: clip.id, name: asset.name };
    }
  }
  return null;
}
