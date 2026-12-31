import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { soundStart, videoEndReason, pictureEndUs } from "./soundPlace";
import { previewSound, stopPreview, useSounds } from "./sounds";
import { isCaptionTrack } from "./project";
import { paneShown } from "./settings";
import { showLane } from "./splitSound";
import { aiLocked, currentEpoch, findClip, undoAction, useEditor, whenIdle, ifEnded } from "./store";
import { formatDuration, formatTime } from "./time";
import type { Clip, JobEvent, Project, Speech, VoiceInfo } from "./types";
import { setVoiceoverMode, useVoiceover } from "./voiceover";

const VOICE_KEY = "nuzky.readAloudVoice";
const CAPTIONS_KEY = "nuzky.readAloudCaptions";

/** The job that downloads a voice, also when an agent asked for it. */
export const voiceJob = (voice: string) => `voice-model:${voice}`;

interface Draft {
  text: string;
  voice: string;
}

/** Reading text aloud in the voiceover panel (`src-tauri/src/read_aloud.rs`). */
export const useReadAloud = create<{
  /** Null until known. */
  voices: VoiceInfo[] | null;
  /** Why no voice can speak on this computer. */
  unavailable: string | null;
  /** Why the voices of the ElevenLabs account could not be listed. */
  onlineFailed: string | null;
  /** The voice picked last, for new speech; empty until one is. */
  voice: string;
  /** Also make captions of the words. */
  captions: boolean;
  /** The text being read, to go on the timeline or to be played, with what was selected when it started. */
  job: (Draft & { id: string; adds: boolean; selection: string[] }) | null;
  /** Why the last text could not be read. */
  failed: string | null;
  /** Changes to speech on the timeline that is not read again yet, by clip. */
  drafts: Record<string, Draft>;
  /** The voice whose download waits for the person's yes. */
  asking: VoiceInfo | null;
  /** Why the last download of voices failed, by the model they share. */
  notDownloaded: Record<string, string>;
}>(() => ({
  voices: null,
  unavailable: null,
  onlineFailed: null,
  voice: localStorage.getItem(VOICE_KEY) ?? "",
  captions: localStorage.getItem(CAPTIONS_KEY) === "true",
  job: null,
  failed: null,
  drafts: {},
  asking: null,
  notDownloaded: {},
}));

// Another project opened: its speech stopped with it (`jobs::stop_project_work`).
useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap?.sessionEpoch !== prev.snap.sessionEpoch) useReadAloud.setState({ job: null, failed: null, drafts: {} });
});

/** Reads the voices again, as a download makes one ready. */
export async function loadVoices() {
  try {
    const voices = await api.voices();
    const { voice } = useReadAloud.getState();
    useReadAloud.setState({ voices, unavailable: null, voice: voices.some((v) => v.id === voice) ? voice : "" });
  } catch (e) {
    useReadAloud.setState({ unavailable: plainError(errorText(e)) });
  }
}

let voicesAsked = 0;

/** Lists the voices again with those the user added at ElevenLabs since, once in ten minutes when that works. */
export async function refreshOnlineVoices(now = false) {
  if (!now && !useReadAloud.getState().onlineFailed && Date.now() - voicesAsked < 10 * 60_000) return;
  voicesAsked = Date.now();
  const onlineFailed = await api.elevenLabsVoices().then(
    () => null,
    (e) => errorText(e),
  );
  useReadAloud.setState({ onlineFailed });
  await loadVoices();
}

/** What a clip says when it was read aloud from text. */
export function speechOf(project: Project, clip: Clip | undefined): Speech | null {
  const content = clip?.content;
  return content?.type === "media" ? (project.assets.find((a) => a.id === content.assetId)?.speech ?? null) : null;
}

/** The one selected clip when it was read aloud, whose text the panel then changes. */
export function selectedSpeech(project: Project | undefined, selection: string[]): { clip: Clip; speech: Speech } | null {
  const clip = project && selection.length === 1 ? findClip(project, selection[0])?.clip : undefined;
  const speech = project ? speechOf(project, clip) : null;
  return clip && speech ? { clip, speech } : null;
}

export function pickVoice(voice: string) {
  stopSample();
  localStorage.setItem(VOICE_KEY, voice);
  useReadAloud.setState({ voice, failed: null });
}

export function setCaptions(captions: boolean) {
  localStorage.setItem(CAPTIONS_KEY, String(captions));
  useReadAloud.setState({ captions });
}

/** Keeps a change to the speech of a clip until it is read again; the same as it says drops it. */
export function draft(clipId: string, speech: Speech, change: Partial<Draft>) {
  if (change.voice) stopSample();
  const { [clipId]: old, ...rest } = useReadAloud.getState().drafts;
  const next: Draft = { ...(old ?? { text: speech.text, voice: speech.voice }), ...change };
  const same = next.text.trim() === speech.text && next.voice === speech.voice;
  useReadAloud.setState({ failed: null, drafts: same && next.text === speech.text ? rest : { ...rest, [clipId]: next } });
}

