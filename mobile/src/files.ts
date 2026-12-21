import { Directory, type File } from 'expo-file-system';

import { message } from './engine';

/**
 * Makes `file` in a folder the user chooses in Files, numbered when its name is taken, and fills it with `write`; one
 * that fails is deleted. Resolves whether a folder was chosen.
 */
export async function saveToFolder(
  file: string,
  type: string,
  write: (target: File, folder: Directory, name: string) => Promise<unknown>,
): Promise<boolean> {
  const folder = await pickFolder();
  if (!folder) return false;
  const name = freeName(folder, file);
  const target = folder.createFile(name, type);
  try {
    await write(target, folder, name);
  } catch (e) {
    if (target.exists) target.delete();
    throw e;
  }
  return true;
}

/** A folder the user chooses in Files, or null when they chose none. */
export async function pickFolder(): Promise<Directory | null> {
  try {
    return await Directory.pickDirectoryAsync();
  } catch (e) {
    if (/cancel/i.test(message(e))) return null;
    throw e;
  }
}

/** `file`, numbered when the folder has one of that name. */
export function freeName(folder: Directory, file: string) {
  const dot = file.includes('.') ? file.lastIndexOf('.') : file.length;
  const taken = new Set(folder.list().map((f) => f.name));
  let name = file;
  for (let n = 2; taken.has(name); n++) name = `${file.slice(0, dot)} ${n}${file.slice(dot)}`;
  return name;
}

/** A name a file can have, from a project's. */
export const fileName = (name: string) => name.replace(/[\\/:*?"<>|]+/g, '-').trim() || 'Nuzky';
