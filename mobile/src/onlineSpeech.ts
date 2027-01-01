import { router } from 'expo-router';
import { useEffect, useState } from 'react';
import { create } from 'zustand';

import { ELEVENLABS, about, isCharged } from '../../src/lib/onlineWords';
import type { OnlineSpeech } from '../../src/lib/types';
import { useElevenLabs } from './elevenlabs';
import { call, fail, result, useEngine } from './engine';
import { setSettings, useSettings } from './settings';

/** Recognising speech on the user's ElevenLabs account (`crates/core/src/online_speech.rs`). */
export const useOnlineSpeech = create<{
  /** Captions and transcripts are recognised there. */
  on: boolean;
  /** About what it charged or charges for what was last asked for, such as "about 1¢". */
  price: string;
  /** Counts changes of it, so what it costs is read again. */
  changes: number;
  /** What the sheet asks about; `again` recognises anew what this phone got wrong, once the user agreed, and `remakes` the captions. */
  asking: { look: OnlineSpeech; again: (() => void) | null; remakes: boolean } | null;
}>(() => ({ on: false, price: '', changes: 0, asking: null }));

const set = useOnlineSpeech.setState;

/** Reads what ElevenLabs would get and charge now for the speech of `clipIds`, or of the whole open video. */
export const lookOnline = (clipIds: string[] | null = null): Promise<OnlineSpeech | null> => read(clipIds).catch(() => null);

async function read(clipIds: string[] | null) {
  const { speechModel: model, speechLanguage: language } = useSettings.getState();
  const look = await result<OnlineSpeech>('onlineSpeech', { model, language, clipIds });
  set({ on: look.on });
  return look;
}

/** The same kept current while a screen shows; null until known. */
export function useOnlineLook(clipIds: string[] | null = null): OnlineSpeech | null {
  const { speechModel, speechLanguage } = useSettings();
  const changes = useOnlineSpeech((s) => s.changes);
  const account = useElevenLabs((s) => !!s.account);
  const ended = useEngine((s) => Object.values(s.jobs).filter((j) => (j.kind === 'transcribe' || j.kind === 'captions') && (j.done || isCharged(j.phase))).length);
  const heard = useEngine((s) => s.heard);
  const revision = useEngine((s) => s.snapshot?.revision);
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const ids = clipIds?.join(' ') ?? null;
  const [look, setLook] = useState<{ epoch?: string; look: OnlineSpeech } | null>(null);
  useEffect(() => {
    let live = true;
    lookOnline(ids === null ? null : ids.split(' ')).then((look) => live && look && setLook({ epoch, look }));
    return () => {
      live = false;
    };
  }, [speechModel, speechLanguage, changes, account, ended, heard, revision, epoch, ids]);
  return look && look.epoch === epoch ? look.look : null;
}

/** Who recognises speech the user asks for: ElevenLabs once they chose it, else the model on this phone. */
export async function recogniser(clipIds: string[] | null = null) {
  const look = await read(clipIds);
  if (!look.on) return useSettings.getState().speechModel;
  set({ price: about(look.missing.price || look.awaited.price || look.again.price).toLowerCase() });
  return ELEVENLABS;
}

async function keep(on: boolean) {
  await call('setOnlineSpeech', { on });
  set((s) => ({ on, changes: s.changes + 1 }));
}

/** Goes on with a model on this phone. */
export async function pickModel(speechModel: string) {
  if (useOnlineSpeech.getState().on) await keep(false);
  setSettings({ speechModel, speechModelChosen: true });
}

/** Chooses ElevenLabs: at once when the user agreed to it before, else a sheet says what that means first. */
export async function chooseElevenLabs(again: (() => void) | null = null, remakes = false, clipIds: string[] | null = null) {
  const look = await lookOnline(clipIds);
  if (!look) return;
  if (!look.agreed) {
    set({ asking: { look, again, remakes } });
    return router.push('/online-speech');
  }
  try {
    await keep(true);
  } catch (e) {
    return fail(e);
  }
  again?.();
}

/** The user agreed: speech is recognised there from now on. */
export async function agree() {
  const { asking } = useOnlineSpeech.getState();
  await keep(true);
  router.back();
  asking?.again?.();
}

export const notNow = (language: string) =>
  setSettings({ onlineOffersClosed: [...useSettings.getState().onlineOffersClosed, language] });
