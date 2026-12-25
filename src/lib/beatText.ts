import { US, formatLength, formatTime } from "./time";
import type { BeatPlans, PastEnd, Rhythm, RhythmPlan } from "./types";

export const RHYTHMS: { id: Rhythm; label: string; does: string }[] = [
  { id: "calm", label: "Calm", does: "A cut on every bar after the intro." },
  { id: "builds", label: "Builds to the drop", does: "Every bar until the drop, then every beat." },
  { id: "fast", label: "Fast", does: "A cut on every beat after the intro." },
];

/** A file's name in a sentence: "City walk", not "City walk.m4a". */
export const songName = (name: string) => name.replace(/\.[a-z0-9]{2,4}$/i, "");
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
/** "a", "a and b", "a, b and c". */
export const listed = (parts: string[]) => (parts.length < 2 ? parts.join("") : `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}`);
const seconds = (us: number) => `${(us / US).toFixed(1)} s`;
/** Where the beat comes in after an intro worth naming; a beat from the first second has none. */
export const intro = (beatFromUs: number | null) => (beatFromUs !== null && beatFromUs >= US ? beatFromUs : null);

/** "1 title and 2 overlays": what keeps the video going after the cut ends. */
function layers({ titles, captions, overlays }: PastEnd) {
  const named = [titles > 0 && plural(titles, "title"), captions > 0 && plural(captions, "caption"), overlays > 0 && plural(overlays, "overlay")].filter((n): n is string => !!n);
  return named.length > 1 ? `${named.slice(0, -1).join(", ")} and ${named.at(-1)}` : named[0];
}

export function footage(plans: BeatPlans) {
  const { videos, pictures } = plans;
  if (pictures === 0) return `your ${plural(videos, "video")}`;
  if (videos === 0) return `your ${plural(pictures, "picture")}`;
  return `your ${videos + pictures} videos and pictures`;
}

/** Why a rhythm cuts the same as an earlier one, in one line, or what it does. */
export function describe(plan: RhythmPlan, plans: BeatPlans, song: string) {
  const does = RHYTHMS.find((r) => r.id === plan.rhythm)!.does;
  if (!plan.sameAs) return does;
  const other = RHYTHMS.find((r) => r.id === plan.sameAs)!.label;
  if (plan.rhythm === "builds" && plans.buildsDropUs === null) {
    const at = plans.beatFromUs;
    const why = plans.song.drops.some((d) => d.beatStarts) && at !== null ? `${song} drops where its beat starts, at ${formatTime(at, false)}` : `${song} has no drop${intro(at) ? " after its intro" : ""}`;
    return `${does} ${why}, so here this is the same as ${other}.`;
  }
  return `${does} Here it cuts the same as ${other}.`;
}

/** What cutting in this rhythm will do, before it is done: one line, a warning itself when `repeats`, its warnings, and the rest on demand. */
export function consequences(plan: RhythmPlan, plans: BeatPlans, song: string, keepSound: boolean) {
  const shorter = plans.songEndUs < plans.footageEndUs;
  const past = plan.pastEnd.titles + plan.pastEnd.captions + plan.pastEnd.overlays;
  // Titles and overlays past the cut keep the video going, so it ends with the last of them.
  const runsOn = past > 0 && plan.projectEndUs > plan.endUs;
  const line = [
    `${plural(plan.clips, "clip")} from ${footage(plans)}`,
    keepSound ? "their own sound kept" : "their sound muted",
    plan.captionsRemoved > 0 && `${plural(plan.captionsRemoved, "speech caption")} removed`,
    plan.repeated > 0 && `${plural(plan.repeated, "clip")} ${plan.repeated === 1 ? "repeats" : "repeat"} footage`,
  ]
    .filter(Boolean)
    .join(" · ");
  const until = intro(plans.beatFromUs);
  const before = until !== null ? `The first ${seconds(until)}, before the beat,` : null;
  const details = [
    plan.repeated > 0 && `Your videos run out, so ${plan.repeated} of the ${plan.clips} clips show footage again. More videos avoid it.`,
    before && (plan.introCut ? `${before} change shot on bar lines, as no video is that long.` : `${before} stay one shot.`),
    plan.captionsRemoved > 0 ? "The captions of the old speech go with it. Titles and stickers keep their time." : "Titles and stickers keep their time.",
    !shorter && `${runsOn ? "The cut ends" : "Ends"} on the bar at ${formatTime(plan.endUs)}.${plan.endUs < plans.songEndUs ? ` ${song} fades out over it.` : ""}`,
    plans.coverFrame && "Your cover shows a frame of the video. Choose it again after cutting.",
  ].filter((d): d is string => !!d);
  const warnings = [
    shorter && `${song} is shorter. ${runsOn ? "The cut ends" : "The video ends"} with it on the bar at ${formatTime(plan.endUs)}, ${seconds(plans.footageEndUs - plan.endUs)} shorter.`,
    !shorter && plan.endUs - plans.footageEndUs >= US && `The video grows with the song from ${formatLength(plans.footageEndUs)} to ${formatLength(plan.endUs)}. Trim the song first for a shorter video.`,
    runsOn && `${layers(plan.pastEnd)} ${past === 1 ? "runs" : "run"} past the cut until ${formatTime(plan.projectEndUs)}, so the video ends there, ${seconds(plan.projectEndUs - plan.endUs)} after the last clip.`,
    plans.videos + plans.pictures === 1 && plan.clips > 1
      ? "Only one video, so each clip goes on where the last stopped and the cuts hardly show."
      : plan.continued > 0 && `${plural(plan.continued, "cut")} won't show: no other video was long enough there, so the shot goes on across ${plan.continued === 1 ? "it" : "them"}.`,
    plan.beatAfterEnd && plans.beatFromUs !== null && `The beat comes in at ${formatTime(plans.beatFromUs, false)}, after the video ends, so nothing is cut to it.`,
  ].filter((w): w is string => !!w);
  return { line, repeats: plan.repeated > 0, warnings, details };
}

/** The song's tempo and where its beat comes in: "99 BPM · beat from 00:18". */
export const tempo = (plans: BeatPlans) => `${plans.bpm} BPM${intro(plans.beatFromUs) !== null ? ` · beat from ${formatTime(plans.beatFromUs!, false)}` : ""}`;

/** What a cut made of the videos, in one line. */
export const madeText = (plans: BeatPlans, made: { clips: number; captionsRemoved: number; keepSound: boolean }) =>
  `${plural(made.clips, "clip")} from ${footage(plans)}, ${made.keepSound ? "their own sound kept" : "their sound muted"}${made.captionsRemoved > 0 ? `. Removed ${plural(made.captionsRemoved, "speech caption")}` : ""}`;
