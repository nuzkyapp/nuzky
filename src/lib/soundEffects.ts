import { create } from "zustand";
import { api } from "./api";
import { ROOM_TAIL_US, projectDuration, tailUs } from "./project";
import { choiceEdit, hasChoice, type Choice } from "./soundChoices";
import { editClips, findClip, sendPreview, useEditor } from "./store";
import type { Clip, Project } from "./types";

export const choose = (ids: string[], choice: Choice) => editClips(ids, (c) => (hasChoice(c, choice) ? null : choiceEdit(c, choice)));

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
  if (!clips.every((c) => mute(c) || (c.content.type === "media" && c.content.volume === 0))) return null;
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
