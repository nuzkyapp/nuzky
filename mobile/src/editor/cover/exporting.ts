import { Directory, File, Paths } from 'expo-file-system';
import { create } from 'zustand';

import { coverFormat, needsPerson, thumbnailOf } from '../../../../src/lib/coverParts';
import { showActionSheet } from '../../ActionSheet';
import { call, fileUri, latestJob, localPath, message, runJob, sessionEpoch, useEngine } from '../../engine';
import { fileName, plainAddress } from '../../files';
import { say } from '../../Messages';
import { allowVision } from '../../models';
import { onCellular } from '../../settings';
import { fail } from '../controls';
import { fileSize } from '../export/size';
import { saveToPhotos, type Exported } from '../ExportDone';
import { makeOffered, useCover } from './state';

/** The export of a cover: running, or finished and shown until it is closed. */
export const useExport = create<{ busy: boolean; done: Exported | null }>(() => ({ busy: false, done: null }));

/** Counts exports begun and left, so one that ends after the user left it is dropped. */
let turn = 0;

/** Asks for the kind of file, then exports the cover on screen, making it first when the editor only offers it. */
export function askExport() {
  const { format } = useCover.getState();
  showActionSheet(
    {
      title: format === 'cover_9x16' ? 'Export the cover' : 'Export the YouTube thumbnail',
      options: ['PNG', 'JPEG under 2 MB', 'Cancel'],
      cancelButtonIndex: 2,
      userInterfaceStyle: 'dark',
    },
    (i) => {
      if (i === 0 || i === 1) exportCover(i === 0 ? 'png' : 'jpg').catch(fail);
    },
  );
}

async function exportCover(kind: 'png' | 'jpg') {
  if (useExport.getState().busy) return;
  const { format } = useCover.getState();
  const { width, height } = coverFormat(format);
  const epoch = sessionEpoch();
  const mine = ++turn;
  const left = () => mine !== turn || epoch !== sessionEpoch();
  const folder = new Directory(Paths.cache, 'exports', `cover-${Date.now()}`);
  let shown = false;
  useExport.setState({ busy: true });
  try {
    await makeOffered(format);
    const project = useEngine.getState().snapshot?.project;
    const cover = thumbnailOf(project, format);
    if (!project || !cover || left()) return;
    if (needsPerson(cover) && !(await allowVision('mask', await onCellular()))) return;
    folder.create({ intermediates: true });
    const name = `${plainAddress(fileName(project.name))} ${format === 'cover_9x16' ? 'cover' : 'YouTube thumbnail'}.${kind}`;
    const path = `${localPath(folder.uri).replace(/\/$/, '')}/${name}`;
    const { error, cancelled, result } = await runJob('exportCover', { format, path, epoch });
    if (error && !cancelled && !left()) useEngine.setState({ error: message(error) });
    if (error || left()) return;
    const kept = await saveToPhotos(path);
    if (left()) return;
    shown = true;
    useExport.setState({ done: { path, ...kept, meta: `${width} × ${height}  ·  ${fileSize(result.bytes, 1)}`, aspect: width / height } });
    if (result.note) say(result.note);
  } finally {
    if (!shown && folder.exists) folder.delete();
    if (mine === turn) useExport.setState({ busy: false });
  }
}

export function stopExport() {
  const job = latestJob('cover-export')(useEngine.getState());
  if (job && !job.done) call('cancel', { id: job.id }).catch(() => {});
}

/** Closes the finished export, whose copy in Nuzky's cache goes, and stops one that still runs. */
export function closeExport() {
  const { busy, done } = useExport.getState();
  turn++;
  if (busy) stopExport();
  if (done) {
    const folder = new File(fileUri(done.path)).parentDirectory;
    if (folder.exists) folder.delete();
  }
  useExport.setState({ busy: false, done: null });
}
