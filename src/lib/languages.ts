/** The languages voices speak, and which of them come first in a menu. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import type { VoiceInfo } from "./types";

/** Its code and its English name. */
export type Language = [code: string, name: string];

const byName = ([, a]: Language, [, b]: Language) => a.localeCompare(b);

/** How many of the languages somebody chose are remembered. */
const REMEMBERED = 5;

/** The id of the same ElevenLabs voice in another language. */
export const inLanguage = (voice: string, code: string) => voice.replace(/[^-]+$/, code);

/** The voices as they are picked: one of ElevenLabs, which the engine lists once, for every language it speaks. */
export const spoken = (voices: VoiceInfo[]): VoiceInfo[] =>
  voices.flatMap((voice) => (voice.elevenlabs ? voice.languages.map(([code, name]) => ({ ...voice, id: inLanguage(voice.id, code), language: code, speaks: name })) : [voice]));

/** Every language one of the voices speaks, by name. */
export function languagesOf(voices: VoiceInfo[]): Language[] {
  const known = new Map(voices.map((voice) => [voice.language, voice.speaks.split(" (")[0]]));
  return [...known].sort(byName);
}

/** The voices that speak a language, with those of ElevenLabs made from somebody who speaks it before its others; the user's own stay first. */
export function voicesIn(voices: VoiceInfo[], code: string) {
  const rank = (voice: VoiceInfo) => (voice.elevenlabs && !voice.mine && voice.native !== code ? 1 : 0);
  return voices.filter((voice) => voice.language === code).sort((a, b) => rank(a) - rank(b));
}

/** Those the user chose before, the last one first, and those of their device, apart from the rest by name. */
export function yoursFirst(languages: Language[], chosen: string[], device: readonly string[]) {
  const codes = new Set([...chosen, ...device.map((tag) => tag.split("-")[0].toLowerCase())]);
  const yours = [...codes].flatMap((code) => languages.filter(([known]) => known === code));
  return { yours, others: languages.filter(([code]) => !codes.has(code)).sort(byName) };
}

export const withChosen = (chosen: string[], code: string) => [code, ...chosen.filter((other) => other !== code)].slice(0, REMEMBERED);
