import { create } from 'zustand';

import { US } from '../../../../src/lib/time';
import { exportedPath, type AiFile } from '../../ai';
import { useEngine } from '../../engine';
import { time } from '../../theme';
import { exportFacts, type Exported } from '../ExportDone';
import { fileSize } from '../export/size';
import { projectDuration } from '../state';

/** The file the AI made that is open over the editor, as a finished export is. */
export const useMade = create<{ open: Exported | null }>(() => ({ open: null }));

/** A file's name as the user reads it, without the folder a recap has for itself. */
export const madeName = (name: string) => name.split('/').pop()!;

/** What fits under a file's name in the thread. */
export function madeSize(file: AiFile): string {
  const size = file.what === 'sound' ? null : `${file.width} × ${file.height}`;
  return [size, file.what === 'cover' ? null : time(file.durationUs), fileSize(file.bytes, 1)].filter(Boolean).join(' · ');
}

/** How much longer than the timeline a file of all of it can be, as sound ends in whole packets. */
const LENGTH_SLACK_US = US / 10;

/** Whether the video is the project as it is now, not a recap, a part of it, or older than a cut. */
function isWhole(file: AiFile) {
  const project = useEngine.getState().snapshot?.project;
  if (!project || file.what !== 'video' || file.recap) return false;
  return Math.abs(file.durationUs - projectDuration(project)) < LENGTH_SLACK_US;
}

/** Opens a file the AI made, to play it, save it or hand it on. */
export const openMade = (file: AiFile | { path: string }) =>
  useMade.setState({
    open:
      'path' in file
        ? { path: file.path, meta: '', aspect: 9 / 16 }
        : {
            path: exportedPath(file.name),
            meta: file.codec ? exportFacts(file.width, file.height, file.durationUs, file.fps, file.codec, file.bytes) : madeSize(file),
            aspect: file.width / file.height || 9 / 16,
            durationUs: file.durationUs,
            whole: isWhole(file),
          },
  });

export const closeMade = () => useMade.setState({ open: null });

/** The name such a file is open under. */
export const madeTitle = (path: string) => madeName(path.split('/').pop()!).replace(/\.\w+$/, '');
