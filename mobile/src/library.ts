import { router } from 'expo-router';
import { Alert } from 'react-native';
import { create } from 'zustand';

import { promptText, showActionSheet } from './ActionSheet';
import { AI_EDITING, chatsSaved, useAi } from './ai';
import { call, closeProject, edit, fail, loadProjects, message, openProject, result, sameProject, useEngine } from './engine';
import { say, sayWhy } from './Messages';
import { computerOf, isElsewhere, useNearby } from './nearby';
import { useReels } from './reels';
import type { Collection, DeletedCollection, HomeProject, Snapshot } from './types';
import { projectWork } from './work';

export { fold, matches, periodOf } from '../../src/lib/projectList';

type LibraryState = {
  /** The collection Home shows, or `null` for all projects. */
  collection: string | null;
  /** The projects being selected, or `null` while a tap opens one. */
  selection: string[] | null;
};

export const useLibrary = create<LibraryState>(() => ({ collection: null, selection: null }));

/** Lists the projects again; Home shows why when that fails. */
export const refresh = () => loadProjects().catch(() => {});

// A collection that is gone shows all projects, and a project that is gone is no longer selected.
useEngine.subscribe((s, before) => {
  if (s.projects === before.projects && s.collections === before.collections) return;
  const { collection, selection } = useLibrary.getState();
  if (collection && !s.collections.some((c) => c.id === collection)) useLibrary.setState({ collection: null });
  if (selection?.some((path) => !s.projects?.some((p) => p.path === path)))
    useLibrary.setState({ selection: selection.filter((path) => s.projects?.some((p) => p.path === path)) });
});

/** Whether the open project is as New project made it, with nothing picked: no step to undo, and no work or AI on it. */
export const nothingIn = ({ project, timelines, canUndo, canRedo, openRunLabel }: Snapshot) =>
  project.name === 'Untitled project' &&
  project.assets.length === 0 &&
  timelines.length === 1 &&
  project.tracks.every((t) => t.clips.length === 0) &&
  !canUndo &&
  !canRedo &&
  !openRunLabel &&
  !projectWork(useEngine.getState());

/** Why a project cannot be opened, or null: a damaged file, or one only a newer Nuzky reads. */
export const unreadable = (p: HomeProject) =>
  p.state === 'newer' ? message(p.error) : p.state === 'broken' ? "This file is damaged, so it can't be opened." : null;

/** What the card of a project that cannot be opened says. */
export const unreadableLabel = (p: HomeProject) => (p.state === 'newer' ? 'Needs a newer Nuzky' : 'Damaged file');

export const byName = (a: HomeProject, b: HomeProject) => a.name.localeCompare(b.name, 'en', { numeric: true, sensitivity: 'base' });

/** The one project in quotes, or how many. */
const named = (projects: HomeProject[]) => (projects.length === 1 ? `“${projects[0].name}”` : `${projects.length} projects`);

/** Asks for a name, on one line, and gives it to `take` unless it stays the same. */
function askName(title: string, name: string, label: string, take: (name: string) => Promise<unknown>) {
  promptText(title, undefined, name, label, (typed) => {
    const next = typed.replace(/\s+/g, ' ');
    if (next && next !== name) take(next).catch(fail);
  });
}

export const renameProject = (p: HomeProject) =>
  askName('Rename the project', p.name, 'Rename', (name) => result('renameProject', { path: p.path, name }).finally(refresh));

/** Renames the project in the editor, as an edit that Undo takes back. */
export const renameOpen = (name: string) =>
  askName('Rename the project', name, 'Rename', (next) => edit([{ type: 'renameProject', name: next }]));

export async function duplicateProject(p: HomeProject) {
  try {
    await result('duplicateProject', { path: p.path });
    say(`Made “${p.name} copy”.`);
  } catch (e) {
    fail(e);
  }
  refresh();
}

