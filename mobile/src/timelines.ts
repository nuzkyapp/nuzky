import { FORMATS, canvasSize, formatLabel } from '../../src/lib/presets';
import type { TimelineInfo } from '../../src/lib/types';
import { promptText } from './ActionSheet';
import { openPanel, select, useEditor } from './editor/state';
import { VOICEOVER, closeVoiceover } from './editor/voiceover';
import { call, edit, fail, openTimeline, pauseToMove, seek, sessionEpoch, undo, useEngine } from './engine';
import { say, sayDone } from './Messages';

type Format = (typeof FORMATS)[number];

const openId = () => useEngine.getState().snapshot?.timelines.find((t) => t.open)?.id;

/** Keeps a voiceover being recorded, as it belongs to the open timeline, and closes its panel with the microphone. */
async function settleVoiceover() {
  const epoch = sessionEpoch();
  await closeVoiceover();
  if (useEditor.getState().panel === VOICEOVER) openPanel(null);
  if (epoch !== sessionEpoch()) throw new Error('EPOCH_CHANGED: another project is open now');
}

async function change(cmd: object) {
  await settleVoiceover();
  const before = openId();
  const after = await edit([cmd]);
  const now = after.timelines.find((t) => t.open);
  if (now && now.id !== before) {
    openPanel(null);
    pauseToMove();
    seek(0);
  }
  return { after, now };
}

/** Opens a timeline; says why when it could not. */
export async function goToTimeline(id: string) {
  try {
    await settleVoiceover();
    await openTimeline(id);
    openPanel(null);
  } catch (e) {
    fail(e);
  }
}

/** Adds an empty timeline after the others and opens it. */
export async function addTimeline() {
  try {
    const { after, now } = await change({ type: 'addTimeline' });
    sayDone(`Opened “${now?.name}”.`, after);
  } catch (e) {
    fail(e);
  }
}

/** Copies a timeline right after it and opens the copy, in `format` when given. */
export async function duplicateTimeline(timeline: TimelineInfo, format?: Format) {
  try {
    const size = format && canvasSize(format, Math.min(timeline.width, timeline.height));
    const { after, now } = await change({ type: 'duplicateTimeline', timelineId: timeline.id, ...size });
    if (!size) return sayDone(`Opened “${now?.name}”, a copy of “${timeline.name}”.`, after);
    const pictures = after.project.tracks.some((t) => t.kind === 'video' && t.clips.some((c) => c.content.type === 'media'));
    const openFormat = () => {
      select(null);
      openPanel('format');
    };
    const reframe = pictures ? { label: 'Reframe', run: openFormat } : null;
    sayDone(`Opened “${now?.name}”, a copy in ${formatLabel(size.width, size.height)}.`, after, reframe);
  } catch (e) {
    fail(e);
  }
}

export const renameTimeline = (timeline: TimelineInfo) =>
  promptText('Rename the timeline', undefined, timeline.name, 'Rename', async (typed) => {
    const name = typed.replace(/\s+/g, ' ');
    if (!name || name === timeline.name) return;
    await edit([{ type: 'renameTimeline', timelineId: timeline.id, name }]).catch(fail);
  });

export const moveTimeline = (timeline: TimelineInfo, index: number) =>
  edit([{ type: 'moveTimeline', timelineId: timeline.id, index }]).catch(fail);

/** Deletes a timeline at once; Undo in the message brings it back with everything on it. */
export async function deleteTimeline(timeline: TimelineInfo) {
  try {
    const { after } = await change({ type: 'deleteTimeline', timelineId: timeline.id });
    sayDone(`Deleted “${timeline.name}”. Its media stays in the project.`, after, { label: 'Undo', run: () => void undo().then((step) => step?.elsewhere && say(step.elsewhere), fail) });
  } catch (e) {
    fail(e);
  }
}