/** Opens the panel at the text of a clip read aloud, ready to type. */
export async function editSpeech(clipId: string) {
  useEditor.getState().select([clipId]);
  await setVoiceoverMode("read");
  if (!useReadAloud.getState().voices) await loadVoices();
  requestAnimationFrame(() => document.querySelector<HTMLElement>("[data-speech-text]")?.focus());
}

const words = (text: string) => text.trim().length > 0;

/** Why the text cannot go on the timeline now, besides the AI lock. */
export function addBlocker(project: Project | undefined, timeUs: number, text: string, changes: boolean | null) {
  if (!words(text)) return "Write what the voice should say first";
  if (changes === false) return "Change the text or the voice first, or check Add captions";
  return changes === null ? videoEndReason(project, timeUs) : null;
}

/** Between a click and the job's id, when a second click would start another. */
let starting = false;

async function start(sent: Draft & { adds: boolean }, begin: () => Promise<string>) {
  if (starting || useReadAloud.getState().job) return;
  starting = true;
  stopPreview();
  useReadAloud.setState({ failed: null });
  const { selection } = useEditor.getState();
  try {
    const id = await begin();
    useReadAloud.setState({ job: { ...sent, id, selection } });
    ifEnded(id, onSpeechJob);
  } catch (e) {
    useReadAloud.setState({ failed: plainError(errorText(e)) });
  } finally {
    starting = false;
  }
}

/** What there is to read once every edit is in the project: the text of a clip, else the project's script. */
async function settled(clipText: string | null) {
  await whenIdle();
  return clipText ?? useEditor.getState().snap?.project.script ?? "";
}

/** Reads the text and plays it, without touching the project: that of a clip, else the project's script. */
export async function listen(clipText: string | null, voice: string) {
  const text = await settled(clipText);
  if (words(text)) void start({ text, voice, adds: false }, () => api.startSpeechPreview(text, voice));
}

/** Reads the project's script onto the timeline at the playhead, or a clip's changed text in its place, as one undo step. */
export async function addSpeech(clip: { id: string; text: string } | null, voice: string, captions: boolean) {
  if (aiLocked()) return;
  const text = await settled(clip?.text ?? null);
  const { snap, timeUs } = useEditor.getState();
  if (!snap || !words(text)) return;
  const at = Math.round(soundStart(snap.project, timeUs));
  void start({ text, voice, adds: true }, () => api.startSpeech(text, voice, at, clip?.id ?? null, captions, snap.sessionEpoch));
}

export function stopSpeech() {
  const { job } = useReadAloud.getState();
  if (job) void api.cancelJob(job.id);
}

const sampleOf = (voice: string) => `voice:${voice}`;

/** A sample never plays on beside the name of another voice. */
function stopSample() {
  if (useSounds.getState().preview?.id.startsWith(sampleOf(""))) stopPreview();
}

/** Has a voice say its sample, which comes with Nuzky or is made when a person's own voice is, or stops it. */
export function toggleSample(voice: VoiceInfo) {
  const plays = sampleOf(voice.id);
  if (useSounds.getState().preview?.id === plays) return stopPreview();
  void previewSound(plays, () => api.voiceSample(voice.id, plays));
}

/** Asks before a voice is downloaded; one stopped partway was agreed to already, so it goes on at once. */
export function askForVoice(voice: VoiceInfo) {
  const agreed = !voice.terms || voice.terms.agreed;
  // Whoever made a voice of their own knows it; only its model is gone.
  if (voice.own || (agreed && voice.started)) void downloadVoice(voice);
  else useReadAloud.setState({ asking: voice });
}

export function answerVoice(download: boolean) {
  const { asking } = useReadAloud.getState();
  stopSample();
  useReadAloud.setState({ asking: null });
  if (asking && download) void downloadVoice(asking);
}

async function downloadVoice(voice: VoiceInfo) {
  const { [voice.model]: _, ...notDownloaded } = useReadAloud.getState().notDownloaded;
  useReadAloud.setState({ notDownloaded });
  try {
    if (voice.terms) await api.agreeToVoiceTerms(voice.id);
    await api.startVoiceDownload(voice.id);
  } catch (e) {
    useReadAloud.setState((s) => ({ notDownloaded: { ...s.notDownloaded, [voice.model]: plainError(errorText(e)) } }));
  }
}

/** The job that downloads the voice, also when another one that shares its model was asked for. */
export const voiceDownload = (jobs: Record<string, JobEvent>, voices: VoiceInfo[] | null, voice: VoiceInfo | undefined) =>
  voices?.filter((v) => v.model === voice?.model).map((v) => jobs[voiceJob(v.id)]).find((j) => j?.status === "running");

