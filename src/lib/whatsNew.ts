import { create } from "zustand";
import { usedBefore } from "./launch";
import { compareVersions, isVersion, newVersions, parseNotes, type Notes } from "./notes";

export type { Notes };

/** What each released version brought, from its notes (`src/whats-new/<version>.md`); loaded only when What's new opens. */
const FILES = import.meta.glob<string>("../whats-new/*.md", { query: "?raw", import: "default" });
const LOADERS = new Map(Object.entries(FILES).map(([path, load]) => [path.slice(path.lastIndexOf("/") + 1, -".md".length), load]));

/** Every version with notes, newest first. */
const VERSIONS = [...LOADERS.keys()].sort((a, b) => compareVersions(b, a));

/** Whether this version has notes to show. */
export const hasNotes = (version: string) => LOADERS.has(version);

/** The notes of every version, newest first. */
export async function loadNotes(): Promise<Notes[]> {
  return Promise.all(VERSIONS.map(async (version) => parseNotes(version, await LOADERS.get(version)!())));
}

/** The released versions before `version`, newest first. */
export const versionsBefore = (version: string) => VERSIONS.filter((v) => compareVersions(v, version) < 0);

/** The day `version` was released, as its notes say. */
export const releasedOn = async (version: string) => parseNotes(version, (await LOADERS.get(version)?.()) ?? "").date;

const localDay = (date: string) => {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(y, m - 1, d);
};
export const longDate = (date: string) => localDay(date).toLocaleDateString([], { day: "numeric", month: "long", year: "numeric" });
export const shortDate = (date: string) => {
  const day = localDay(date);
  return day.toLocaleDateString([], { day: "numeric", month: "short", year: day.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
};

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

/** The versions with notes after `since`, up to this one, newest first; none while this version has no notes to open on. */
export function unread(since: string | null, version: string): string[] {
  return newVersions(VERSIONS, since, version);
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
