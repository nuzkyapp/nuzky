import { create } from 'zustand';

import { exportedPath, type AiFile } from '../../ai';
import { time } from '../../theme';
import { exportFacts, type Exported } from '../ExportDone';
import { fileSize } from '../export/size';

/** The file the AI made that is open over the editor, as a finished export is. */
export const useMade = create<{ open: Exported | null }>(() => ({ open: null }));

/** A file's name as the user reads it, without the moment it was made in it. */
export const madeName = (name: string) => name.replace(/ \d{13}(?=( cover| recap)?\.\w+$)/, '');

/** What fits under a file's name in the thread. */
export function madeSize(file: AiFile): string {
  const size = file.what === 'sound' ? null : `${file.width} × ${file.height}`;
  return [size, file.what === 'cover' ? null : time(file.durationUs), fileSize(file.bytes, 1)].filter(Boolean).join(' · ');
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
          },
  });

export const closeMade = () => useMade.setState({ open: null });

/** The name such a file is open under. */
export const madeTitle = (path: string) => madeName(path.split('/').pop()!).replace(/\.\w+$/, '');
