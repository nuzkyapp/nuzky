import { create } from "zustand";
import { useEditor } from "./store";

/** The text the palette opens with, such as the letter typed on the home screen that opened it. */
export const usePalette = create<{ initial: string }>(() => ({ initial: "" }));

/** Opens the palette over either screen, with `text` already typed. */
export function openPalette(text = "") {
  usePalette.setState({ initial: text });
  useEditor.setState({ launcherOpen: true });
}
