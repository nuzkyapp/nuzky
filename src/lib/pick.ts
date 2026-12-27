import { open, save, type OpenDialogOptions, type OpenDialogReturn, type SaveDialogOptions } from "@tauri-apps/plugin-dialog";
import { api, errorText, plainError } from "./api";
import { useEditor } from "./store";
import { WINDOWS } from "./system";

/** On Windows, the folder the last file was picked from: a dialog told where to start no longer remembers it itself. */
const KEY = "nuzky.pickFolder";

/** Where a file dialog starts, or false after telling the person that the system has none. */
async function start(dialog: "files" | "folder" | "save"): Promise<string | null | false> {
  try {
    return await api.fileDialogStart(dialog, localStorage.getItem(KEY));
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
    return false;
  }
}

/** Asks for files or a folder, starting in `defaultPath`, else where the last ones were picked, on Windows at first in Videos. Null when cancelled. */
export async function pickFiles<T extends OpenDialogOptions>(options: T): Promise<OpenDialogReturn<T> | null> {
  const folder = await start(options.directory ? "folder" : "files");
  if (folder === false) return null;
  const picked = await open<T>({ ...options, defaultPath: options.defaultPath ?? folder ?? undefined });
  const [first] = [picked].flat();
  if (WINDOWS && first && !options.defaultPath) localStorage.setItem(KEY, options.directory ? first : first.replace(/[^\\/]*$/, ""));
  return picked;
}

/** Asks where to save a file. Null when cancelled. */
export async function pickSavePath(options: SaveDialogOptions): Promise<string | null> {
  return (await start("save")) === false ? null : save(options);
}
