import { Directory, File, Paths } from 'expo-file-system';
import { Platform } from 'react-native';

import { copyOut, saveDialog } from '../modules/nuzky-engine';
import { fileUri, localPath, message } from './engine';

/** Saves the file at `path` as `name` where the user chooses in Files. Resolves whether they chose. */
export async function saveFile(name: string, type: string, path: string): Promise<boolean> {
  if (Platform.OS === 'ios') return saveToFolder(name, type, (target) => fill(target, path));
  const uri = await saveDialog(name, type);
  if (uri) await copyOut(path, uri);
  return !!uri;
}

/** Saves `text` as `name` where the user chooses in Files. Resolves whether they chose. */
export async function saveText(name: string, text: string): Promise<boolean> {
  const draft = new File(Paths.cache, `${Date.now()}.txt`);
  try {
    await draft.write(text);
    return await saveFile(name, 'text/plain', localPath(draft.uri));
  } finally {
    if (draft.exists) draft.delete();
  }
}

/**
 * Makes `file` in a folder the user chooses in Files, numbered when its name is taken, and fills it with `write`, which
 * puts others beside it under the same name with the endings `beside`; one that fails is deleted. Resolves whether a folder was chosen.
 */
export async function saveToFolder(
  file: string,
  type: string,
  write: (target: File, folder: Directory, name: string) => Promise<unknown>,
  beside: string[] = [],
): Promise<boolean> {
  const folder = await pickFolder();
  if (!folder) return false;
  const name = freeName(folder, file, beside);
  const target = folder.createFile(name, type);
  try {
    await write(target, folder, name);
  } catch (e) {
    if (target.exists) target.delete();
    throw e;
  }
  return true;
}

/** Copies the file at `path` over `target`. On Android `File.copy` would delete a target in the user's folder first and
 * then have nothing to write to. */
export const fill = (target: File, path: string) =>
  Platform.OS === 'android' ? copyOut(path, target.uri) : new File(fileUri(path)).copy(target, { overwrite: true });

/** Android lets no app have the whole of the storage or of Download, where its picker would open. */
const DOCUMENTS = 'content://com.android.externalstorage.documents/document/primary%3ADocuments';

/** A folder the user chooses in Files, or null when they chose none. */
export async function pickFolder(): Promise<Directory | null> {
  try {
    return await Directory.pickDirectoryAsync(Platform.OS === 'android' ? DOCUMENTS : undefined);
  } catch (e) {
    if (/cancel/i.test(message(e))) return null;
    throw e;
  }
}

/** `file`, numbered when the folder has one of that name, or of its name with one of the endings `beside`. */
export function freeName(folder: Directory, file: string, beside: string[] = []) {
  const dot = file.includes('.') ? file.lastIndexOf('.') : file.length;
  const taken = new Set(folder.list().map((f) => f.name));
  const endings = [file.slice(dot), ...beside];
  let stem = file.slice(0, dot);
  for (let n = 2; endings.some((end) => taken.has(stem + end)); n++) stem = `${file.slice(0, dot)} ${n}`;
  return stem + file.slice(dot);
}

/** A name a file can have, from a project's. */
export function fileName(name: string) {
  const plain = name.replace(/[\\/:*?"<>|]+/g, '-').trim();
  return /^\.*$/.test(plain) ? 'Nuzky' : plain;
}

/** `name` without what would end a file's address or start a code in it, for a file other apps get. */
export const plainAddress = (name: string) => name.replace(/[#?%\s]+/g, ' ').trim() || 'Nuzky';
