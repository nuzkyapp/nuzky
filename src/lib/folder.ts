import { api, errorText } from "./api";
import { useEditor } from "./store";

/** Shows a file selected in the system's file manager. */
export function showInFolder(path: string) {
  return api.showInFolder(path).catch((e) => useEditor.getState().toast({ kind: "error", text: `Couldn't show the file: ${errorText(e)}` }));
}
