import type { TeamEntry, TeamItemKind, TeamSync } from '../../../src/lib/types';

const MIB = 2 ** 20;
const GIB = 2 ** 30;

/** Bytes of a team's storage, whose 1 GB is 1024 MB. */
export function stored(bytes: number) {
  if (bytes >= GIB) return `${(bytes / GIB).toFixed(1).replace(/\.0$/, '')}\u00a0GB`;
  return bytes > 0 && bytes < MIB ? `${Math.max(1, Math.round(bytes / 1024))}\u00a0KB` : `${Math.round(bytes / MIB)}\u00a0MB`;
}

export const counted = (n: number, one: string, more = `${one}s`) => `${n} ${n === 1 ? one : more}`;

const DATE = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short' });
/** "3 Jan", from the server's time. */
export const dayOf = (iso: string) => DATE.format(new Date(iso));

const DAY_MS = 86_400_000;
export const daysUntil = (iso: string) => Math.max(0, Math.ceil((new Date(iso).getTime() - Date.now()) / DAY_MS));
/** How long the trash still keeps what went into it. */
export const daysInTrash = (deletedAt: string) => daysUntil(new Date(new Date(deletedAt).getTime() + 30 * DAY_MS).toISOString());

export const KIND_NAMES: Record<TeamItemKind, string> = {
  rule: 'Rule',
  setting: 'Setting',
  'caption-style': 'Caption style',
  image: 'Image',
  sound: 'Sound',
  'youtube-song': 'Song from YouTube',
  template: 'Template',
  font: 'Font',
  lut: 'Filter',
};

export const ON_COMPUTER = 'From YouTube. Add it on your computer.';

/** Who added it, or what keeps it from being used by now. */
export function standing({ item, file, waiting, refused }: TeamEntry): string {
  if (refused) return refused;
  if (file === 'coming') return 'Not downloaded yet';
  if (file === 'unusable') return "Nuzky can't use this file";
  if (waiting) return 'Only on this phone until it is sent';
  return item.author ? `Added by ${item.author}` : '';
}

/** Why an item cannot be used now, or null. */
export const unusable = ({ item, file }: TeamEntry): string | null =>
  file === 'coming'
    ? `${item.name} is not downloaded yet. It comes once Nuzky is online.`
    : file === 'unusable'
      ? `${item.name} is not what it says it is, so Nuzky doesn't use it. Ask who added it to add it again.`
      : null;

export type Standing = { tone: 'quiet' | 'warn'; title: string; text?: string; progress?: number; action?: 'retry' | 'space' };

/** What a person should know about how a team syncs, or null while all is well. */
export function syncStanding(name: string, sync: TeamSync): Standing | null {
  const { state, done, total, waiting, refused, error } = sync;
  const later = waiting > 0 ? `${counted(waiting, 'change')} of yours ${waiting === 1 ? 'goes' : 'go'} to the others later.` : undefined;
  if (state === 'blocked') return { tone: 'warn', title: `${name} can't be used now`, text: 'What is on this phone still works. Write to support to find out why.' };
  if (state === 'storageFull')
    return {
      tone: 'warn',
      title: 'The team is out of space',
      text: `Everything in it still works. ${counted(refused.length, 'thing')} you added ${refused.length === 1 ? 'waits' : 'wait'} on this phone until there is room.`,
      action: 'space',
    };
  if (state === 'refused') return { tone: 'warn', title: "Some of your changes didn't go through", text: refused.map((r) => `${r.name}: ${r.reason}`).join(' '), action: 'retry' };
  if (state === 'offline') return { tone: 'quiet', title: "You're offline", text: later ?? "The team's things work here, and what you add goes to the others later." };
  if (state === 'downloading') return { tone: 'quiet', title: `Downloading ${done} of ${total}`, progress: total ? done / total : 0 };
  if (state === 'failed') return { tone: 'warn', title: "The team couldn't be updated", text: error ?? later, action: 'retry' };
  return null;
}


/** A sentence that ends with a name, also one that has a full stop itself. */
export const closed = (text: string) => (text.endsWith('.') ? text : `${text}.`);
