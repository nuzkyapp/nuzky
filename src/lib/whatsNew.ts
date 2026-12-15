import { create } from "zustand";
import { usedBefore } from "./launch";

/** What each released version brought, from its notes (`src/whats-new/<version>.md`); loaded only when What's new opens. */
const FILES = import.meta.glob<string>("../whats-new/*.md", { query: "?raw", import: "default" });
const LOADERS = new Map(Object.entries(FILES).map(([path, load]) => [path.slice(path.lastIndexOf("/") + 1, -".md".length), load]));

/** -1, 0 or 1 as `a` is older than, the same as or newer than `b`: 0.1.9-alpha before 0.1.18-alpha, 0.2.0-alpha before 0.2.0. */
function compareVersions(a: string, b: string): number {
  const [coreA, preA] = a.split("-", 2);
  const [coreB, preB] = b.split("-", 2);
  const x = coreA.split(".").map(Number);
  const y = coreB.split(".").map(Number);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] || 0) - (y[i] || 0);
    if (d) return Math.sign(d);
  }
  if (preA === preB) return 0;
  if (preA === undefined) return 1;
  if (preB === undefined) return -1;
  return preA < preB ? -1 : 1;
}

/** Every version with notes, newest first. */
const VERSIONS = [...LOADERS.keys()].sort((a, b) => compareVersions(b, a));

/** Whether this version has notes to show. */
export const hasNotes = (version: string) => LOADERS.has(version);

export type Notes = { version: string; date: string | null; added: string[]; fixes: string[] };

/** A notes file: a `date:` between `---` lines, then a list under `## What's new` and one under `## Fixes`. */
function parse(version: string, text: string): Notes {
  const notes: Notes = { version, date: null, added: [], fixes: [] };
  let list: string[] | null = null;
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    const date = /^date:\s*(\d{4}-\d{2}-\d{2})\s*$/.exec(line);
    if (date && !notes.date) notes.date = date[1];
    else if (line.startsWith("## ")) list = line === "## What's new" ? notes.added : line === "## Fixes" ? notes.fixes : null;
    else if (list && line.startsWith("- ")) list.push(line.slice(2).trim());
    else if (list && list.length && line.trim()) list[list.length - 1] += ` ${line.trim()}`;
  }
  return notes;
}

/** The notes of every version, newest first. */
export async function loadNotes(): Promise<Notes[]> {
  return Promise.all(VERSIONS.map(async (version) => parse(version, await LOADERS.get(version)!())));
}

type WhatsNew = {
  /** This Nuzky's version. */
  version: string;
  /** The version before the ones whose notes the user has not opened yet, or null when there is nothing new to read. */
  since: string | null;
  /** While the dialog is open: the versions that were new when it opened. */
  open: { fresh: string[] } | null;
};

/** What this profile ran last and what it has not read yet. */
type Saved = { ran: string; since: string | null };

const KEY = "nuzky.whatsNew";

export const useWhatsNew = create<WhatsNew>(() => ({ version: "", since: null, open: null }));

function load(): Partial<Saved> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

function versionThatLastChecked(): string | null {
  try {
    const by = JSON.parse(localStorage.getItem("nuzky.updates") ?? "null")?.by;
    return typeof by === "string" && by ? by : null;
  } catch {
    return null;
  }
}

const isVersion = (v: unknown): v is string => typeof v === "string" && /^\d+(\.\d+)*(-[\w.]+)?$/.test(v);

/** The versions with notes after `since`, up to this one, newest first; none while this version has no notes to open on. */
export function unread(since: string | null, version: string): string[] {
  if (!since || !hasNotes(version)) return [];
  return VERSIONS.filter((v) => compareVersions(v, since) > 0 && compareVersions(v, version) <= 0);
}

/** The version this profile ran before: the one it kept, else the one that last checked for updates, else, for a profile used before, the release before this one. */
function versionBefore(saved: Partial<Saved>, version: string): string | null {
  if (isVersion(saved.ran)) return saved.ran;
  return versionThatLastChecked() ?? (usedBefore ? (VERSIONS.find((v) => compareVersions(v, version) < 0) ?? null) : null);
}

/**
 * Once per launch, before the update check saves its own state. A profile that ran an older Nuzky has its notes to
 * read until What's new opens; a new profile has nothing to read, as everything in Nuzky is new to it.
 */
export function startWhatsNew(version: string) {
  const saved = load();
  const before = versionBefore(saved, version);
  let since = isVersion(saved.since) ? saved.since : null;
  if (!since && before && compareVersions(before, version) < 0) since = before;
  if (unread(since, version).length === 0) since = null;
  useWhatsNew.setState({ version, since });
  localStorage.setItem(KEY, JSON.stringify({ ran: version, since } satisfies Saved));
}

/** Opens What's new on this version; the versions that were new keep their mark while it is open, and are read from then on. */
export function openWhatsNew() {
  const { version, since } = useWhatsNew.getState();
  if (!hasNotes(version)) return;
  useWhatsNew.setState({ since: null, open: { fresh: unread(since, version) } });
  localStorage.setItem(KEY, JSON.stringify({ ran: version, since: null } satisfies Saved));
}

export const closeWhatsNew = () => useWhatsNew.setState({ open: null });
