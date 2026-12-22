import { describePeek } from '../../../src/lib/peek';
import { allClips, clipEdges, edgeBeside, projectDuration } from '../../../src/lib/project';
import { lastFrame, stepFrame } from '../../../src/lib/time';
import { call, message, useEngine, type Step, seek } from '../engine';
import { say } from '../Messages';
import type { Clip, Project, Snapshot } from '../types';

const pauseFirst = () => {
  if (useEngine.getState().transport.playing) call('pause').catch(() => {});
};

/** Moves the playhead a frame on or back, never past the video's last frame. */
export function stepPlayhead(dir: 1 | -1) {
  const { snapshot, transport } = useEngine.getState();
  if (!snapshot) return;
  const { fps } = snapshot.project.canvas;
  pauseFirst();
  seek(Math.max(0, Math.min(stepFrame(transport.tUs, dir, fps), lastFrame(projectDuration(snapshot.project), fps))));
}

/** Moves the playhead to the start of the video, or to its last frame. */
export function goTo(end: 'start' | 'end') {
  const project = useEngine.getState().snapshot?.project;
  if (!project) return;
  pauseFirst();
  seek(end === 'start' ? 0 : Math.max(0, lastFrame(projectDuration(project), project.canvas.fps)));
}

/** Moves the playhead to the next or previous start or end of a clip. */
export function goToEdge(dir: 1 | -1) {
  const { snapshot, transport } = useEngine.getState();
  if (!snapshot) return;
  pauseFirst();
  const edge = edgeBeside(snapshot.project, transport.tUs, dir);
  seek(edge ?? (dir < 0 ? 0 : (clipEdges(snapshot.project).at(-1) ?? 0)));
}

/** Moves a playhead that rests in the entry animation of one of the clips `ids` past it, where the clip shows. */
export function passEntry({ project }: Snapshot, ids: string[]) {
  const { tUs, playing } = useEngine.getState().transport;
  const entering = ({ id, startUs, animIn }: Clip) => ids.includes(id) && animIn && tUs >= startUs && tUs < startUs + animIn.durationUs;
  const clip = playing ? undefined : allClips(project).find(entering);
  if (clip) seek(Math.min(clip.startUs + clip.animIn!.durationUs, lastFrame(clip.startUs + clip.durationUs - 1, project.canvas.fps)));
}

/** Moves a playhead that is on none of the clips to where the first of them shows, so a change of them shows too. */
export function showClips(clips: Clip[]) {
  const { snapshot, transport } = useEngine.getState();
  const under = (c: Clip) => c.startUs <= transport.tUs && transport.tUs < c.startUs + c.durationUs;
  if (!snapshot || clips.length === 0 || clips.some(under)) return;
  const first = clips.reduce((a, b) => (b.startUs < a.startUs ? b : a));
  seek(first.startUs);
  passEntry(snapshot, [first.id]);
}

/** Says what Undo, or Redo, would take back or make again and how that changes the video, without doing it. */
export async function tellStep(redo: boolean) {
  const { snapshot } = useEngine.getState();
  if (!snapshot || snapshot.openRunLabel) return;
  try {
    const step = await call<(Step & { revision: number; project: Project }) | null>('peekHistory', { redo, epoch: snapshot.sessionEpoch });
    const now = useEngine.getState().snapshot;
    if (!step || now?.sessionEpoch !== snapshot.sessionEpoch || now.revision !== step.revision) return;
    const name = `${redo ? 'Redo' : 'Undo'}${step.ai ? ' AI run' : ''} · ${step.label}`;
    say([name, ...describePeek(now.project, step.project).lines].join('\n'));
  } catch (e) {
    useEngine.setState({ error: message(e) });
  }
}
