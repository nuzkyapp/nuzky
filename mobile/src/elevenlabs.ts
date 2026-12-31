import { create } from 'zustand';

import { spoken } from '../../src/lib/languages';
import type { ElevenLabsAccount, VoiceInfo } from '../../src/lib/types';
import { call, message, result } from './engine';

/** The user's ElevenLabs account; `undefined` until it was looked for, null when none is connected. */
export const useElevenLabs = create<{ account: ElevenLabsAccount | null | undefined; voices: VoiceInfo[]; voice: string | null }>(() => ({
  account: undefined,
  voices: [],
  voice: null,
}));

const set = useElevenLabs.setState;
let looks = 0;

/** Looks up the account with its credits. One that cannot be read counts as not connected, and says why. */
export async function loadElevenLabs(): Promise<string | null> {
  const look = ++looks;
  try {
    const account = await result<ElevenLabsAccount | null>('elevenLabsAccount');
    if (look === looks) set({ account });
    return null;
  } catch (e) {
    if (look === looks) set({ account: null });
    return message(e);
  }
}

/** Keeps the key once ElevenLabs accepts it; answers why it did not. */
export async function connectElevenLabs(key: string): Promise<string | null> {
  try {
    const account = await result<ElevenLabsAccount>('connectElevenLabs', { key: key.trim() });
    looks++;
    set({ account });
    return null;
  } catch (e) {
    return message(e);
  }
}

export async function disconnectElevenLabs() {
  await call('disconnectElevenLabs');
  looks++;
  set({ account: null, voices: [], voice: null });
}

export async function loadVoices() {
  const voices = spoken(await result<VoiceInfo[]>('elevenLabsVoices'));
  set({ voices });
}

/** A price in US dollars as the app says it before something is made: "About 1¢", "About $3.10". */
export function about(dollars: number) {
  const cents = Math.max(1, Math.ceil(dollars * 100 - 1e-6));
  return cents < 100 ? `About ${cents}¢` : `About $${(cents / 100).toFixed(2)}`;
}
