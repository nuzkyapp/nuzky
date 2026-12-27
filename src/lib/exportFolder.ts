import { homeDir, join, sep, videoDir } from "@tauri-apps/api/path";
import type { DialogFilter } from "@tauri-apps/plugin-dialog";
import { api, type ExportDestination } from "./api";
import { ONE_FILE_FOLDER } from "./folder";
import { pickFiles, pickSavePath } from "./pick";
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

function rememberFolder(folder: string) {
  localStorage.setItem(KEY, JSON.stringify({ ...folders(), [useEditor.getState().snap?.path ?? ""]: folder, "": folder }));
}

/**
 * The folder every export of the open project starts in: the one it last exported to, else the one any project did,
 * else Videos, or home on a system without one, so the files of one video land together. Null when neither is known.
 */
export async function exportFolder(): Promise<string | null> {
  const saved = folders();
  const last = [saved[useEditor.getState().snap?.path ?? ""], saved[""]].find((folder) => folder && !APPIMAGE_MOUNT.test(folder));
  return last ?? videoDir().catch(homeDir).catch(() => null);
}

let home: string | null = null;
void homeDir().then(
  (dir) => (home = dir.replace(/[\\/]+$/, "")),
  () => {},
);

/** A folder as the Save to row shows it: its name, and its path with the home folder as `~`. */
export function folderLabel(folder: string) {
  const trimmed = folder.replace(/[\\/]+$/, "") || folder;
  const name = trimmed.split(/[\\/]/).pop() || trimmed;
  const path = home && (trimmed === home || trimmed.startsWith(home + sep())) ? `~${trimmed.slice(home.length)}` : trimmed;
  return { name, path };
}

const UNSAFE = /[\\/:*?"<>|\u0000-\u001f]/;

/** The project's or a part's name as a file name: what a file name cannot hold becomes a dash. */
export const safeName = (name: string, fallback = "Nuzky export") => name.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, "-").trim() || fallback;

/** Why `stem` cannot name a file, or null. Only a name, never a path: the folder comes from Save to. */
export function nameProblem(stem: string): string | null {
  const name = stem.trim();
  if (!name) return "Type a name for the file.";
  if (UNSAFE.test(name)) return 'A file name cannot hold / \\ : * ? " < > |';
  if (/^\.+$/.test(name)) return "Type a name for the file.";
  return null;
}

/** `stem` without the extension typed after it, as the field shows the extension itself. */
export const stemOf = (stem: string, ext: string) => stem.trim().replace(new RegExp(`\\.${ext}$`, "i"), "").trim();

/** The file an export writes: only `folder`, the name and the extension, so a typed name never leaves the folder. */
export async function exportFile(folder: string, stem: string, ext: string) {
  const name = stemOf(stem, ext);
  if (nameProblem(name)) throw new Error(nameProblem(name)!);
  return join(folder, `${name}.${ext}`);
}

/** The folders a WebDriver flow chose, by the folder each picker started in; see `answerNextFolder`. */
export const foldersAsked: string[] = [];
let folderAnswer: string | null = null;

/** Makes the next Change… of an export choose `path`, for a WebDriver flow in a development build. */
export function answerNextFolder(path: string) {
  folderAnswer = path;
}

/** Change… in Save to: a folder picker that starts in `current`, the choice remembered for this project and the next. */
export async function chooseExportFolder(current: string | null) {
  const answered = import.meta.env.DEV ? folderAnswer : null;
  folderAnswer = null;
  if (answered) foldersAsked.push(current ?? "");
  const picked = answered ?? (await pickFiles({ directory: true, defaultPath: current ?? undefined, title: "Save exports to" }));
  if (typeof picked !== "string") return null;
  rememberFolder(picked);
  return picked;
}

/** Keeps `folder` as where this project and the next export, once an export started in it. */
export const keepExportFolder = rememberFolder;

/**
 * What is at `path` once the name stops changing for a moment: `onAnswer` gets it, or null for nothing there. An answer
 * for a path no longer asked about is dropped. Returns a function that stops waiting.
 */
export function watchDestination(path: string | null, onAnswer: (path: string, found: ExportDestination | null) => void, delayMs = 200) {
  if (!path) return () => {};
  let live = true;
  const timer = window.setTimeout(() => {
    api.exportDestination(path).then(
      (found) => live && onAnswer(path, found),
      () => live && onAnswer(path, null),
    );
  }, delayMs);
  return () => {
    live = false;
    window.clearTimeout(timer);
  };
}

/** The save dialogs a WebDriver flow answered, by the path each offered; see `answerNextSave`. */
export const savesAsked: string[] = [];
let answer: string | true | null = null;

/**
 * Makes the next save dialog return `path`, or the path it offers as Save does, for a WebDriver flow in a development
 * build: on macOS the dialog runs in another process, which the flow cannot press.
 */
export function answerNextSave(path?: string) {
  answer = path ?? true;
}

/**
 * Asks where to save a file that goes beside the exports, named `name`: the captions alone and the transcript. It starts
 * in the export folder (see `exportFolder`); the folder chosen is remembered. Null when cancelled.
 */
export async function askExportPath(name: string, filters: DialogFilter[]) {
  const folder = await exportFolder();
  const defaultPath = folder ? await join(folder, name).catch(() => name) : name;
  const answered = import.meta.env.DEV ? answer : null;
  answer = null;
  if (answered) savesAsked.push(defaultPath);
  const picked = answered ? (answered === true ? defaultPath : answered) : await pickSavePath({ defaultPath, filters });
  const chosen = picked?.replace(/[\\/][^\\/]*$/, "");
  // A Flatpak gets a file outside the folders it sees in a folder made for that file alone, which takes no other export.
  if (picked && chosen && chosen !== picked && !ONE_FILE_FOLDER.test(chosen)) rememberFolder(chosen);
  return picked;
}
