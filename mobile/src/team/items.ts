import { Alert } from 'react-native';
import { create } from 'zustand';

import type { SoundKind, Team, TeamAdded, TeamEntry, TeamItemKind } from '../../../src/lib/types';
import { promptText } from '../ActionSheet';
import { fail, useEngine } from '../engine';
import { Import, Stopped, type Progress } from '../importMedia';
import { say } from '../Messages';
import { teamOf, teams, useTeams } from '../teams';
import { closed, counted } from './words';

/** Needs a word from the person that they may share it. */
const NEEDS_RIGHTS: TeamItemKind[] = ['sound', 'font', 'template'];

/** Asks whether the team may have what `what` names; resolves with the answer. */
export const askRights = (team: Pick<Team, 'name'>, what: string) =>
  new Promise<boolean>((resolve) =>
    Alert.alert(
      `Share ${what} with ${team.name}?`,
      'Everyone in the team can use it, and it stays there if you leave. Only share what you have the rights to.',
      [
        { text: 'Cancel', style: 'cancel', onPress: () => resolve(false) },
        { text: 'We have the rights', isPreferred: true, onPress: () => resolve(true) },
      ],
      { cancelable: true, onDismiss: () => resolve(false) },
    ),
  );

/** Whether the team has no room for `ids`, so they wait on this phone. */
async function noRoom(team: Team, ids: string[]) {
  const [entries, { usedBytes, limitBytes }] = await Promise.all([teams.items(team.id, null, false), teams.storage(team.id)]);
  const waiting = entries.filter((entry) => entry.waiting && entry.item.size);
  const size = waiting.reduce((sum, { item }) => sum + (item.size ?? 0), 0);
  return waiting.some(({ item }) => ids.includes(item.id)) && usedBytes + size > limitBytes;
}

/** Adds with `add`, and says what came of it: each thing that could not be added with its reason, what the team had
 * already, and Undo for the rest. */
async function bringTo(team: Team, name: string, add: () => Promise<TeamAdded>, replaces = false): Promise<TeamAdded> {
  const had = new Set((await teams.items(team.id, null, false)).map(({ item }) => item.id));
  const added = await add();
  const fresh = added.items.filter((id) => !had.has(id));
  if (fresh.length === 0 && added.items.length > 0) say(replaces ? `${team.name} has your version of ${name} now.` : `${team.name} already has ${added.items.length === 1 ? closed(name) : 'them.'}`);
  await told(team, { ...added, items: fresh }, name);
  return added;
}

async function told(team: Team, { items, failed }: TeamAdded, name?: string) {
  if (failed.length > 0) useEngine.setState({ error: failed.join(' ') });
  if (items.length === 0) return;
  const what = items.length === 1 ? (name ?? 'It') : counted(items.length, 'thing');
  const one = items.length === 1;
  const waits = await noRoom(team, items).catch(() => false);
  const undo = { label: 'Undo', run: () => void teams.trashItems(team.id, items, true).catch(fail) };
  const later = `${what} ${one ? 'waits' : 'wait'} on this phone.`;
  if (waits) return say(`${later} The team is out of space.`, undo);
  const text = `${what} ${one ? 'is' : 'are'} in ${closed(team.name)}`;
  say(text, undo);
  // The account may still refuse it, as when a colleague took the last of the room meanwhile.
  const stop = useTeams.subscribe((now) => {
    if (useEngine.getState().info !== text) return stop();
    if (!now.items[team.id]?.some(({ item, refused }) => refused && items.includes(item.id))) return;
    stop();
    say(teamOf(now.view, team.id)?.sync.state === 'storageFull' ? `${later} The team is out of space.` : later, undo);
  });
}

/** Files on their way into a team; `progress` is null while the picker is open or the team takes them. */
export const useBringing = create<{ kind: TeamItemKind | null; progress: Progress | null; running: Import | null }>(() => ({
  kind: null,
  progress: null,
  running: null,
}));

/** Lets the person pick files for a team in Photos or Files and adds them; resolves whether any got in. Videos are refused there with the reason. */
export async function addPicked(team: Team, kind: TeamItemKind, from: 'photos' | 'files', role: SoundKind | null = null): Promise<boolean> {
  if (useBringing.getState().running) return false;
  const running = new Import();
  useBringing.setState({ kind, running, progress: null });
  const onProgress = (progress: Progress) => useBringing.setState({ progress });
  try {
    const types = kind === 'image' ? ['image/*', 'video/*'] : kind === 'sound' ? ['audio/*', 'video/*'] : ['*/*'];
    const paths = await (from === 'photos' ? running.pickPhotos(onProgress) : running.pickFiles(onProgress, types));
    if (paths.length === 0) return false;
    const [first] = paths;
    const name = first.split('/').pop()?.replace(/\.[^.]+$/, '') ?? 'It';
    const needs = NEEDS_RIGHTS.includes(kind);
    if (needs && !(await askRights(team, paths.length === 1 ? name : `${paths.length} files`))) return false;
    useBringing.setState({ progress: null });
    const added = await bringTo(team, name, () => teams.addFiles(team.id, kind, paths, needs, role));
    return added.items.length > 0;
  } catch (e) {
    if (!(e instanceof Stopped)) fail(e);
    return false;
  } finally {
    // The team keeps copies of its own.
    running.discard();
    useBringing.setState({ kind: null, progress: null, running: null });
  }
}

/** Gives a team something the person has, by the id `teamSuggestions` would give it, asking for the rights when it needs them. */
export async function addOwnThing(team: Team, id: string, name: string, needsRights: boolean) {
  try {
    if (needsRights && !(await askRights(team, name))) return;
    const added = await bringTo(team, name, () => teams.addOwn(team.id, [id], needsRights));
    if (added.exists.length === 0) return;
    Alert.alert(`${team.name} already has ${name}`, 'Yours can take its place. The one there now stays in its earlier versions.', [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Replace', isPreferred: true, onPress: () => void bringTo(team, name, () => teams.addOwn(team.id, [id], needsRights, true), true).catch(fail) },
    ]);
  } catch (e) {
    fail(e);
  }
}

/** Shares a picture of the open project as a file, which needs no question about rights. */
export async function addPicture(team: Team, path: string, name: string) {
  try {
    await bringTo(team, name, () => teams.addFiles(team.id, 'image', [path], false));
  } catch (e) {
    fail(e);
  }
}

export const renameItem = (team: Team, { item }: TeamEntry) =>
  promptText('Rename for everyone', undefined, item.name, 'Rename', (typed) => {
    const name = typed.replace(/\s+/g, ' ');
    if (name && name !== item.name) teams.renameItem(team.id, item.id, name).catch(fail);
  });

/** Moves an item to the team's Trash, where it rests 30 days, with Undo. */
export async function trashItem(team: Team, { item }: TeamEntry) {
  try {
    await teams.trashItems(team.id, [item.id], true);
    say(`Moved ${item.name} to the Trash of ${closed(team.name)}`, {
      label: 'Undo',
      run: () => void teams.trashItems(team.id, [item.id], false).catch(fail),
    });
  } catch (e) {
    fail(e);
  }
}
