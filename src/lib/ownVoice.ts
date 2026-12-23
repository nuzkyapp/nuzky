import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { loadVoices, pickVoice, toggleSample, voiceJob } from "./readAloud";
import { stopPreview } from "./sounds";
import { useEditor } from "./store";
import type { JobEvent, OwnVoiceSetup, OwnVoiceText, VoiceInfo } from "./types";
import { scrollReading, setVoiceoverMode, useVoiceover } from "./voiceover";

/** The job that downloads what making a voice needs. */
export const OWN_DOWNLOAD = voiceJob("own");
export const OWN_LANGUAGES = [
  { id: "en", label: "English", reads: "Reads English only. A voice recorded in Czech reads Czech and English." },
  { id: "cs", label: "Czech", reads: "Reads Czech and English. In English it sounds a little less like you." },
];
const LANGUAGE_KEY = "nuzky.ownVoiceLanguage";

/** Making a voice of the creator's own at the microphone (`src-tauri/src/own_voice.rs`). */
export const useOwnVoice = create<{
  /** The language of the text to read. */
  language: string;
  /** What to read; only a recording of it becomes a voice. */
  text: OwnVoiceText | null;
  setup: OwnVoiceSetup | null;
  recording: boolean;
  /** The job that makes the voice. */
  job: string | null;
  /** Why the last recording did not become a voice, or the download did not end. */
  failed: string | null;
}>(() => ({
  language: localStorage.getItem(LANGUAGE_KEY) ?? (navigator.language.startsWith("cs") ? "cs" : "en"),
  text: null,
  setup: null,
  recording: false,
  job: null,
  failed: null,
}));

const failed = (e: unknown) => useOwnVoice.setState({ failed: plainError(errorText(e)) });

/** The button pressed with the keyboard went away with what it showed; the focus goes on to `selector`. */
function focusOn(selector: string) {
  requestAnimationFrame(() => {
    if (document.activeElement === document.body) document.querySelector<HTMLElement>(selector)?.focus();
  });
}

/** Gets the text in `language` and what recognising it still downloads; false when another was picked or the panel closed meanwhile. */
async function prepare(language: string) {
  const [text, setup] = await Promise.all([api.ownVoiceText(language), api.ownVoiceSetup(language)]);
  if (useOwnVoice.getState().language !== language || useVoiceover.getState().phase === "closed") return false;
  useOwnVoice.setState({ text, setup });
  return true;
}

/** Opens it in the voiceover panel, with the microphone once what it needs is here. */
export async function openOwnVoice() {
  stopPreview();
  useOwnVoice.setState({ failed: null, recording: false });
  try {
    if (!(await prepare(useOwnVoice.getState().language))) return;
    focusOn("[data-own-voice-back]");
    await listenOrDownload();
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: errorText(e) });
  }
}

/** The microphone opens only once everything the voice needs is here. */
const listenOrDownload = () => setVoiceoverMode("own", useOwnVoice.getState().setup?.downloadMb === 0);

export function leaveOwnVoice() {
  if (useOwnVoice.getState().recording) discardOwnVoice();
  void setVoiceoverMode("read");
  focusOn("[data-own-voice-open]");
}

export async function setOwnLanguage(language: string) {
  localStorage.setItem(LANGUAGE_KEY, language);
  useOwnVoice.setState({ language, failed: null });
  try {
    if (await prepare(language)) await listenOrDownload();
  } catch (e) {
    failed(e);
  }
}

export async function downloadOwnVoice() {
  useOwnVoice.setState({ failed: null });
  await api.startOwnVoiceDownload(useOwnVoice.getState().language).catch(failed);
}

export async function recordOwnVoice() {
  const { recording, job } = useOwnVoice.getState();
  const { phase, microphone } = useVoiceover.getState();
  if (recording || job || phase !== "ready" || !microphone) return;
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
  useOwnVoice.setState({ recording: false });
  try {
    const job = await api.startOwnVoice();
    useOwnVoice.setState({ job });
    // A job that ended at once may have done so before its id came back.
    const ended = useEditor.getState().jobs[job];
    if (ended && ended.status !== "running") void onOwnVoiceJob(ended);
  } catch (e) {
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
  if (job.status !== "done" || !job.output) return;
  const voice = JSON.parse(job.output) as VoiceInfo;
  await loadVoices();
  pickVoice(voice.id);
  if (shown) {
    void setVoiceoverMode("read");
    focusOn("[data-read-aloud-voice]");
  }
  toast({ kind: "success", text: `${voice.name} is ready`, action: { label: "Hear it", run: () => toggleSample(voice) } });
}

export async function onOwnDownload(job: JobEvent) {
  if (job.status === "running") return;
  useOwnVoice.setState({ setup: await api.ownVoiceSetup(useOwnVoice.getState().language) });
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
  const lost = now.phase === "closed" || now.mode !== "own" || (now.error && !was.error);
  if (lost && useOwnVoice.getState().recording) discardOwnVoice();
});

/** While recording, Space stops and Esc discards wherever the keyboard is; the editor's other keys wait. */
export function ownVoiceKeys(e: KeyboardEvent) {
  const onButton = e.target instanceof HTMLElement && e.target.tagName === "BUTTON";
  if (e.key === "Tab" || (e.key === "Enter" && onButton)) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.repeat) return;
  if (e.key === " ") void makeOwnVoice();
  else if (e.key === "Escape") discardOwnVoice();
  else scrollReading(e.key);
}
