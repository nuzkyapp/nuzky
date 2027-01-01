import { useEffect, useState } from "react";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { useElevenLabs } from "./elevenlabs";
import { isCharged } from "./onlineWords";
import { setSpeechModel, useSpeech } from "./speech";
import { currentEpoch, useEditor } from "./store";
import type { OnlineSpeech } from "./types";

const CLOSED_KEY = "nuzky.onlineSpeechClosed";
const CLOSED = (localStorage.getItem(CLOSED_KEY) ?? "").split(" ").filter(Boolean);

/** Recognising speech on the user's ElevenLabs account (`crates/core/src/online_speech.rs`). */
export const useOnlineSpeech = create<{
  /** Captions and transcripts are recognised there; null until read. */
  on: boolean | null;
  /** Counts changes of it, so what it costs is read again. */
  changes: number;
  /** What the user is asked to agree to; `again` transcribes anew what this computer got wrong, once they do, and `remakes` the captions. */
  asking: { look: OnlineSpeech; again: (() => void) | null; remakes: boolean; clipIds: string[] | null; epoch: string | undefined } | null;
  saving: boolean;
  error: string | null;
  /** The languages in which Not now was chosen. */
  closed: string[];
}>(() => ({ on: null, changes: 0, asking: null, saving: false, error: null, closed: CLOSED }));

const set = useOnlineSpeech.setState;

export function notNow(language: string) {
  const closed = [...useOnlineSpeech.getState().closed, language];
  localStorage.setItem(CLOSED_KEY, closed.join(" "));
  set({ closed });
}

/** Reads what ElevenLabs would get and charge now for the speech of `clipIds`, or of the whole video. */
export async function lookOnline(clipIds: string[] | null = null): Promise<OnlineSpeech | null> {
  const { model, language } = useSpeech.getState();
  const look = await api.onlineSpeech(model, language, clipIds).catch(() => null);
  if (look) set({ on: look.on });
  return look;
}

/** The same kept current while a panel shows; null until known. */
export function useOnlineLook(clipIds: string[] | null = null): OnlineSpeech | null {
  const model = useSpeech((s) => s.model);
  const language = useSpeech((s) => s.language);
  const stored = useSpeech((s) => s.stored);
  const changes = useOnlineSpeech((s) => s.changes);
  const account = useElevenLabs((s) => !!s.account);
  const ended = useEditor((s) => Object.values(s.jobs).filter((j) => (j.kind === "transcript" || j.kind === "captions") && (j.status !== "running" || isCharged(j.phase))).length);
  const revision = useEditor((s) => s.snap?.revision);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const ids = clipIds?.join(" ") ?? null;
  const [look, setLook] = useState<{ epoch?: string; look: OnlineSpeech } | null>(null);
  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => {
      void lookOnline(ids === null ? null : ids.split(" ")).then((look) => live && look && setLook({ epoch, look }));
    }, 60);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [model, language, stored, changes, account, ended, revision, epoch, ids]);
  return look?.epoch === epoch ? look!.look : null;
}

/** Goes on with a model of this computer. */
export async function pickModel(model: string) {
  if (useOnlineSpeech.getState().on && !(await keep(false))) return;
  await setSpeechModel(model);
}

/** Chooses ElevenLabs: at once when the user agreed to it before, else the dialog says what that means first. */
export async function chooseElevenLabs(again: (() => void) | null = null, remakes = false, clipIds: string[] | null = null) {
  const look = await lookOnline(clipIds);
  if (!look) return;
  if (!look.agreed) return set({ asking: { look, again, remakes, clipIds, epoch: currentEpoch() }, error: null });
  if (await keep(true)) again?.();
}

export const closeAsking = () => set({ asking: null, error: null });

/** The account was connected in the dialog. */
export async function askAnew() {
  const look = await lookOnline(useOnlineSpeech.getState().asking?.clipIds ?? null);
  const { asking } = useOnlineSpeech.getState();
  if (look && asking) set({ asking: { ...asking, look } });
}

/** The user agreed: speech is recognised there from now on. */
export async function agree() {
  const { asking, saving } = useOnlineSpeech.getState();
  if (!asking || saving || !(await keep(true))) return;
  closeAsking();
  if (asking.epoch === currentEpoch()) asking.again?.();
}

async function keep(on: boolean): Promise<boolean> {
  set({ saving: true, error: null });
  try {
    await api.setOnlineSpeech(on);
    set((s) => ({ on, changes: s.changes + 1 }));
    return true;
  } catch (e) {
    const error = plainError(errorText(e));
    if (useOnlineSpeech.getState().asking) set({ error });
    else useEditor.getState().toast({ kind: "error", text: error });
    return false;
  } finally {
    set({ saving: false });
  }
}
