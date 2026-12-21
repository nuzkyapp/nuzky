/** What a released version brought, from its notes (`src/whats-new/<version>.md`), as the computer and the phone read them. */
export type Notes = { version: string; date: string | null; added: string[]; fixes: string[] };

/** A notes file: a `date:` between `---` lines, then a list under `## What's new` and one under `## Fixes`. */
export function parseNotes(version: string, text: string): Notes {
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

/** -1, 0 or 1 as `a` is older than, the same as or newer than `b`: 0.1.9-alpha before 0.1.18-alpha, 0.2.0-alpha before 0.2.0. */
export function compareVersions(a: string, b: string): number {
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

/** What the phone shows of a version's notes, by how each entry starts: the entry as it is, none of it when it is only
 * about the computer, or the phone's own words where the computer's name its keys and places. */
export type PhoneNotes = Record<string, boolean | string>;

/** The notes the phone shows; an entry `choice` does not name stays out. */
export function notesOnPhone(notes: Notes, choice: PhoneNotes): Notes {
  const chosen = Object.entries(choice);
  const shown = (items: string[]) =>
    items.flatMap((item) => {
      const kept = chosen.find(([start]) => item.replace(/^\*\*/, "").startsWith(start))?.[1];
      return kept === true ? [item] : kept ? [kept] : [];
    });
  return { ...notes, added: shown(notes.added), fixes: shown(notes.fixes) };
}

export const isVersion = (v: unknown): v is string => typeof v === "string" && /^\d+(\.\d+)*(-[\w.]+)?$/.test(v);

/** Those of `versions` that came after `since`, up to `version`; none while `version` has no notes of its own to open on. */
export function newVersions(versions: string[], since: string | null, version: string): string[] {
  if (!since || !versions.includes(version)) return [];
  return versions.filter((v) => compareVersions(v, since) > 0 && compareVersions(v, version) <= 0);
}

/** A feature as its name and what it does, or, written as one sentence, only the sentence. */
export function titled(item: string): { title: string | null; text: string } {
  const [, title, text] = /^\*\*([^*]+)\.\*\*\s+(.+)$/.exec(item) ?? [];
  return title ? { title, text } : { title: null, text: item };
}
