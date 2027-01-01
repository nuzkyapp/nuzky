import { getDocumentAsync } from 'expo-document-picker';
import { File } from 'expo-file-system';
import { router } from 'expo-router';
import { Alert, Platform, Share } from 'react-native';

import type { TemplateInfo } from '../../../src/lib/types';
import { share } from '../../modules/nuzky-engine';
import { promptText, showActionSheet } from '../ActionSheet';
import { fail, fileUri, localPath, result } from '../engine';
import { fileName } from '../files';
import { say } from '../Messages';
import { lacking, loadOwnTemplates } from './templates';

const ENDING = 'nuzkytemplate';

/** Hands a template on as one file, which Nuzky opens on another phone or computer. */
async function hand({ id, name }: TemplateInfo) {
  const path = await result<string>('exportTemplate', { id, file: `${fileName(name)}.${ENDING}` });
  if (Platform.OS === 'android') await share(new File(fileUri(path)).contentUri, 'application/octet-stream');
  else await Share.share({ url: fileUri(path) });
}

const rename = ({ id, name: was }: TemplateInfo) =>
  promptText('Rename the template', undefined, was, 'Rename', async (name) => {
    if (!name || name === was) return;
    await result('renameTemplate', { id, name }).catch(fail);
    await loadOwnTemplates();
  });

const remove = ({ id, name }: TemplateInfo) =>
  Alert.alert(`Delete “${name}”?`, 'This cannot be undone. Videos made from it stay.', [
    { text: 'Cancel', style: 'cancel' },
    {
      text: 'Delete',
      style: 'destructive',
      onPress: async () => {
        await result('deleteTemplate', { id }).then(() => say(`Deleted the template “${name}”.`), fail);
        await loadOwnTemplates();
      },
    },
  ]);

/** What can be done with a template of one's own or Nuzky's, from its card. */
export function templateMenu(template: TemplateInfo) {
  const actions: [string, () => unknown][] = [
    ...(template.error ? [] : ([['Start a video', () => router.push({ pathname: '/fill-shots', params: { template: template.id } })]] as [string, () => unknown][])),
    ['Share as a file', () => hand(template).catch(fail)],
    ...(template.builtIn
      ? []
      : ([
          ['Rename', () => rename(template)],
          ['Delete', () => remove(template)],
        ] as [string, () => unknown][])),
  ];
  showActionSheet(
    {
      title: template.name,
      options: [...actions.map(([label]) => label), 'Cancel'],
      cancelButtonIndex: actions.length,
      destructiveButtonIndex: template.builtIn ? undefined : actions.length - 1,
      userInterfaceStyle: 'dark',
    },
    (i) => actions[i]?.[1](),
  );
}

/** Adds a template from a file picked in Files. */
export async function openTemplateFile() {
  try {
    const { assets } = await getDocumentAsync({ type: '*/*', copyToCacheDirectory: true });
    const file = assets?.[0];
    if (!file) return;
    if (!file.name.toLowerCase().endsWith(`.${ENDING}`)) return say(`${file.name} is no template of Nuzky. Its name ends with .${ENDING}.`);
    const added = await result<TemplateInfo>('importTemplate', { path: localPath(file.uri) });
    await loadOwnTemplates();
    say([`Added the template “${added.name}”.`, ...lacking(added)].join(' '));
  } catch (e) {
    fail(e);
  }
}
