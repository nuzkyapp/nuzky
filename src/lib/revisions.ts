import { daysAgo, whenLabel } from "./time";
import type { CaptionChange, StyleVersion, SyncRevision } from "./types";

/** What the Nuzky account keeps the versions of, and how the history of them reads, on the computer and the phone. */
export type SyncedKind = "style" | "caption-styles";

/** Which history shows: Your style, My caption styles, or both. */
export type HistoryKind = "all" | SyncedKind;

/** `version` is the number this device keeps the same style under among its own versions, if it does. */
export type HistoryEntry = { kind: SyncedKind; rev: SyncRevision; version?: number };

/** The revision of a version only this device keeps. */
const NOT_SYNCED = 0;

export const SYNCED_KINDS: SyncedKind[] = ["style", "caption-styles"];
export const SYNCED_NAME: Record<SyncedKind, string> = { style: "Your style", "caption-styles": "Caption styles" };
export const HISTORY_TABS: { id: HistoryKind; label: string }[] = [
  { id: "all", label: "All" },
  { id: "style", label: "Your style" },
  { id: "caption-styles", label: "Caption styles" },
];
export const HISTORY_EMPTY: Record<HistoryKind, string> = {
  all: "Nothing has synced yet. Changes show here once they sync.",
  style: "Your style has not synced yet.",
  "caption-styles": "No caption styles have synced yet.",
};
/** What Restore does to a caption style. */
export const CAPTION_CHANGE: Record<CaptionChange, string> = { back: "Comes back", goes: "Goes away", changes: "Changes", same: "No change" };

export const entryKey = (e: HistoryEntry) => `${e.kind}:${e.rev.revision === NOT_SYNCED ? `here:${e.version}` : e.rev.revision}`;

/** The versions of both kinds in one list, the newest first. */
export const newestFirst = (lists: HistoryEntry[][]) => lists.flat().sort((a, b) => b.rev.atMs - a.rev.atMs || b.rev.revision - a.rev.revision);

/** The versions that are how it is now: the last one of each kind. */
export function currentOnes(entries: HistoryEntry[]): Set<string> {
  const newest = SYNCED_KINDS.map((kind) => entries.filter((e) => e.kind === kind).reduce<HistoryEntry | null>((a, b) => (a && a.rev.revision > b.rev.revision ? a : b), null));
  return new Set(newest.flatMap((e) => (e ? [entryKey(e)] : [])));
}

/** How far apart this device's clock and the server's may be. */
const SKEW_MS = 5 * 60_000;

/**
 * The account's versions of Your style (`synced`) and those this device keeps in one list, each change once. A change made
 * here reaches the account under its own name some time later, or never when another one followed before it synced; a
 * change from another device arrives here later, as "From another device". What only this device has is called `here`.
 */
export function withKept(synced: HistoryEntry[], kept: StyleVersion[], here: string): HistoryEntry[] {
  const left = new Set(kept);
  const same = new Map<HistoryEntry, number>();
  const newest = [...synced].sort((a, b) => b.rev.revision - a.rev.revision);
  for (const entry of newest) {
    if (!entry.rev.mine) continue;
    const apart = (v: StyleVersion) => Math.abs(entry.rev.atMs - v.atMs);
    const made = [...left].filter((v) => v.label === entry.rev.label && v.atMs <= entry.rev.atMs + SKEW_MS);
    if (made.length === 0) continue;
    const version = made.reduce((a, b) => (apart(b) < apart(a) ? b : a));
    left.delete(version);
    same.set(entry, version.index);
  }
  for (const version of kept) {
    if (version.label !== "From another device") continue;
    const from = newest.find((entry) => !entry.rev.mine && entry.rev.atMs <= version.atMs + SKEW_MS);
    if (!from) continue;
    left.delete(version);
    if (!same.has(from)) same.set(from, version.index);
  }
  const only = [...left].map(({ index, label, atMs }) => ({
    kind: "style" as const,
    rev: { revision: NOT_SYNCED, computer: here, mine: false, label, atMs },
    version: index,
  }));
  return newestFirst([synced.map((entry) => ({ ...entry, version: same.get(entry) })), only]);
}

export const changeLabel = (e: HistoryEntry) => e.rev.label || `Changed ${e.kind === "style" ? "your style" : "caption styles"}`;

/** The clock the phone's settings choose; the computer's is the system's own. */
type HourCycle = "h12" | "h23";

/** "today 14:02", "Nov 12 09:30". */
export function whenChanged(ms: number, hourCycle?: HourCycle) {
  const day = dayLabel(ms);
  return `${day === "Today" || day === "Yesterday" ? day.toLowerCase() : day} ${clockLabel(ms, hourCycle)}`;
}

export const backAgain = (kind: SyncedKind, ms: number, hourCycle?: HourCycle) =>
  kind === "style" ? `Your style is back as it was ${whenChanged(ms, hourCycle)}.` : `Your caption styles are back as they were ${whenChanged(ms, hourCycle)}.`;

/** "Synced 12 min ago". */
export function syncedLabel(ms: number, now: number) {
  const when = whenLabel(ms, Math.max(now, ms));
  return `Synced ${when === "Just now" || when === "Yesterday" ? when.toLowerCase() : when}`;
}

export type DiffLine = { kind: "same" | "back" | "goes"; text: string };

/** Longer texts are shown whole: comparing them line by line would take too long. */
const MAX_CELLS = 4_000_000;

/**
 * EDIT.md as restoring `then` over `now` changes it, line by line: `back` lines are only in `then` and come back, `goes`
 * lines are only in `now` and go away. Null when the texts are too long to compare.
 */
export function lineDiff(then: string, now: string): DiffLine[] | null {
  const a = then.split("\n");
  const b = now.split("\n");
  if (a.length * b.length > MAX_CELLS) return null;
  // The longest common lines from each pair of positions to the end.
  const width = b.length + 1;
  const common = new Uint32Array((a.length + 1) * width);
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      common[i * width + j] = a[i] === b[j] ? common[(i + 1) * width + j + 1] + 1 : Math.max(common[(i + 1) * width + j], common[i * width + j + 1]);
  const lines: DiffLine[] = [];
  let [i, j] = [0, 0];
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      lines.push({ kind: "same", text: a[i] });
      i++;
      j++;
    } else if (j < b.length && (i === a.length || common[i * width + j + 1] >= common[(i + 1) * width + j])) {
      lines.push({ kind: "goes", text: b[j++] });
    } else {
      lines.push({ kind: "back", text: a[i++] });
    }
  }
  return lines;
}

/** The day a revision is listed under: Today, Yesterday, Nov 12. */
export function dayLabel(ms: number, now = Date.now()): string {
  const days = daysAgo(ms, now);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  const year = new Date(ms).getFullYear() === new Date(now).getFullYear() ? undefined : "numeric";
  return new Date(ms).toLocaleDateString([], { day: "numeric", month: "short", year });
}

/** The time of day as the system writes it, as Versions shows it. */
export const clockLabel = (ms: number, hourCycle?: HourCycle) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle });
