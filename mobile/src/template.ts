import { router } from 'expo-router';
import { create } from 'zustand';

import { leftOut, type TemplateMode } from '../../src/lib/styleText';
import type { ProjectTemplate, StyleView, TemplatePreview, TemplateView } from '../../src/lib/types';
import { useAi } from './ai';
import { undoOffer } from './editor/clipActions';
import { openPanel } from './editor/state';
import { call, edit, isOpen, message, result, sessionEpoch, startJob, useEngine, waitJob } from './engine';
import { say, sayDone } from './Messages';
import { allowModel, letGo, pickVideo } from './picked';
import { speechArgs } from './speech';
import { loadStyle, openLearning, showChanged } from './style';

/** The style as adding the rules left on would make it, with what it was made from. */
export type Preview = TemplatePreview & { jobId: string; mode: TemplateMode; leaveOut: string[] };

type TemplateState = {
  /** What the video being measured is called; null while none is. */
  measuring: string | null;
  /** The job that measures, or that measured `view`. */
  jobId: string | null;
  /** What the last measured video teaches. */
  view: TemplateView | null;
  /** Titles of the rules turned off for the project and for the style; null until the user turns one on or off there. */
  leaveOut: Record<TemplateMode, string[] | null>;
  preview: Preview | null;
  /** Why measuring failed. */
  error: string | null;
  /** A project or the style takes the template now. */
  busy: boolean;
  /** The version of the style adding made, and the screen whose rules it added. */
  added: { version: number; mode: TemplateMode } | null;
};

const NOTHING = { jobId: null, view: null, leaveOut: { project: null, style: null }, preview: null, error: null, added: null };

/** A finished video the user likes, measured on the phone: what it teaches, for the open project or the style. */
export const useTemplate = create<TemplateState>(() => ({ measuring: null, busy: false, ...NOTHING }));

const set = useTemplate.setState;
const get = useTemplate.getState;
const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/** The screen that shows the template now, if any. */
let shown: TemplateMode | null = null;

/** Told by the screen of `mode` as it opens, and with null as it closes; measuring goes on without it. */
export function showTemplate(mode: TemplateMode | null) {
  shown = mode;
  if (!mode) set({ preview: null, error: null });
}

/** Copies a video the user picks, measures it and deletes the copy: only what it teaches is kept, until the next one. */
export async function measure(from: 'photos' | 'files', mode: TemplateMode) {
  if (get().measuring !== null) return;
  const video = await pickVideo(from);
  if (!video) return;
  if (get().measuring !== null) return letGo([video]);
  set({ ...NOTHING, measuring: video.name });
  try {
    if (!(await allowModel())) return;
    const jobId = await startJob('measureTemplate', { path: video.path, ...(await speechArgs()) });
    set({ jobId });
    const job = await waitJob(jobId);
    if (job.cancelled) return set({ jobId: null });
    if (job.error) throw new Error(job.error);
    const view: TemplateView = job.result;
    set({ view });
    if (!shown) say(`Measured ${view.name}`, { label: 'Review', run: () => review(mode) });
  } catch (e) {
    set({ jobId: null, error: message(e) });
    if (!shown) fail(e);
  } finally {
    letGo([video]);
    set({ measuring: null });
  }
}

/** Shows what was measured where it was asked for; with no project open, for the style. */
function review(mode: TemplateMode) {
  if (mode === 'project' && useEngine.getState().snapshot) router.push('/cut-like');
  else openLearning('liked');
}

export function stopMeasuring() {
  const { jobId } = get();
  if (jobId) call('cancel', { id: jobId }).catch(fail);
}

export const chooseAnother = () => set(NOTHING);

export function toggleRule(title: string, on: boolean, mode: TemplateMode) {
  const off = leftOut(get(), mode);
  set((s) => ({
    leaveOut: { ...s.leaveOut, [mode]: on ? off.filter((t) => t !== title) : [...off, title] },
    added: s.added?.mode === mode ? null : s.added,
  }));
}

/** Makes the rules left on the open project's template, as one undo step, and opens the AI sheet with the request in its
 * field, not sent. A project opened meanwhile gets nothing. */
export async function cutProjectLikeIt() {
  const { jobId, view, busy } = get();
  const epoch = sessionEpoch();
  if (!jobId || !view || !epoch || busy) return;
  set({ busy: true });
  try {
    const template = await call<ProjectTemplate>('templateForProject', { jobId, leaveOut: leftOut(get(), 'project') });
    const before = useEngine.getState().snapshot;
    if (before?.sessionEpoch !== epoch) return;
    const done = await edit([{ type: 'setTemplate', template }]);
    if (!isOpen(done)) return;
    // The same template set again is no step to undo.
    sayDone(`The AI will cut this project like ${view.name}`, done, done.revision === before.revision ? null : undoOffer(done));
    useAi.setState((s) => ({ draft: s.draft.trim() ? s.draft : `Cut this video like ${view.name}`, focus: s.focus + 1 }));
    openPanel('ai');
    router.dismissTo('/editor');
  } catch (e) {
    fail(e);
  } finally {
    set({ busy: false });
  }
}

/** The AI cuts the open project by the style again. */
export async function stopUsing() {
  const name = useEngine.getState().snapshot?.project.template?.name;
  if (!name) return;
  try {
    const done = await edit([{ type: 'setTemplate', template: null }]);
    if (isOpen(done)) sayDone(`The AI no longer cuts this project like ${name}`, done, undoOffer(done));
  } catch (e) {
    fail(e);
  }
}

/** Shows the style as adding the rules left on would make it. */
export async function previewStyle(mode: TemplateMode) {
  const { jobId } = get();
  const leaveOut = leftOut(get(), mode);
  if (!jobId) return;
  try {
    const preview = await result<TemplatePreview>('templatePreview', { jobId, leaveOut });
    if (get().jobId === jobId) set({ preview: { ...preview, jobId, mode, leaveOut } });
  } catch (e) {
    fail(e);
  }
}

export const closePreview = () => set({ preview: null });

/** Adds the rules the preview shows to the style, only over the version it shows: when the style changed meanwhile the
 * preview is made again. Resolves whether it did. */
export async function addToStyle(): Promise<boolean> {
  const { preview, view, busy } = get();
  if (!preview || !view || busy) return false;
  const { jobId, mode, leaveOut, version } = preview;
  set({ busy: true });
  try {
    const style = await result<StyleView>('templateAddToStyle', { jobId, leaveOut, seen: version });
    set({ preview: null, added: { version: style.version, mode } });
    showChanged(style, `Added what ${view.name} teaches to your style`, version);
    return true;
  } catch (e) {
    if (!String(e).includes('STYLE_CHANGED')) fail(e);
    else {
      await Promise.all([loadStyle(), previewStyle(mode)]);
      say('Your style changed meanwhile, so nothing was added. The preview shows it as it is now.');
    }
    return false;
  } finally {
    set({ busy: false });
  }
}
