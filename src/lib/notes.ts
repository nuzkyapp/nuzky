/** What a released version brought, from its notes: `src/whats-new/<version>.md` on the computer, `mobile/whats-new/<version>.md` on the phone. */
export type Notes = { version: string; date: string | null; added: Feature[]; fixes: string[] };

/** A feature: its name and, in short points, what it does. */
export type Feature = { title: string; points: string[] };

/** A notes file: a `date:` between `---` lines, then `- **Name.**` features with their points indented under `## What's new`, and a list under `## Fixes`. */
export function parseNotes(version: string, text: string): Notes {
  const notes: Notes = { version, date: null, added: [], fixes: [] };
  let section = "";
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    const date = /^date:\s*(\d{4}-\d{2}-\d{2})\s*$/.exec(line);
    const feature = /^- \*\*(.+)\.\*\*$/.exec(line);
    if (date && !notes.date) notes.date = date[1];
    else if (line.startsWith("## ")) section = line.slice(3);
    else if (section === "What's new" && feature) notes.added.push({ title: feature[1], points: [] });
    else if (section === "What's new" && line.startsWith("  - ")) notes.added.at(-1)?.points.push(line.slice(4));
    else if (section === "Fixes" && line.startsWith("- ")) notes.fixes.push(line.slice(2));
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

export const isVersion = (v: unknown): v is string => typeof v === "string" && /^\d+(\.\d+)*(-[\w.]+)?$/.test(v);

/** Those of `versions` that came after `since`, up to `version`; none while `version` has no notes of its own to open on. */
export function newVersions(versions: string[], since: string | null, version: string): string[] {
  if (!since || !versions.includes(version)) return [];
  return versions.filter((v) => compareVersions(v, since) > 0 && compareVersions(v, version) <= 0);
}
