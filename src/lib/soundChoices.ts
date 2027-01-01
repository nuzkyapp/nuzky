import { projectDuration, tailUs } from "./project";
import type { Clip, EditCmd, Equalizer, Project, Room, RoomKind, VoiceEffect, VoiceEffectKind } from "./types";

// The voice changer, the equalizer and the rooms, for the desktop's inspector and the phone's Voice, so this imports
// nothing of Tauri, the store or the DOM.

/** What the voice changer and a room start at, as in the engine (`crates/engine/src/model.rs`). */
export const VOICE_STRENGTH = 0.7;
export const ROOM_STRENGTH = 0.5;
export const EQUALIZER_DB = 12;

export const VOICES: { id: VoiceEffectKind; label: string }[] = [
  { id: "none", label: "None" },
  { id: "higher", label: "Higher" },
  { id: "lower", label: "Lower" },
  { id: "robot", label: "Robot" },
  { id: "telephone", label: "Telephone" },
  { id: "megaphone", label: "Megaphone" },
  { id: "radio", label: "Old radio" },
];

export const ROOMS: { id: RoomKind; label: string }[] = [
  { id: "none", label: "None" },
  { id: "echo", label: "Echo" },
  { id: "smallRoom", label: "Small room" },
  { id: "largeRoom", label: "Large room" },
  { id: "hall", label: "Hall" },
];

export const EQUALIZERS: { id: string; label: string; title: string; bands: Equalizer }[] = [
  { id: "flat", label: "None", title: "The sound as it is", bands: { bassDb: 0, midDb: 0, trebleDb: 0 } },
  { id: "clear", label: "Clearer", title: "Less boom and clearer words", bands: { bassDb: -4, midDb: 0, trebleDb: 5 } },
  { id: "warm", label: "Warm", title: "A fuller, softer voice", bands: { bassDb: 4, midDb: 0, trebleDb: -3 } },
  { id: "boom", label: "Less boom", title: "For a voice close to the microphone", bands: { bassDb: -8, midDb: 0, trebleDb: 0 } },
  { id: "bass", label: "More bass", title: "For music", bands: { bassDb: 7, midDb: 0, trebleDb: 0 } },
  { id: "harsh", label: "Less harsh", title: "Softer high tones", bands: { bassDb: 0, midDb: 0, trebleDb: -6 } },
];

export const FLAT = EQUALIZERS[0].bands;
const media = (clip: Clip) => (clip.content.type === "media" ? clip.content : null);
export const voiceOf = (clip: Clip): VoiceEffect => media(clip)?.voiceEffect ?? { kind: "none", strength: VOICE_STRENGTH };
export const roomOf = (clip: Clip): Room => media(clip)?.room ?? { kind: "none", strength: ROOM_STRENGTH };
export const equalizerOf = (clip: Clip): Equalizer => media(clip)?.equalizer ?? FLAT;
export const sameBands = (a: Equalizer, b: Equalizer) => a.bassDb === b.bassDb && a.midDb === b.midDb && a.trebleDb === b.trebleDb;

/** One of the choices of the Voice changer, Equalizer or Echo and rooms section. */
export type Choice = { group: "voice"; id: VoiceEffectKind } | { group: "room"; id: RoomKind } | { group: "equalizer"; id: string };

/** The edit that gives `clip` the choice; choosing what it has keeps its strength. */
export function choiceEdit(clip: Clip, choice: Choice): EditCmd | null {
  if (!media(clip)) return null;
  const update = { type: "updateClip", clipId: clip.id } as const;
  if (choice.group === "voice") return { ...update, voiceEffect: voiceOf(clip).kind === choice.id ? voiceOf(clip) : { kind: choice.id, strength: VOICE_STRENGTH } };
  if (choice.group === "room") return { ...update, room: roomOf(clip).kind === choice.id ? roomOf(clip) : { kind: choice.id, strength: ROOM_STRENGTH } };
  return { ...update, equalizer: EQUALIZERS.find((e) => e.id === choice.id)?.bands ?? FLAT };
}

export function hasChoice(clip: Clip, choice: Choice) {
  if (choice.group === "voice") return voiceOf(clip).kind === choice.id;
  if (choice.group === "room") return roomOf(clip).kind === choice.id;
  return sameBands(equalizerOf(clip), EQUALIZERS.find((e) => e.id === choice.id)?.bands ?? FLAT);
}

/** How much of what the clips' rooms ring on with the end of the video cuts off. */
export function cutTailUs(project: Project, clips: Clip[]) {
  const end = projectDuration(project);
  return Math.max(0, ...clips.filter((c) => tailUs(c) > 0 && c.startUs < end).map((c) => c.startUs + c.durationUs + tailUs(c) - end));
}

/** The clip whose last frame can be held at the end of the video, so a room rings out. */
export function lastShot(project: Project): Clip | null {
  const last = project.tracks.find((t) => t.id === "main")?.clips.at(-1);
  const c = last && media(last);
  if (!last || !c || c.speed === 0 || last.startUs + last.durationUs < projectDuration(project)) return null;
  return project.assets.find((a) => a.id === c.assetId)?.kind === "video" ? last : null;
}