/** Deletes projects. Those the computer has too can go from the phone alone, which is asked first. */
export async function trashProjects(projects: HomeProject[]) {
  if (projects.length === 0) return;
  const paths = projects.map((p) => p.path);
  const computer = computerOf(useNearby.getState().status)?.name;
  const both = !!computer && (await Promise.all(paths.map(isElsewhere))).every(Boolean);
  if (!both) return moveToTrash(projects);
  showActionSheet(
    {
      title: `Delete ${named(projects)}?`,
      message: projects.length === 1
          ? `Remove it from this phone and it stays on ${computer}. Delete it everywhere and it goes to the Trash on both.`
          : `Remove them from this phone and they stay on ${computer}. Delete them everywhere and they go to the Trash on both.`,
      options: ['Remove from this phone', 'Delete everywhere', 'Cancel'],
      cancelButtonIndex: 2,
      destructiveButtonIndex: 1,
      userInterfaceStyle: 'dark',
    },
    (i) => {
      if (i === 0) removeFromPhone(projects);
      if (i === 1) moveToTrash(projects);
    },
  );
}

async function removeFromPhone(projects: HomeProject[]) {
  try {
    if (projects.some((p) => sameProject(p.path, useEngine.getState().snapshot?.path))) await closeProject(true);
    await result('removeFromPhone', { paths: projects.map((p) => p.path) });
    useLibrary.setState({ selection: null });
    say(`Removed ${named(projects)} from this phone.`);
  } catch (e) {
    fail(e);
  }
  refresh();
}

/** Moves projects to the Trash, where they rest 30 days, with Undo in the message. */
async function moveToTrash(projects: HomeProject[]) {
  const paths = projects.map((p) => p.path);
  // Talking the style through and Reels keep a project open without showing it.
  const open = useEngine.getState().snapshot;
  const behind = open && projects.some((p) => p.path.split('/').pop() === open.path.split('/').pop());
  if (behind && (open.openRunLabel || useAi.getState().turn)) return sayWhy(AI_EDITING);
  try {
    if (behind) await closeProject();
    await chatsSaved();
    const { ids, failed } = await result<{ ids: string[]; failed: string[] }>('trashProjects', { paths });
    if (failed.length > 0) useEngine.setState({ error: failed.join(' ') });
    if (useReels.getState().source && paths.includes(useReels.getState().source!.path)) useReels.setState({ source: null });
    useLibrary.setState({ selection: null });
    if (ids.length > 0) say(`Moved ${named(projects)} to the Trash.`, { label: 'Undo', run: () => restoreProjects(ids) });
  } catch (e) {
    fail(e);
  }
  refresh();
}

export async function restoreProjects(ids: string[]) {
  await result('restoreProjects', { ids }).catch(fail);
  await refresh();
}

async function setCollection(paths: string[], collection: string | null) {
  await call('setCollection', { paths, collection });
}

async function move(projects: HomeProject[], to: Collection | null) {
  const collections = useEngine.getState().collections;
  const from = collections.find((c) => c.id === projects[0].collection)?.name ?? 'its collection';
  const undo = async () => {
    try {
      for (const id of new Set(projects.map((p) => p.collection)))
        await setCollection(
          projects.filter((p) => p.collection === id).map((p) => p.path),
          id,
        );
    } catch (e) {
      fail(e);
    }
    refresh();
  };
  try {
    await setCollection(
      projects.map((p) => p.path),
      to?.id ?? null,
    );
    useLibrary.setState({ selection: null });
    say(to ? `Moved ${named(projects)} to ${to.name}.` : `Took ${named(projects)} out of ${from}.`, { label: 'Undo', run: undo });
  } catch (e) {
    fail(e);
  }
  refresh();
}

/** Asks which collection the projects go to, offering a new one. */
export function moveToCollection(projects: HomeProject[]) {
  const collections = useEngine.getState().collections;
  const inOne = projects.some((p) => p.collection !== null);
  const options = [...collections.map((c) => c.name), 'New collection…', ...(inOne ? ['No collection'] : []), 'Cancel'];
  showActionSheet({ title: 'Move to collection', options, cancelButtonIndex: options.length - 1, userInterfaceStyle: 'dark' }, (i) => {
    if (i < collections.length) move(projects, collections[i]);
    else if (options[i] === 'New collection…') newCollection(projects);
    else if (options[i] === 'No collection') move(projects, null);
  });
}

