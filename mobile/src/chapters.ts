import { create } from 'zustand';

import { FIND_CHAPTERS } from '../../src/lib/transcript';
import { followProject, loadModels, request } from './ai';
import { message, sessionEpoch, useEngine } from './engine';
import { useSettings } from './settings';

/** Whether the AI is finding chapters because Suggest chapters asked it. */
export const useChapters = create<{ finding: boolean }>(() => ({ finding: false }));

const chapters = () => JSON.stringify(useEngine.getState().snapshot?.project.chapters ?? []);

/** Asks the AI for chapters, which show as it proposes them; when none came, its answer says why. */
export async function suggestChapters() {
  if (useChapters.getState().finding) return;
  const [epoch, before] = [sessionEpoch(), chapters()];
  useChapters.setState({ finding: true });
  try {
    if (!useSettings.getState().aiModel) await loadModels();
    followProject(epoch ?? null);
    const said = await request(FIND_CHAPTERS, { task: { type: 'chapters' } });
    if (said !== null && epoch === sessionEpoch() && chapters() === before)
      useEngine.setState({ error: said || 'The AI found no chapters in this video.' });
  } catch (e) {
    if (epoch === sessionEpoch()) useEngine.setState({ error: message(e) });
  } finally {
    useChapters.setState({ finding: false });
  }
}
