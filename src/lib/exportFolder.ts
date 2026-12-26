import { homeDir, join, videoDir } from "@tauri-apps/api/path";
import type { DialogFilter } from "@tauri-apps/plugin-dialog";
import { ONE_FILE_FOLDER } from "./folder";
import { pickSavePath } from "./pick";
import { useEditor } from "./store";

const KEY = "nuzky.exportFolders";
/** Where a running AppImage keeps its own read-only files. Nuzky 0.1.22 could offer it for an export and remember it. */
const APPIMAGE_MOUNT = /\/\.mount_[^/]+(\/|$)/;

/** The folder each project last exported to, by its file; "" holds the one any project last exported to. */
function folders(): Record<string, string> {
  try {
    return (JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, string> | null) ?? {};
  } catch {
    return {};
  }
}

async function exportPath(name: string) {
  const saved = folders();
  const last = [saved[useEditor.getState().snap?.path ?? ""], saved[""]].find((folder) => folder && !APPIMAGE_MOUNT.test(folder));
  const folder = last ?? (await videoDir().catch(homeDir));
  return join(folder, name);
}

/** The save dialogs a WebDriver flow answered, by the path each offered; see `answerNextSave`. */
export const savesAsked: string[] = [];
let answer: string | true | null = null;

/**
 * Makes the next save dialog of an export return `path`, or the path it offers as Save does, for a WebDriver flow in a
 * development build: on macOS the dialog runs in another process, which the flow cannot press.
 */
export function answerNextSave(path?: string) {
  answer = path ?? true;
}

/**
 * Asks where to save an export, named `name`. Every export, the video, its captions, the cover, the recap and the transcript, starts
 * in the folder this project last exported to, else the one any project did, else Videos, or home on a system without one, so they land together;
 * the folder chosen is remembered. Null when cancelled.
 */
export async function askExportPath(name: string, filters: DialogFilter[]) {
  const defaultPath = await exportPath(name);
  const answered = import.meta.env.DEV ? answer : null;
  answer = null;
  if (answered) savesAsked.push(defaultPath);
  const picked = answered ? (answered === true ? defaultPath : answered) : await pickSavePath({ defaultPath, filters });
  const folder = picked?.replace(/[\\/][^\\/]*$/, "");
  // A Flatpak gets a file outside the folders it sees in a folder made for that file alone, which takes no other export.
  const forOneFile = ONE_FILE_FOLDER.test(folder ?? "");
  if (picked && folder && folder !== picked && !forOneFile) {
    localStorage.setItem(KEY, JSON.stringify({ ...folders(), [useEditor.getState().snap?.path ?? ""]: folder, "": folder }));
  }
  return picked;
}
