import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { currentEpoch, useEditor } from "./store";
import { openTimeline } from "./timelines";
import { VOICE_REPLACED } from "./dubWords";
import type { DubPlan, JobEvent } from "./types";

const LANGUAGE_KEY = "nuzky.dubLanguage";

/** Dubbing the open timeline into another language (`src-tauri/src/dub.rs`). */
export const useDub = create<{
  open: boolean;
  /** What dubbing takes; null until known. */
  plan: DubPlan | null;
  to: string;
  sameVoice: boolean;
  /** The files of `plan.unknown` in which the user says that somebody speaks. */
  also: string[];
  /** Why it cannot be dubbed, or why the last dub failed. */
  error: string | null;
  starting: boolean;
}>(() => ({ open: false, plan: null, to: localStorage.getItem(LANGUAGE_KEY) ?? "en", sameVoice: true, also: [], error: null, starting: false }));

/** Asks what dubbing takes and shows it, before anything is sent. */
export async function openDub() {
  useDub.setState({ open: true, plan: null, error: null });
  const epoch = currentEpoch();
  try {
    const plan = await api.dubPlan(epoch);
    if (epoch !== currentEpoch()) return closeDub();
    const { to } = useDub.getState();
    const other = plan.languages.find(([code]) => code !== plan.from)?.[0] ?? to;
    useDub.setState({ plan, also: plan.speaks ? [] : plan.unknown.map(([id]) => id), to: to === plan.from || !plan.languages.some(([code]) => code === to) ? other : to });
  } catch (e) {
    useDub.setState({ error: plainError(errorText(e)) });
  }
}

export const closeDub = () => useDub.setState({ open: false });

export function dubInto(to: string) {
  localStorage.setItem(LANGUAGE_KEY, to);
  useDub.setState({ to, error: null });
}

export const speaksIn = (id: string, speaks: boolean) => useDub.setState((s) => ({ also: speaks ? [...s.also, id] : s.also.filter((other) => other !== id) }));

export async function startDub() {
  const { to, sameVoice, also, starting } = useDub.getState();
  if (starting) return;
  useDub.setState({ starting: true, error: null });
  try {
    await api.startDub({ to, sameVoice, also }, currentEpoch());
    closeDub();
  } catch (e) {
    useDub.setState({ error: plainError(errorText(e)) });
  } finally {
    useDub.setState({ starting: false });
  }
}

export function onDubJob(job: JobEvent) {
  if (job.status === "running") return;
  const { snap, toast } = useEditor.getState();
  if (job.status === "failed") return toast({ kind: "error", text: `The video was not dubbed: ${plainError(job.message ?? "")}`, action: { label: "Try again", run: () => void openDub() } });
  // What was sent is charged, so nobody should think that stopping took it back or that it has to be paid for again.
  if (job.status === "cancelled") return toast({ kind: "info", text: "Stopped. If the speech was already sent, ElevenLabs charges for it. Dub into the same language again to get that dub without paying twice." });
  if (!job.output) return;
  const out = JSON.parse(job.output) as { revision: number; sessionEpoch: string; timelineId: string; name: string; voiceReplaced: boolean };
  if (!snap || currentEpoch() !== out.sessionEpoch) return;
  toast({ kind: out.voiceReplaced ? "warning" : "success", text: `${out.name} version ready${out.voiceReplaced ? `. ${VOICE_REPLACED}` : ""}`, action: { label: "Open", run: () => void openTimeline(out.timelineId) } });
}
