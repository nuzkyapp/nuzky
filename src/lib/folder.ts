import { api, errorText } from "./api";
import { useEditor } from "./store";

/** The folder a Flatpak gets for one file picked outside the folders it sees, which means nothing to a person. */
export const ONE_FILE_FOLDER = /^\/run\/(flatpak|user\/\d+)\/doc\/[^/]+$/;

/** Where an export went, for a person. */
export function savedTo(path: string) {
  const [, folder, name] = path.match(/^(.*)\/([^/]*)$/) ?? [];
  return folder && ONE_FILE_FOLDER.test(folder) ? `Saved as ${name}` : `Saved to ${path}`;
}

/** Shows a file selected in the system's file manager. */
export function showInFolder(path: string) {
  return api.showInFolder(path).catch((e) => useEditor.getState().toast({ kind: "error", text: `Couldn't show the file: ${errorText(e)}` }));
}
