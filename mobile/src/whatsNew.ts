/// <reference types="expo/types" />
import { create } from 'zustand';

import { compareVersions, isVersion, newVersions, notesOnPhone, parseNotes, type Notes, type PhoneNotes } from '../../src/lib/notes';
import chosen from '../../src/whats-new/phone.json';
import { setSettings, useSettings } from './settings';

const FILES = require.context('../../src/whats-new', false, /\.md$/);

/** What each version brought to the phone, newest first; `src/whats-new/phone.json` says what of the notes that is. */
export const NOTES: Notes[] = Object.entries(chosen as Record<string, PhoneNotes>)
  .map(([version, choice]) => notesOnPhone(parseNotes(version, FILES<string>(`./${version}.md`)), choice))
  .filter((notes) => notes.added.length + notes.fixes.length > 0)
  .sort((a, b) => compareVersions(b.version, a.version));

const VERSIONS = NOTES.map((notes) => notes.version);

/** The versions that were new when What's new opened, which keep their mark until the next start. */
export const useFresh = create<{ version: string; fresh: string[] }>(() => ({ version: '', fresh: [] }));

/** Once per start: a phone that ran an older Nuzky has its notes to read until What's new opens. To someone new all of
 * Nuzky is new, so nothing says so. */
export function startWhatsNew(version: string) {
  const { ran, newSince } = useSettings.getState();
  let since = isVersion(newSince) ? newSince : null;
  if (!since && isVersion(ran) && compareVersions(ran, version) < 0) since = ran;
  const fresh = newVersions(VERSIONS, since, version);
  useFresh.setState({ version, fresh });
  const unread = fresh.length > 0 ? since : null;
  if (ran !== version || newSince !== unread) setSettings({ ran: version, newSince: unread });
}

/** Whether notes wait to be read. */
export const useUnread = () => useSettings((s) => s.newSince !== null);

export const read = () => setSettings({ newSince: null });
