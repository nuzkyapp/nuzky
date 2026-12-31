import { AccessibilityInfo } from 'react-native';
import { create } from 'zustand';

import type { Sound, SoundKind } from '../../src/lib/types';
import { call, fail, message, startJob, waitJob } from './engine';
import { say } from './Messages';

/** Who makes a kind of sound for OpenRouter and about what each length costs, in seconds and dollars. */
export type Prices = Record<SoundKind, { company: string; lengths: { seconds: number; dollars: number }[] }>;

type State = {
  /** The one sound being made. */
  making: { kind: SoundKind; description: string; startedAt: number; job: string | null } | null;
  /** Why the last one was not made, until the next try, and whether it takes another API key. */
  failed: { kind: SoundKind; why: string; badKey: boolean } | null;
  made: Sound | null;
  /** What is described for each kind, kept until it is made. */
  drafts: Record<SoundKind, string>;
  /** The kind whose list the user looks at, which says itself how its sound ended. */
  shown: SoundKind | null;
};

export const useMaking = create<State>(() => ({ making: null, failed: null, made: null, drafts: { music: '', effect: '' }, shown: null }));

const set = useMaking.setState;

export const describe = (kind: SoundKind, text: string) => set((s) => ({ drafts: { ...s.drafts, [kind]: text } }));

/** A price as the user reads it, in whole cents and never less than it is. */
export const price = (dollars: number) => `$${(Math.ceil(dollars * 100 - 1e-6) / 100).toFixed(2)}`;

/** Has AI make the sound into the library; it goes on when the sheet, the project or the app's screen closes. */
export async function makeSound(kind: SoundKind, seconds: number) {
  const description = useMaking.getState().drafts[kind].trim();
  if (!description || useMaking.getState().making) return;
  set({ making: { kind, description, startedAt: Date.now(), job: null }, failed: null });
  try {
    const job = await startJob('makeSound', { kind, description, seconds });
    set((s) => ({ making: s.making && { ...s.making, job } }));
    const { cancelled, error, result } = await waitJob(job);
    if (cancelled) return;
    if (error) throw new Error(error);
    const sound: Sound = result;
    set((s) => ({ made: sound, drafts: { ...s.drafts, [kind]: s.drafts[kind].trim() === description ? '' : s.drafts[kind] } }));
    if (useMaking.getState().shown === kind) AccessibilityInfo.announceForAccessibility(`${sound.title} is made`);
    else say(`“${sound.title}” is made. Find it in Audio, ${kind === 'music' ? 'Music' : 'Sound effects'}.`);
  } catch (e) {
    const why = message(e);
    set({ failed: { kind, why, badKey: /KEY_(REJECTED|MISSING)/.test(String(e)) } });
    if (useMaking.getState().shown === kind) AccessibilityInfo.announceForAccessibility(why);
    else fail(e);
  } finally {
    set({ making: null });
  }
}

export function stopMaking() {
  const id = useMaking.getState().making?.job;
  if (id) call('cancel', { id }).catch(fail);
}
