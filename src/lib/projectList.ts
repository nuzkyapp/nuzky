import { daysAgo } from "./time";
import type { Collection } from "./types";

// Finding and grouping the projects of Home, for the desktop and the phone.

/** Lowercase without accents, so "zapad" finds "Západ". */
export const fold = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** Every word of the query appears in the name or the collection's name. */
export function matches(p: { name: string; collection?: string | null }, query: string, collections: Collection[]) {
  const words = fold(query).split(/\s+/).filter(Boolean);
  const name = fold(`${p.name} ${collections.find((c) => c.id === p.collection)?.name ?? ""}`);
  return words.every((w) => name.includes(w));
}

const MONTH = new Intl.DateTimeFormat("en", { month: "long" });
const MONTH_YEAR = new Intl.DateTimeFormat("en", { month: "long", year: "numeric" });

/** The group a project falls in when sorted by when it was last opened or changed, as Finder groups files. */
export function periodOf(ms: number, now = Date.now()): string {
  const days = daysAgo(ms, now);
  if (days <= 0) return "Today";
  if (days < 7) return "Previous 7 days";
  if (days < 30) return "Previous 30 days";
  return new Date(ms).getFullYear() === new Date(now).getFullYear() ? MONTH.format(ms) : MONTH_YEAR.format(ms);
}
