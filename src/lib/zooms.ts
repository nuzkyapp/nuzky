import { useEffect } from "react";
import { create } from "zustand";
import { api, errorText } from "./api";
import { aiLocked, applyZooms, currentEpoch, useEditor } from "./store";
import type { ZoomSuggestions } from "./types";

interface ZoomsState {
  /** Suggested sentences for the words they were made for; shown only while those words are the transcript's. */
  found: ZoomSuggestions | null;
  /** What is waiting for the backend. */
  pending: "suggesting" | "applying" | null;
}

/** Suggested punch-ins, kept while Transcript and Tools come and go, so Tools can suggest and Transcript apply. */
export const useZooms = create<ZoomsState>(() => ({ found: null, pending: null }));

// Another project's sentences never show, and its answer, still on its way, is dropped.
useEditor.subscribe((s, prev) => {
  if (s.snap?.sessionEpoch !== prev.snap?.sessionEpoch) useZooms.setState({ found: null, pending: null });
});

/** Marks the sentences said with emphasis; resolves to whether any were found. */
export async function suggestZooms(): Promise<boolean> {
  if (useZooms.getState().pending || aiLocked()) return false;
  // suggest_zooms reads whatever project is open, so an answer for the one before is dropped here.
  const epoch = currentEpoch();
  useZooms.setState({ pending: "suggesting" });
  try {
    const next = await api.suggestZooms();
    if (currentEpoch() !== epoch) return false;
    if (next.zooms.length === 0) useEditor.getState().toast({ kind: "info", text: "No sentence stands out enough for a zoom." });
    useZooms.setState({ found: next.zooms.length ? next : null, pending: null });
    return next.zooms.length > 0;
  } catch (e) {
    if (currentEpoch() !== epoch) return false;
    useZooms.setState({ pending: null });
    useEditor.getState().toast({ kind: "error", text: errorText(e) });
    return false;
  }
}

/** Zooms in on the suggested sentences as one undo step; resolves to whether they were applied and the suggestions closed. */
export async function applySuggestedZooms(): Promise<boolean> {
  const { found, pending } = useZooms.getState();
  if (!found || pending || aiLocked()) return false;
  useZooms.setState({ pending: "applying" });
  try {
    const done = await applyZooms(found.key, found.zooms.map(({ from, to, scale }) => ({ from, to, scale })));
    if (done) useZooms.setState({ found: null });
    return done;
  } finally {
    if (useZooms.getState().pending === "applying") useZooms.setState({ pending: null });
  }
}

export const dismissZooms = () => useZooms.setState({ found: null });

/** The suggestions for the transcript with `key`, or null; once the words change they go for good. */
export function useSuggestedZooms(key: string | undefined) {
  useEffect(() => {
    if (key !== undefined) useZooms.setState((s) => (s.found && s.found.key !== key ? { found: null } : s));
  }, [key]);
  return useZooms((s) => (s.found && s.found.key === key ? s.found.zooms : null));
}
