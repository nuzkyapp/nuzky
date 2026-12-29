/// <reference types="expo/types" />
import { create } from 'zustand';

import { compareVersions, isVersion, newVersions, parseNotes, type Notes } from '../../src/lib/notes';
import { setSettings, useSettings } from './settings';

const FILES = require.context('../whats-new', false, /\.md$/);

/** What each version of the phone app brought, newest first, from `mobile/whats-new/<version>.md`. */
export const NOTES: Notes[] = FILES.keys()
  .map((file) => parseNotes(file.slice('./'.length, -'.md'.length), FILES<string>(file)))
  .sort((a, b) => compareVersions(b.version, a.version));

const VERSIONS = NOTES.map((notes) => notes.version);

/** The versions that were new when What's new opened, which keep their mark until the next start. */
export const useFresh = create<{ version: string; fresh: string[] }>(() => ({ version: '', fresh: [] }));

/** The phone app's number in a version kept while it still had the computer's, such as "0.1.22-alpha". */
const phoneVersion = (kept: string | null) => kept?.split('-')[0] ?? null;

/** Once per start: a phone that ran an older Nuzky has its notes to read until What's new opens. To someone new all of
 * Nuzky is new, so nothing says so. */
export function startWhatsNew(version: string) {
  const kept = useSettings.getState();
  const [ran, newSince] = [phoneVersion(kept.ran), phoneVersion(kept.newSince)];
  let since = isVersion(newSince) ? newSince : null;
  if (!since && isVersion(ran) && compareVersions(ran, version) < 0) since = ran;
  const fresh = newVersions(VERSIONS, since, version);
  useFresh.setState({ version, fresh });
  const unread = fresh.length > 0 ? since : null;
  if (kept.ran !== version || kept.newSince !== unread) setSettings({ ran: version, newSince: unread });
}

/** Whether notes wait to be read. */
export const useUnread = () => useSettings((s) => s.newSince !== null);

export const read = () => setSettings({ newSince: null });
