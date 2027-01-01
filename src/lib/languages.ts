/** The languages voices speak, and which of them come first in a menu. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import { fold } from "./projectList";
import { SPOKEN_LANGUAGES, type SpokenLanguage } from "./transcript";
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

/** A part of the list of spoken languages; the experimental ones stand apart, so what they are is said once. */
export type LanguageGroup = { title: string; experimental: boolean; languages: SpokenLanguage[] };

/** The language of a device's locale, such as "no" for "nb-NO"; null for one Nuzky does not offer. */
export function ofLocale(tag: string): string | null {
  const code = tag.split(/[-_]/)[0].toLowerCase();
  return SPOKEN_LANGUAGES.find((l) => l.code === code || l.locales?.includes(code))?.code ?? null;
}

/** How well a language answers what was typed: 0 by the start of its name, 1 by the start of another word of it; null not at all. */
function found(language: SpokenLanguage, typed: string): number | null {
  const names = [language.name, language.native].map(fold);
  if (language.code === typed || names.some((name) => name.startsWith(typed))) return 0;
  const words = [...names, fold(language.words ?? "")].flatMap((name) => name.split(" "));
  return words.some((word) => word.startsWith(typed)) ? 1 : null;
}

/**
 * The spoken languages as a list shows them: those the user chose before and those of the device first, then those tried
 * properly, then the experimental ones. What was typed finds them by their English name, their own or their code, the
 * best match first, in one group of each kind.
 */
export function languageGroups(chosen: string[], device: readonly string[], query = "", without: readonly string[] = []): LanguageGroup[] {
  const offered = SPOKEN_LANGUAGES.filter((l) => !without.includes(l.code));
  const typed = fold(query).trim();
  const kinds = (languages: SpokenLanguage[]): LanguageGroup[] => [
    { title: "Languages", experimental: false, languages: languages.filter((l) => !l.experimental) },
    { title: "Experimental", experimental: true, languages: languages.filter((l) => l.experimental) },
  ];
  if (typed) {
    const hits = offered.flatMap((language) => {
      const rank = found(language, typed);
      return rank === null ? [] : [{ language, rank }];
    });
    hits.sort((a, b) => a.rank - b.rank || a.language.name.localeCompare(b.language.name));
    return kinds(hits.map((hit) => hit.language)).filter((g) => g.languages.length > 0);
  }
  const codes = [...new Set([...chosen, ...device.map(ofLocale)])];
  const yours = codes.flatMap((code) => offered.filter((l) => l.code === code));
  const others = offered.filter((l) => !yours.includes(l)).sort((a, b) => a.name.localeCompare(b.name));
  return [{ title: "Your languages", experimental: false, languages: yours }, ...kinds(others)].filter((g) => g.languages.length > 0);
}