/** Whether the voiceover panel shows how far the job that downloads a voice is: one the picked voice still waits for, while nothing is read. */
export function voiceShown(job: string) {
  const { phase, mode } = useVoiceover.getState();
  const { snap, selection, view } = useEditor.getState();
  const { voice, voices, drafts, job: reading } = useReadAloud.getState();
  const edited = selectedSpeech(snap?.project, selection);
  const id = edited ? (drafts[edited.clip.id]?.voice ?? edited.speech.voice) : voice;
  const picked = voices?.find((v) => v.id === id);
  const waits = !!picked?.optional && picked.downloadMb > 0 && !picked.notHere;
  return view === "editor" && phase !== "closed" && mode === "read" && !reading && waits && !!voices?.some((v) => job === voiceJob(v.id) && v.model === picked.model);
}

export async function onVoiceJob(job: JobEvent) {
  if (job.status === "running") return;
  const id = job.id.slice(voiceJob("").length);
  // Once it is downloaded, the panel no longer waits for it.
  const shown = voiceShown(job.id) || paneShown("models");
  await loadVoices();
  const { toast } = useEditor.getState();
  const voice = useReadAloud.getState().voices?.find((v) => v.id === id);
  const [subject, is, was] = voice?.natural ? ["The natural voices", "are", "were"] : [`The voice ${voice?.name ?? ""}`, "is", "was"];
  if (job.status === "failed") {
    const why = plainError(job.message ?? "");
    if (voice) useReadAloud.setState((s) => ({ notDownloaded: { ...s.notDownloaded, [voice.model]: why } }));
    if (!shown) toast({ kind: "error", text: `${subject} ${was} not downloaded: ${why}` });
  }
  if (job.status === "done" && !shown) toast({ kind: "success", text: `${subject} ${is} downloaded and can read aloud` });
}

export function onSpeechJob(job: JobEvent) {
  const mine = useReadAloud.getState().job;
  if (job.id !== mine?.id || job.status === "running") return;
  useReadAloud.setState({ job: null });
  // A voice may have been downloaded, also by a job stopped right after.
  void loadVoices();
  const { snap, toast } = useEditor.getState();
  const { phase, mode } = useVoiceover.getState();
  const shown = phase !== "closed" && mode === "read";
  if (job.status === "failed") {
    const why = plainError(job.message ?? "");
    if (shown) useReadAloud.setState({ failed: why });
    else toast({ kind: "error", text: `The text could not be read aloud: ${why}` });
  }
  if (job.status !== "done" || !job.output) return;
  if (!mine.adds) {
    const { sound } = JSON.parse(job.output) as { sound: string };
    if (shown) void previewSound("speech", () => api.speechPlay(sound, "speech"));
    return;
  }
  const out = JSON.parse(job.output) as { revision: number; sessionEpoch: string; clipId: string; startUs: number };
  if (!snap || currentEpoch() !== out.sessionEpoch) return;
  const { [out.clipId]: left, ...drafts } = useReadAloud.getState().drafts;
  const replaced = mine.selection.includes(out.clipId);
  // What was typed while the voice read stays, and so does what was selected or written since.
  if (left && left.text === mine.text && left.voice === mine.voice) useReadAloud.setState({ drafts });
  const same = useEditor.getState().selection.join() === mine.selection.join();
  if (shown && same && !snap.project.script) useEditor.getState().select([out.clipId]);
  // Its track may be new and drawn a moment later.
  requestAnimationFrame(() => showLane(out.clipId));
  const clip = findClip(snap.project, out.clipId)?.clip;
  // Its captions stop where the picture does, and neither counts as picture.
  const picture = pictureEndUs({ ...snap.project, tracks: snap.project.tracks.filter((track) => !isCaptionTrack(track)) });
  const past = clip && picture > 0 ? clip.startUs + clip.durationUs - picture : 0;
  const next = clip && snap.project.tracks.flatMap((tr) => tr.clips).find((c) => c.id !== clip.id && speechOf(snap.project, c) && c.startUs < clip.startUs + clip.durationUs && clip.startUs < c.startUs + c.durationUs);
  const action = snap.revision === out.revision ? undoAction(snap) : undefined;
  const at = formatTime(out.startUs);
  if (past > 50_000) toast({ kind: "warning", text: `Speech added at ${at}. It goes on ${formatDuration(past)} after the picture ends, and that part is not exported.`, action });
  else if (next) toast({ kind: "warning", text: `Speech at ${at} now sounds at the same time as the one at ${formatTime(next.startUs)}. Move one of them or shorten the text.`, action });
  else toast({ kind: "success", text: replaced ? `Speech at ${at} changed` : `Speech added at ${at}`, action });
}
