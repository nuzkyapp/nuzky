import { useEffect, useRef } from 'react';
import { create } from 'zustand';

import type { ElevenLabsCredits } from '../../src/lib/types';
import { message, result } from './engine';
import type { AiProvider } from './settings';

/** Whose API key it is. */
export type KeyOf = Exclude<AiProvider, 'chatgpt'> | 'elevenlabs' | 'freesound';

/** What the company a key belongs to said about it; `unchecked`: it could not be asked. */
export type KeyCheck = {
  state: 'works' | 'rejected' | 'noCredit' | 'unchecked';
  detail: string | null;
  credits?: ElevenLabsCredits | null;
};

export const useKeyChecks = create<Partial<Record<KeyOf, KeyCheck | 'checking'>>>(() => ({}));

const asked: Partial<Record<KeyOf, number>> = {};

/** Shows `check` of a key that was just kept, or nothing; the answer to a check still on its way is dropped. */
export function tellKey(whose: KeyOf, check?: KeyCheck) {
  asked[whose] = (asked[whose] ?? 0) + 1;
  useKeyChecks.setState({ [whose]: check });
}

export async function checkKey(whose: KeyOf) {
  tellKey(whose);
  const ask = asked[whose];
  useKeyChecks.setState({ [whose]: 'checking' });
  const check = await result<KeyCheck>('checkKey', { whose }).catch((e): KeyCheck => ({ state: 'unchecked', detail: message(e) }));
  if (asked[whose] === ask) useKeyChecks.setState({ [whose]: check });
}

/** Checks the kept key as its sheet opens, and forgets what it said once the key or the sheet is gone. */
export function useKeyCheck(whose: KeyOf, kept: boolean) {
  const opening = useRef(true);
  useEffect(() => {
    if (!kept) tellKey(whose);
    else if (opening.current || !useKeyChecks.getState()[whose]) checkKey(whose);
    opening.current = false;
  }, [whose, kept]);
  useEffect(() => () => tellKey(whose), [whose]);
}
