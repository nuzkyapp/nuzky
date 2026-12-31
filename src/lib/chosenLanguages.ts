import { withChosen } from "./languages";

const CHOSEN_KEY = "nuzky.languages";

/** The languages chosen for a voice or a dub on this computer, the last one first. */
export function chosenLanguages(): string[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(CHOSEN_KEY) ?? "[]");
    return Array.isArray(kept) ? kept.filter((code) => typeof code === "string") : [];
  } catch {
    return [];
  }
}

export const rememberLanguage = (code: string) => localStorage.setItem(CHOSEN_KEY, JSON.stringify(withChosen(chosenLanguages(), code)));
