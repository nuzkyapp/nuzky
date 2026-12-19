import { useEffect } from "react";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { aiLocked, applyZooms, currentEpoch, useEditor, whenIdle } from "./store";
import type { JobEvent, ZoomSuggestions } from "./types";

interface ZoomsState {
  found: ZoomSuggestions | null;
  finding: { job: string | null } | null;
  applying: boolean;
}

/** Suggested punch-ins, kept while Transcript and Tools come and go, so Tools can suggest and Transcript apply. */
export const useZooms = create<ZoomsState>(() => ({ found: null, finding: null, applying: false }));

let settle: ((found: boolean) => void) | null = null;

function finish(found: boolean) {
  const resolve = settle;
  settle = null;
  resolve?.(found);
}

useEditor.subscribe((s, prev) => {
  if (s.snap?.sessionEpoch === prev.snap?.sessionEpoch) return;
  useZooms.setState({ found: null, finding: null, applying: false });
  finish(false);
});

export async function suggestZooms(): Promise<boolean> {
  const { finding, applying } = useZooms.getState();
  if (finding || applying || aiLocked()) return false;
  const mine = { job: null };
  useZooms.setState({ finding: mine });
  const done = new Promise<boolean>((resolve) => (settle = resolve));
  await whenIdle();
  if (useZooms.getState().finding !== mine) return done;
  try {
    const id = await api.startZoomSuggestions(currentEpoch());
    if (useZooms.getState().finding !== mine) {
      void api.cancelJob(id);
      return done;
    }
    useZooms.setState({ finding: { job: id } });
    const ended = useEditor.getState().jobs[id];
    if (ended && ended.status !== "running") onZoomsJob(ended);
  } catch (e) {
    if (useZooms.getState().finding === mine) {
      useZooms.setState({ finding: null });
      useEditor.getState().toast({ kind: "error", text: `Suggest zooms failed: ${plainError(errorText(e))}` });
      finish(false);
    }
  }
  return done;
}

export function stopFindingZooms() {
  const { finding } = useZooms.getState();
  if (!finding) return;
  useZooms.setState({ finding: null });
  if (finding.job) void api.cancelJob(finding.job);
  finish(false);
}

export function onZoomsJob(job: JobEvent) {
  if (job.status === "running" || job.id !== useZooms.getState().finding?.job) return;
  useZooms.setState({ finding: null });
  const { toast } = useEditor.getState();
  if (job.status === "failed") toast({ kind: "error", text: `Suggest zooms failed: ${plainError(job.message ?? "")}` });
  if (job.status !== "done" || !job.output) return finish(false);
  const found = JSON.parse(job.output) as ZoomSuggestions;
  if (found.sessionEpoch !== currentEpoch()) return finish(false);
  if (found.zooms.length === 0) toast({ kind: "info", text: "No sentence stands out enough for a zoom." });
  useZooms.setState({ found: found.zooms.length ? found : null });
  finish(found.zooms.length > 0);
}

export function useFindingZooms(): { progress: number } | null {
  const finding = useZooms((s) => s.finding);
  const progress = useEditor((s) => (finding?.job ? (s.jobs[finding.job]?.progress ?? 0) : 0));
  return finding ? { progress } : null;
}

/** Zooms in on the suggested sentences as one undo step; resolves to whether they were applied and the suggestions closed. */
export async function applySuggestedZooms(): Promise<boolean> {
  const { found, finding, applying } = useZooms.getState();
  if (!found || finding || applying || aiLocked()) return false;
  useZooms.setState({ applying: true });
  try {
    const done = await applyZooms(found.key, found.zooms.map(({ from, to, scale }) => ({ from, to, scale })));
    if (done) useZooms.setState({ found: null });
    return done;
  } finally {
    useZooms.setState({ applying: false });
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
