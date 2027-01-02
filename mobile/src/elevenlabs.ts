import { create } from 'zustand';

import { spoken } from '../../src/lib/languages';
import type { ElevenLabsAccount, VoiceInfo } from '../../src/lib/types';
import { call, message, result } from './engine';
import { tellKey, type KeyCheck } from './keyCheck';

/** The user's ElevenLabs account; `undefined` until it was looked for, null when none is connected. */
export const useElevenLabs = create<{ account: ElevenLabsAccount | null | undefined; voices: VoiceInfo[] }>(() => ({
  account: undefined,
  voices: [],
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

/** Keeps the key unless ElevenLabs doesn't know it; answers why it was not kept. */
export async function connectElevenLabs(key: string): Promise<string | null> {
  try {
    const { account, check } = await result<{ account: ElevenLabsAccount; check: KeyCheck }>('connectElevenLabs', { key: key.trim() });
    looks++;
    tellKey('elevenlabs', check);
    set({ account });
    return null;
  } catch (e) {
    return message(e);
  }
}

export async function disconnectElevenLabs() {
  await call('disconnectElevenLabs');
  looks++;
  set({ account: null, voices: [] });
}

export async function loadVoices() {
  const voices = spoken(await result<VoiceInfo[]>('elevenLabsVoices'));
  set({ voices });
}

export { about } from '../../src/lib/onlineWords';
