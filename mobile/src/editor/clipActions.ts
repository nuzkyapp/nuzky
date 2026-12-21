import {
  attributeTargets,
  copiesOf,
  detachBlocker,
  duplicateEdits,
  findClip,
  lookNames,
  onVideoTrack,
  rotateEdits,
  sideEdits,
  splitEdits,
} from '../../../src/lib/project';
import { edit, isOpen, message, undo, useEngine, seek, type Offer } from '../engine';
import { say } from '../Messages';
import type { EditCmd, Project, Snapshot } from '../types';
import { showEdits } from './previewEdits';
import { itemsOf, select, useEditor, type Item } from './state';

const playhead = () => Math.round(useEngine.getState().transport.tUs);

const latest = () => {
  const project = useEngine.getState().snapshot?.project;
  if (!project) throw new Error('No project is open');
  return project;
};

const clips = (n: number) => (n === 1 ? '1 clip' : `${n} clips`);

/** Selects the clips an edit made: the one alone, or all of them picked. */
export function selectMade(done: Snapshot) {
  if (!isOpen(done)) return;
  const { project, select: ids } = done;
  const made = ids.filter((id) => findClip(project, id));
  if (made.length > 1) return useEditor.setState({ picked: made, selection: null, panel: null, cut: null });
  const found = made[0] && findClip(project, made[0]);
  if (found) select({ trackId: found.track.id, clipId: found.clip.id });
}

/** Copies the clips for Paste and Paste look; it changes nothing, so it works while the AI edits. */
export function copyClips(ids: string[]) {
  const copied = copiesOf(latest(), ids);
  if (copied.length === 0) return;
  useEditor.setState({ clipboard: copied });
  say(copied.length === 1 ? 'Clip copied' : `${copied.length} clips copied`);
}

export async function cutClips(ids: string[]) {
  const copied = copiesOf(latest(), ids);
  if (copied.length === 0) return;
  const done = await edit([{ type: 'deleteClips', clipIds: copied.map((c) => c.clip.id) }]);
  if (!isOpen(done)) return;
  useEditor.setState({ clipboard: copied });
  select(null);
  say(copied.length === 1 ? 'Clip cut' : `${copied.length} clips cut`);
}

export const NOTHING_COPIED = 'Nothing to paste. Select a clip and copy it first.';

/** Pastes the copied clips at the playhead, each on its own track or a new one, and selects them. */
export async function pasteClips() {
  const { clipboard } = useEditor.getState();
  if (!clipboard) throw new Error(NOTHING_COPIED);
  const done = await edit([{ type: 'pasteClips', clips: clipboard, atUs: playhead() }]);
  selectMade(done);
}

/** Why the copied look cannot go on the clips, or null when it can. */
export function lookBlocker(project: Project, ids: string[]): string | null {
  const { clipboard } = useEditor.getState();
  if (!clipboard) return NOTHING_COPIED;
  const targets = attributeTargets(project, ids, clipboard);
  if (targets.length > 0 && targets.every(({ source, clipIds }) => clipIds.every((id) => id === source.clip.id)))
    return 'The look was copied from here. Select another clip.';
  return targets.length > 0 ? null : `Select ${lookNames(clipboard)} to paste the copied look onto.`;
}

/** Gives the clips the look of the copied clip of their kind: what that one lacks, they lose. */
export async function pasteLook(ids: string[]) {
  const project = latest();
  const why = lookBlocker(project, ids);
  if (why) throw new Error(why);
  const groups = attributeTargets(project, ids, useEditor.getState().clipboard);
  await edit(groups.map(({ source, clipIds }) => ({ type: 'pasteAttributes', source, clipIds })));
  const pasted = groups.reduce((n, g) => n + g.clipIds.length, 0);
  const left = ids.length - pasted;
  say(
    `Look pasted to ${clips(pasted)}${left > 0 ? `; ${clips(left)} of another kind left as ${left === 1 ? 'it was' : 'they were'}` : ''}`,
  );
}

export async function duplicateClips(ids: string[]) {
  const done = await edit(duplicateEdits(latest(), ids));
  selectMade(done);
}

/** Copies the pictures among the clips onto a new track right above their own, at the same time. */
export async function duplicateAsLayer(ids: string[]) {
  const project = latest();
  const done = await edit([{ type: 'duplicateAsLayer', clipIds: ids.filter((id) => onVideoTrack(project, id)) }]);
  selectMade(done);
}

export const splitClips = (ids: string[]) => edit(splitEdits(latest(), ids, playhead()));

/** Deletes the part of the clips left or right of the playhead, as the desktop's Q and W. */
export async function deleteSides(ids: string[], side: 'left' | 'right') {
  const { cmds, cutAtUs } = sideEdits(latest(), ids, side, playhead());
  await edit(cmds);
  if (cutAtUs !== null) seek(cutAtUs);
}

export const canRotate = (project: Project, id: string) => {
  const found = findClip(project, id);
  return !!found && rotateEdits(found.clip, found.track) !== null;
};

export function rotateClips(ids: string[]) {
  const project = latest();
  return edit(
    ids.flatMap((id) => {
      const found = findClip(project, id);
      return (found && rotateEdits(found.clip, found.track)) ?? [];
    }),
  );
}

/** Those of the clips whose sound can move to a sound track. */
export const detachable = (project: Project, ids: string[]) =>
  ids.filter((id) => {
    const found = findClip(project, id);
    return !!found && !detachBlocker(project, found.clip);
  });

export const detachSounds = (ids: string[]) => edit(detachable(latest(), ids).map((clipId) => ({ type: 'detachAudio', clipId })));

/** Picks every clip on the tracks of the clips `ids`. */
export function pickTracks(project: Project, ids: string[]) {
  const picked = project.tracks.filter((t) => t.clips.some((c) => ids.includes(c.id))).flatMap((t) => t.clips.map((c) => c.id));
  useEditor.setState({ picked, selection: null, panel: null, cut: null });
}

/** Undo for a message about the step that made `done`; once something else changed the project it says so instead. */
export const undoOffer = (done: Pick<Snapshot, 'revision' | 'sessionEpoch'>): Offer => ({
  label: 'Undo',
  run: () => {
    const now = useEngine.getState().snapshot;
    const newest = now?.sessionEpoch === done.sessionEpoch && now.revision === done.revision;
    if (!newest || now.openRunLabel) return useEngine.setState({ error: 'The project changed since. Undo goes back step by step.' });
    undo().catch((e) => useEngine.setState({ error: message(e) }));
  },
});

/** The edits a setting makes to one clip of several, or null when it leaves the clip as it is. */
export type Change = (item: Item, project: Project) => EditCmd | EditCmd[] | null;

function editsOf(ids: string[], change: Change): EditCmd[] {
  const project = latest();
  return itemsOf(project, ids).flatMap((item) => change(item, project) ?? []);
}

let turn: Promise<void> = Promise.resolve();

/** Changes the clips `ids` as one undo step, each from what the project has for it now. Changes wait for one another, so
 * a quick second one starts from what the first left. */
export function changeClips(ids: string[], change: Change, key?: string): Promise<void> {
  const run = async () => {
    const cmds = editsOf(ids, change);
    if (cmds.length > 0) await edit(cmds, key);
  };
  turn = turn.then(run, run);
  return turn;
}

/** Shows the change in the preview while a control still moves. */
export const showChange = (ids: string[], change: Change) => showEdits(editsOf(ids, change));
