import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { loadVoices, pickVoice, toggleSample, voiceJob } from "./readAloud";
import { useSettings } from "./settings";
import { stopPreview } from "./sounds";
import { useEditor } from "./store";
import type { JobEvent, OwnVoiceSetup, OwnVoiceText, VoiceInfo } from "./types";
import { scrollReading, setVoiceoverMode, useVoiceover } from "./voiceover";

/** The job that downloads what making a voice needs. */
export const OWN_DOWNLOAD = voiceJob("own");
/** Making a voice of the creator's own at the microphone (`src-tauri/src/own_voice.rs`). */
export const useOwnVoice = create<{
  /** What to read; only a recording of it becomes a voice. */
  text: OwnVoiceText | null;
  setup: OwnVoiceSetup | null;
  recording: boolean;
  /** Between the end of the recording and the id of the job. */
  starting: boolean;
  /** The job that makes the voice. */
  job: string | null;
  /** Why the last recording did not become a voice, or the download did not end. */
  failed: string | null;
}>(() => ({
  text: null,
  setup: null,
  recording: false,
  starting: false,
  job: null,
  failed: null,
}));

/** When what the panel's buttons do last changed. Each takes the place of the one before, so the second click of a double one would do what nobody asked for. */
let changedAt = 0;
export const buttonsChanged = () => (changedAt = performance.now());
export const tooSoon = () => performance.now() - changedAt < 500;

const failed = (e: unknown) => useOwnVoice.setState({ failed: plainError(errorText(e)) });

/** The button pressed with the keyboard went away with what it showed; the focus goes on to `selector`. */
function focusOn(selector: string) {
  requestAnimationFrame(() => {
    if (document.activeElement === document.body) document.querySelector<HTMLElement>(selector)?.focus();
  });
}

/** Gets the text and what it all needs; false when the panel closed meanwhile. */
async function prepare() {
  const [text, setup] = await Promise.all([api.ownVoiceText(), api.ownVoiceSetup()]);
  if (useVoiceover.getState().phase === "closed") return false;
  useOwnVoice.setState({ text, setup });
  return true;
}

/** What a voice of one's own needs, for the list of voices and Settings. The microphone closes once something of it is gone. */
export async function loadOwnSetup() {
  useOwnVoice.setState({ setup: await api.ownVoiceSetup() });
  const { phase, mode } = useVoiceover.getState();
  if (phase !== "closed" && mode === "own") await listenOrDownload();
}

// Settings removes models under the open panel.
useSettings.subscribe((now, was) => {
  const { phase, mode } = useVoiceover.getState();
  if (was.open && !now.open && phase !== "closed" && mode === "own") void loadOwnSetup();
});

/** Opens it in the voiceover panel, with the microphone once what it needs is here. */
export async function openOwnVoice() {
  stopPreview();
  useOwnVoice.setState({ failed: null, recording: false });
  try {
    if (!(await prepare())) return;
    focusOn("[data-own-voice-back]");
    await listenOrDownload();
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: errorText(e) });
  }
}

/** The microphone opens only once everything the voice needs is here, and not while one is made. */
const listenOrDownload = () => {
  const { setup, starting, job } = useOwnVoice.getState();
  return setVoiceoverMode("own", !!setup && setup.downloadMb === 0 && !setup.notHere && !starting && !job);
};

export function leaveOwnVoice() {
  if (useOwnVoice.getState().recording) discardOwnVoice();
  void setVoiceoverMode("read");
  focusOn("[data-own-voice-open]");
}

export async function downloadOwnVoice() {
  useOwnVoice.setState({ failed: null });
  await api.startOwnVoiceDownload().catch(failed);
}

export async function recordOwnVoice() {
  const { recording, starting, job } = useOwnVoice.getState();
  const { phase, microphone } = useVoiceover.getState();
  if (recording || starting || job || phase !== "ready" || !microphone) return;
  stopPreview();
  // The microphone would hear the video from the speakers.
  if (useEditor.getState().playing) void api.pause();
  useOwnVoice.setState({ failed: null });
  try {
    await api.ownVoiceRecordStart();
    useOwnVoice.setState({ recording: true });
  } catch (e) {
    failed(e);
  }
}

export function discardOwnVoice() {
  useOwnVoice.setState({ recording: false });
  void api.ownVoiceRecordDiscard();
}

/** Ends the recording and has a voice made of it. */
export async function makeOwnVoice() {
  if (!useOwnVoice.getState().recording) return;
  useOwnVoice.setState({ recording: false, starting: true });
  try {
    const job = await api.startOwnVoice();
    useOwnVoice.setState({ starting: false, job });
    // Nothing more is to be heard.
    if (useVoiceover.getState().mode === "own") void listenOrDownload();
    // A job that ended at once may have done so before its id came back.
    const ended = useEditor.getState().jobs[job];
    if (ended && ended.status !== "running") void onOwnVoiceJob(ended);
  } catch (e) {
    useOwnVoice.setState({ starting: false });
    failed(e);
  }
}

export async function onOwnVoiceJob(job: JobEvent) {
  if (job.id !== useOwnVoice.getState().job || job.status === "running") return;
  useOwnVoice.setState({ job: null });
  const { toast } = useEditor.getState();
  const { phase, mode } = useVoiceover.getState();
  const shown = phase !== "closed" && mode === "own";
  if (job.status === "failed") {
    const why = plainError(job.message ?? "");
    if (shown) useOwnVoice.setState({ failed: why });
    else toast({ kind: "error", text: `Your voice was not made: ${why}` });
  }
  if (shown && job.status !== "done") void listenOrDownload();
  if (job.status !== "done" || !job.output) return;
  const voice = JSON.parse(job.output) as VoiceInfo;
  await loadVoices();
  pickVoice(voice.id);
  if (shown) {
    void setVoiceoverMode("read");
    focusOn("[data-voices-toggle]");
  }
  toast({ kind: "success", text: `${voice.name} is ready`, action: { label: "Hear it", run: () => toggleSample(voice) } });
}

export async function onOwnDownload(job: JobEvent) {
  if (job.status === "running") return;
  useOwnVoice.setState({ setup: await api.ownVoiceSetup() });
  void loadVoices();
  const { phase, mode } = useVoiceover.getState();
  const shown = phase !== "closed" && mode === "own";
  const { toast } = useEditor.getState();
  if (job.status === "done" && shown) void listenOrDownload();
  if (job.status === "failed") {
    const why = plainError(job.message ?? "");
    if (shown) useOwnVoice.setState({ failed: why });
    else toast({ kind: "error", text: `What your own voice needs was not downloaded: ${why}` });
  }
  if (job.status === "done" && !shown) toast({ kind: "success", text: "You can make your own voice now, in Voiceover › Read aloud" });
}

// The recording ends with the microphone, and with the panel.
useVoiceover.subscribe((now, was) => {
  const lost = now.phase === "closed" || now.mode !== "own" || (now.error && !was.error) || !now.microphone;
  if (lost && useOwnVoice.getState().recording) discardOwnVoice();
});

/** While recording, Space stops and Esc discards wherever the keyboard is; the editor's other keys wait. */
export function ownVoiceKeys(e: KeyboardEvent) {
  const onButton = e.target instanceof HTMLElement && e.target.tagName === "BUTTON";
  if (e.key === "Tab" || (e.key === "Enter" && onButton)) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.repeat || tooSoon()) return;
  if (e.key === " ") void makeOwnVoice();
  else if (e.key === "Escape") discardOwnVoice();
  else scrollReading(e.key);
}
