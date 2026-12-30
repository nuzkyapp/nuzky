import { useRef, useState, type KeyboardEvent } from "react";
import { ACTIONS, chordsOf, keysOf, reserved, resetKey, setKey, systemKey, type ActionId } from "./keys";

/** A key another action holds, waiting for a yes; `reset` when Back to the set's key asked for it, so the set's other keys come back too. */
export type PendingKey = { id: ActionId; chord: string; from: ActionId; reset?: boolean };

export const actionLabel = (id: ActionId) => ACTIONS.find((a) => a.id === id)!.label;

/** The action other than `id` that holds `chord` now. */
export const keyHolder = (chord: string, id?: ActionId) => ACTIONS.find((a) => a.id !== id && keysOf(a.id).includes(chord))?.id;

/** Another editor's set names some keys by their place (Ctrl+Shift+[), so a key an action holds that way is that key. */
const inFormAnActionHolds = (chords: string[]) => chords.find((c) => keyHolder(c)) ?? chords[0];

/** Changing an action's key by pressing the new one, as Settings › Keyboard and setup do: which action waits for keys, the key another action holds and why a key was refused. */
export function useKeyCapture() {
  const [recording, setRecording] = useState<ActionId | null>(null);
  const [pending, setPending] = useState<PendingKey | null>(null);
  const [note, setNote] = useState<{ id: ActionId; text: string } | null>(null);
  const spaceTaken = useRef(false);

  const clear = () => {
    setPending(null);
    setNote(null);
  };

  /** Takes the key pressed for `id`. `Tab` ends the waiting and moves on, `Esc` ends it. */
  const record = (id: ActionId, e: KeyboardEvent<HTMLElement>) => {
    if (e.key === "Tab") return setRecording(null);
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return setRecording(null);
    const chords = chordsOf(e.nativeEvent);
    if (!chords.length) return;
    spaceTaken.current = e.key === " ";
    setRecording(null);
    if (chords.some(reserved)) return setNote({ id, text: `${systemKey(chords[0])} keeps its own job in Nuzky. Try another key.` });
    const chord = inFormAnActionHolds(chords);
    const from = keyHolder(chord, id);
    if (from) return setPending({ id, chord, from });
    setKey(id, chord);
  };

  return {
    recording,
    pending,
    note,
    /** Waits for the new keys of `id`; `null` stops waiting. */
    wait: (id: ActionId | null) => {
      clear();
      setRecording(id);
    },
    record,
    /** On the control that records, so releasing a Space it took does not click it. */
    released: (e: KeyboardEvent<HTMLElement>) => {
      if (e.key !== " " || !spaceTaken.current) return;
      e.preventDefault();
      spaceTaken.current = false;
    },
    stop: () => setRecording(null),
    clear,
    ask: setPending,
    /** Gives the key to the action that asked for it; the one that held it loses it. */
    take: () => {
      if (!pending) return;
      setKey(pending.id, pending.chord);
      if (pending.reset) resetKey(pending.id);
      setPending(null);
    },
  };
}
