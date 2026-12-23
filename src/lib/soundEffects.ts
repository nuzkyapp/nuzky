import { create } from "zustand";
import { api } from "./api";
import { ROOM_TAIL_US, projectDuration, tailUs } from "./project";
import { editClips, findClip, sendPreview, useEditor } from "./store";
import type { Clip, EditCmd, Equalizer, Project, Room, RoomKind, VoiceEffect, VoiceEffectKind } from "./types";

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

export const choose = (ids: string[], choice: Choice) => editClips(ids, (c) => (hasChoice(c, choice) ? null : choiceEdit(c, choice)));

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

interface Listening {
  choice: Choice;
  ids: string[];
  /** Where playback stops: once the last of the clips has rung out. */
  untilUs: number;
  /** Where the playhead goes back to, unless the user moved it. */
  returnUs: number;
  seeks: number;
  /** Playback was asked for, so its end is the end of listening. */
  started: boolean;
  epoch: string | undefined;
}

/** Why nothing is heard of the clips, or null. */
export function silence(project: Project, clips: Clip[], previewMuted: boolean) {
  if (previewMuted) return "The preview is muted, so you hear nothing. Turn its sound on beside Play.";
  const mute = (c: Clip) => !!findClip(project, c.id)?.track.muted;
  if (!clips.every((c) => mute(c) || media(c)?.volume === 0)) return null;
  return clips.some(mute) ? "The track is muted, so you hear nothing." : "The volume is at 0, so you hear nothing.";
}

/** The choice the preview plays the clips with, without changing the project. */
export const useListening = create<{ now: Listening | null }>(() => ({ now: null }));

const sameChoice = (a: Choice, b: Choice) => a.group === b.group && a.id === b.id;
/** Counts the presses, so a slow start of one never plays over a newer one. */
let presses = 0;

/** Plays the clips with the choice from the playhead, or from their start when it is elsewhere; the same choice again stops. */
export async function listen(ids: string[], choice: Choice) {
  const { now } = useListening.getState();
  if (now && sameChoice(now.choice, choice)) return stopListening();
  const { snap, timeUs, playing, aiRun } = useEditor.getState();
  const clips = snap ? ids.flatMap((id) => findClip(snap.project, id)?.clip ?? []) : [];
  if (!snap || aiRun || clips.length === 0) return;
  const cmds = clips.flatMap((c) => choiceEdit(c, choice) ?? []);
  const press = ++presses;
  const ends = clips.map((c) => c.startUs + c.durationUs + (choice.group === "room" ? ROOM_TAIL_US[choice.id] : tailUs(c)));
  const LEFT_US = 1_000_000;
  const inside = clips.some((c) => timeUs >= c.startUs && timeUs < c.startUs + c.durationUs - Math.min(LEFT_US, c.durationUs / 2));
  const from = inside ? timeUs : Math.min(...clips.map((c) => c.startUs));
  const goesOn = !!now?.started && playing;
  const picture = snap.project.tracks.some((t) => t.kind !== "audio" && t.clips.length > 0);
  const untilUs = picture ? Math.min(Math.max(...ends), projectDuration(snap.project)) : Math.max(...ends);
  useListening.setState({
    now: { choice, ids, untilUs, started: goesOn, returnUs: now?.returnUs ?? timeUs, seeks: useEditor.getState().seeks, epoch: snap.sessionEpoch },
  });
  await sendPreview(cmds);
  if (press !== presses || goesOn) return;
  if (!inside) useEditor.getState().seek(from);
  const started = useListening.getState().now;
  if (started) useListening.setState({ now: { ...started, started: true, seeks: useEditor.getState().seeks } });
  await api.play();
}

/** Stops listening: the project plays as it is again and the playhead goes back. */
export function stopListening() {
  const { now } = useListening.getState();
  if (!now) return;
  presses++;
  useListening.setState({ now: null });
  const { seeks, seek } = useEditor.getState();
  void api.pause();
  void sendPreview(null);
  if (seeks === now.seeks) seek(now.returnUs);
}

useEditor.subscribe((s, before) => {
  const { now } = useListening.getState();
  if (!now) return;
  if (s.snap?.sessionEpoch !== now.epoch) {
    presses++;
    return useListening.setState({ now: null });
  }
  const edited = s.snap?.revision !== before.snap?.revision;
  const applied = () => now.ids.every((id) => {
    const clip = s.snap && findClip(s.snap.project, id)?.clip;
    return clip && hasChoice(clip, now.choice);
  });
  const ended = now.started && ((before.playing && !s.playing) || (s.playing && s.timeUs >= now.untilUs));
  if (ended || (s.aiRun && !before.aiRun) || (edited && !applied())) stopListening();
});
