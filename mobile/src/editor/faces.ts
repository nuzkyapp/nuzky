import { create } from 'zustand';

import { CHECK_STALE, NOTHING_COVERED, NO_FREE_PLACE, describes, moveOffFaces, type FaceCheck } from '../../../src/lib/covered';
import { findClip } from '../../../src/lib/project';
import { edit, message, runJob, seek, sessionEpoch, useEngine } from '../engine';
import { say } from '../Messages';
import { allowVision } from '../models';
import { onCellular } from '../settings';
import type { Project, Snapshot } from '../types';
import { MAIN_TRACK, select, useEditor } from './state';
import { sayWithUndo } from './styles';

/** What the last face check found in the open project, and the finding that shows. */
export const useFaces = create<{ found: (FaceCheck & { at: number }) | null }>(() => ({ found: null }));

const openTimeline = (snapshot: Snapshot | null) => snapshot?.timelines.find((t) => t.open)?.id;

useEngine.subscribe(({ snapshot: now }, { snapshot: before }) => {
  if (now?.sessionEpoch !== before?.sessionEpoch || openTimeline(now) !== openTimeline(before)) useFaces.setState({ found: null });
});

/** Why there is nothing to check, or null: only what is drawn over the video can cover a face. */
export const facesBlocker = (project: Project) =>
  project.tracks.some((t) => !t.hidden && t.clips.length > 0 && (t.kind === 'text' || (t.kind === 'video' && t.id !== MAIN_TRACK)))
    ? null
    : 'Add captions, a text, a sticker or an overlay first.';

let asking = false;

/** Looks for captions, texts, stickers and graphics over a face, getting the face model first; then shows the first one. */
export async function checkFaces() {
  if (asking) return;
  asking = true;
  const epoch = sessionEpoch();
  const on = openTimeline(useEngine.getState().snapshot);
  useFaces.setState({ found: null });
  try {
    if (!(await allowVision('reframe', await onCellular())) || epoch !== sessionEpoch()) return;
    const job = await runJob('faceCheck', { epoch });
    if (epoch !== sessionEpoch() || job.cancelled) return;
    if (job.error) throw new Error(job.error);
    const found: FaceCheck = job.result;
    if (found.covered.length === 0) return say(NOTHING_COVERED);
    const { snapshot } = useEngine.getState();
    if (openTimeline(snapshot) !== on) {
      const there = snapshot?.timelines.find((t) => t.id === on);
      if (there) say(`Something covers a face on “${there.name}”. Open it and check it again to see where.`);
      return;
    }
    useFaces.setState({ found: { ...found, at: 0 } });
    // Someone who went on to another panel meanwhile keeps it; the bar over it takes them there.
    const { panel } = useEditor.getState();
    if (panel === null || panel === 'captions') showFace(0);
  } catch (e) {
    if (epoch === sessionEpoch()) useEngine.setState({ error: message(e) });
  } finally {
    asking = false;
  }
}

/** Selects the finding `at` and puts the playhead where it was seen over the face. */
export function showFace(at: number) {
  const { found } = useFaces.getState();
  const item = found?.covered[at];
  if (!found || !item) return;
  useFaces.setState({ found: { ...found, at } });
  const project = useEngine.getState().snapshot?.project;
  const clip = project && findClip(project, item.clip_id);
  if (clip && !useEditor.getState().picked) select({ trackId: clip.track.id, clipId: clip.clip.id });
  seek(item.time_us);
}

export const closeFaces = () => useFaces.setState({ found: null });

/** Why the findings cannot be moved now, or null. */
export const moveWhy = (found: FaceCheck, now: { revision: number; sessionEpoch: string } | null) =>
  !describes(found, now) ? CHECK_STALE : found.covered.some((c) => c.suggestion) ? null : `${NO_FREE_PLACE}.`;

/** Moves every finding that has a free place there, as one undo step. */
export async function moveFaces() {
  const { found } = useFaces.getState();
  if (!found || moveWhy(found, useEngine.getState().snapshot)) return;
  const { cmds, text } = moveOffFaces(found.covered);
  closeFaces();
  try {
    sayWithUndo(`${text}.`, await edit(cmds));
  } catch (e) {
    useEngine.setState({ error: message(e) });
  }
}
