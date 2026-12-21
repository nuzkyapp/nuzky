import { create } from 'zustand';

import { exportedPath, type AiFile } from '../../ai';
import { time } from '../../theme';
import { exportFacts, type Exported } from '../ExportDone';
import { fileSize } from '../ExportSheet';

/** The file the AI made that is open over the editor, as a finished export is. */
export const useMade = create<{ open: Exported | null }>(() => ({ open: null }));

/** A file's name as the user reads it, without the moment it was made in it. */
export const madeName = (name: string) => name.replace(/ \d{13}(?=( cover| recap)?\.\w+$)/, '');

export function madeFacts(file: AiFile): string {
  if (file.what === 'sound') return [time(file.durationUs), fileSize(file.bytes, 1)].join('  ·  ');
  if (file.what === 'cover') return [`${file.width} × ${file.height}`, fileSize(file.bytes, 1)].join('  ·  ');
  if (!file.codec) return [`${file.width} × ${file.height}`, time(file.durationUs), fileSize(file.bytes, 1)].join('  ·  ');
  return exportFacts(file.width, file.height, file.durationUs, file.fps, file.codec, file.bytes);
}

/** Opens a file the AI made, to play it, save it or hand it on. */
export const openMade = (file: AiFile | { path: string }) =>
  useMade.setState({
    open:
      'path' in file
        ? { path: file.path, meta: '', aspect: 9 / 16 }
        : { path: exportedPath(file.name), meta: madeFacts(file), aspect: file.width / file.height || 9 / 16, durationUs: file.durationUs },
  });

export const closeMade = () => useMade.setState({ open: null });