/** Asks for the name of a new collection and puts `projects` in it. */
export const newCollection = (projects: HomeProject[] = []) =>
  askName('New collection', '', 'Add', async (name) => {
    const collection = await call<Collection>('createCollection', { name });
    if (projects.length > 0) return move(projects, collection);
    await loadProjects();
    useLibrary.setState({ collection: collection.id });
  });

export function collectionMenu(collection: Collection) {
  const rename = (name: string) => call('renameCollection', { id: collection.id, name }).finally(refresh);
  const remove = async () => {
    try {
      const deleted = await call<DeletedCollection>('deleteCollection', { id: collection.id });
      const undo = () => call('restoreCollection', { deleted }).catch(fail).then(refresh);
      say(`Deleted the collection “${collection.name}”. Its projects stay.`, { label: 'Undo', run: undo });
    } catch (e) {
      fail(e);
    }
    refresh();
  };
  const options = ['Rename', 'Delete collection', 'Cancel'];
  showActionSheet({ title: collection.name, options, cancelButtonIndex: 2, destructiveButtonIndex: 1, userInterfaceStyle: 'dark' }, (i) => {
    if (i === 1) remove();
    if (i === 0) askName('Rename the collection', collection.name, 'Rename', rename);
  });
}

/** What can be done with one project, from its card. */
export function projectMenu(p: HomeProject) {
  const actions = unreadable(p) ? [] : (['Rename', 'Duplicate', 'Move to collection', 'Save as a template'] as const);
  const options = [...actions, 'Select', 'Move to Trash', 'Cancel'];
  showActionSheet(
    {
      title: p.name,
      options,
      cancelButtonIndex: options.length - 1,
      destructiveButtonIndex: options.length - 2,
      userInterfaceStyle: 'dark',
    },
    (i) => {
      if (options[i] === 'Rename') renameProject(p);
      else if (options[i] === 'Duplicate') duplicateProject(p);
      else if (options[i] === 'Move to collection') moveToCollection([p]);
      else if (options[i] === 'Save as a template') router.push({ pathname: '/save-template', params: { path: p.path, name: p.name, from: 'home' } });
      else if (options[i] === 'Select') useLibrary.setState({ selection: [p.path] });
      else if (options[i] === 'Move to Trash') trashProjects([p]);
    },
  );
}

let opening = false;

/** Opens a project, or says why it cannot be; resolves whether it is open. A second tap meanwhile does nothing. */
export async function open(p: HomeProject): Promise<boolean> {
  if (opening) return false;
  opening = true;
  try {
    return await tryOpen(p);
  } finally {
    opening = false;
  }
}

async function tryOpen(p: HomeProject): Promise<boolean> {
  const why = unreadable(p);
  if (why) {
    useEngine.setState({ error: why });
    return false;
  }
  try {
    await openProject(p.path);
    return true;
  } catch (e) {
    if (String(e).includes('NEWER_PROJECT:')) return openCopy(p, message(e));
    fail(e);
    return false;
  }
}

/** A project a newer Nuzky saved stays as it is; a copy of what this one understands can be edited. */
function openCopy(p: HomeProject, why: string): Promise<boolean> {
  return new Promise((resolve) => {
    const copy = async () => {
      try {
        await openProject(await result<string>('duplicateProject', { path: p.path }));
        resolve(true);
      } catch (e) {
        fail(e);
        resolve(false);
      }
    };
    Alert.alert('Saved by a newer Nuzky', why, [
      { text: 'Cancel', style: 'cancel', onPress: () => resolve(false) },
      { text: 'Edit a copy', isPreferred: true, onPress: copy },
    ]);
  });
}

/** Takes back a project that was made for a screen that was then closed: nobody saw it, so it does not go to the Trash. */
export async function discardProject(path: string) {
  if (sameProject(useEngine.getState().snapshot?.path, path)) await closeProject();
  const { ids } = await result<{ ids: string[] }>('trashProjects', { paths: [path] });
  await result('deleteTrashed', { ids });
}

/** A project just made while Home shows a collection belongs to it. */
export async function joinShownCollection(path: string) {
  const { collection } = useLibrary.getState();
  if (collection) await setCollection([path], collection);
}
