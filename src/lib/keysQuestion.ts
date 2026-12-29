import { create } from "zustand";
import { PRESETS, choosePreset, shownKey, useKeys, type PresetId } from "./keys";
import { useEditor } from "./store";

/** Which editor's keys to use, asked again from Settings › General. Setup (src/lib/welcome.ts) asks it the first time. */
export const useKeysQuestion = create<{ open: boolean }>(() => ({ open: false }));

export const askKeysQuestion = () => useKeysQuestion.setState({ open: true });

/** A set's keys, or null to keep the keys as they are. */
export function answerKeysQuestion(preset: PresetId | null) {
  useKeysQuestion.setState({ open: false });
  if (!preset) return;
  const undo = useKeys.getState();
  choosePreset(preset);
  const dropped = Object.keys(undo.changed).length;
  const split = shownKey("split");
  useEditor.getState().toast({
    kind: "success",
    text: `Keys like ${PRESETS[preset].name}.${split ? ` ${split} splits.` : ""}${dropped ? ` ${dropped === 1 ? "Your 1 changed key is" : `Your ${dropped} changed keys are`} gone.` : ""}`,
    ...(dropped > 0 && { action: { label: "Undo", run: () => useKeys.setState(undo) } }),
  });
}
