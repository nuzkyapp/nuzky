import { File } from 'expo-file-system';
import { Platform, Share } from 'react-native';

import { share } from '../modules/nuzky-engine';
import { showActionSheet } from './ActionSheet';
import { message, result, sessionEpoch, useEngine } from './engine';
import { fileName, freeName, saveToFolder } from './files';
import { say } from './Messages';

const SRT = 'application/x-subrip';

const nameOf = (path: string) => path.split('/').pop()!;
const uriOf = (path: string) => encodeURI(`file://${path}`);

const shareFile = (path: string) =>
  Platform.OS === 'android' ? share(new File(uriOf(path)).contentUri, SRT) : Share.share({ url: uriOf(path) });

/** Copies every file into one folder the user chooses. */
async function toFiles([first, ...rest]: string[]) {
  const saved = await saveToFolder(nameOf(first), SRT, async (target, folder) => {
    target.write(new File(uriOf(first)).textSync());
    for (const path of rest) folder.createFile(freeName(folder, nameOf(path)), SRT).write(new File(uriOf(path)).textSync());
  });
  if (saved) say(rest.length > 0 ? 'Saved the captions, a file per language.' : 'Saved the captions.');
}

let making = false;

/** Writes the open project's captions as .srt files, one per language, and asks where they go. `project` names them. */
export async function saveCaptions(project: string) {
  if (making) return;
  making = true;
  const fail = (e: unknown) => useEngine.setState({ error: message(e) });
  const epoch = sessionEpoch();
  try {
    const files = await result<string[]>('captionFiles', { name: fileName(project), epoch });
    if (epoch !== sessionEpoch()) return;
    const actions: [string, () => Promise<unknown>][] = [
      ...files.map((path): [string, () => Promise<unknown>] => [`Share ${nameOf(path)}`, () => shareFile(path)]),
      ['Save to Files', () => toFiles(files)],
    ];
    showActionSheet(
      { options: [...actions.map(([label]) => label), 'Cancel'], cancelButtonIndex: actions.length, userInterfaceStyle: 'dark' },
      (i) => actions[i]?.[1]().catch(fail),
    );
  } catch (e) {
    fail(e);
  } finally {
    making = false;
  }
}
