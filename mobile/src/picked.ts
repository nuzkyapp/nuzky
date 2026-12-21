import { create } from 'zustand';

import { message, result, useEngine } from './engine';
import { Import, Stopped, type Progress } from './importMedia';
import { confirmCellular, missingBytes, refreshModels, useModels } from './models';
import { onCellular, useSettings } from './settings';

/** A video copied into Nuzky's folder only to learn from it, by the import that holds it. */
export type Picked = { path: string; name: string; from: Import };

/** The copy on its way, if any; its progress once the system's picker closed. */
export const useCopying = create<{ running: Import | null; progress: Progress | null }>(() => ({ running: null, progress: null }));

const set = useCopying.setState;

export const stopCopying = () => useCopying.getState().running?.stop();

/** Copies one video the user picks; null when none was chosen, or the copy was stopped or failed, which is told. */
export async function pickVideo(from: 'photos' | 'files'): Promise<Picked | null> {
  if (useCopying.getState().running) return null;
  const running = new Import();
  set({ running, progress: null });
  const onProgress = (progress: Progress) => set({ progress });
  try {
    const [path] = await (from === 'photos' ? running.pickPhotos(onProgress, true) : running.pickFiles(onProgress, ['video/*'], false));
    return path ? { path, name: path.split('/').at(-1)!, from: running } : null;
  } catch (e) {
    running.discard();
    if (!(e instanceof Stopped)) useEngine.setState({ error: message(e) });
    return null;
  } finally {
    set({ running: null, progress: null });
  }
}

const gone = new WeakSet<Picked>();

/** Deletes copies nothing needs any more; one that a project uses meanwhile stays. What this leaves behind goes with the
 * unused videos the app looks for once a day. */
export function letGo(videos: (Picked | null)[]) {
  const picked = videos.filter((video) => video !== null && !gone.has(video)) as Picked[];
  if (picked.length === 0) return;
  for (const video of picked) {
    gone.add(video);
    video.from.done();
  }
  result('freeMedia', { folders: picked.map((video) => video.path.split('/').at(-2)) }).catch(() => {});
}

/** Learning first downloads the captions model it lacks, so over mobile data this asks once before; resolves whether it
 * may start. */
export async function allowModel(): Promise<boolean> {
  await refreshModels();
  const missing = missingBytes(useModels.getState().speech, useSettings.getState().speechModel, false);
  return missing === 0 || !(await onCellular()) || confirmCellular(missing);
}
