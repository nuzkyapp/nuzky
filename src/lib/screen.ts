import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "./api";
import { showAllMedia } from "./mediaView";
import { currentEpoch, undoAction, useEditor } from "./store";
import type { ScreenRecording, ScreenWindow } from "./types";

/** The screen recording running, whose Stop is in the top bar. */
export const useScreen = create<{ recording: ScreenRecording | null; stopping: boolean }>(() => ({ recording: null, stopping: false }));

/** The projects whose format the user picked, which their first recording leaves alone. */
const formatPicked = new Set<string>();

export function pickedFormat() {
  const path = useEditor.getState().snap?.path;
  if (path) formatPicked.add(path);
}

let listening = false;
let saidNoClicks = false;

/** The recording that runs after the window reloaded, and the end of one the system stopped. */
export function watchScreenRecording() {
  void api.screenRecording().then((recording) => useScreen.setState({ recording }));
  if (listening) return;
  listening = true;
  void listen<string | null>("screen-recording-ended", async ({ payload: why }) => {
    await stopRecording(true);
    if (why) useEditor.getState().toast({ kind: "error", text: why });
  });
}

export async function startRecording(window: ScreenWindow | null) {
  watchScreenRecording();
  try {
    useScreen.setState({ recording: await api.screenRecordStart(window) });
  } catch (e) {
    // The user closed the desktop's question.
    if (!String(e).startsWith("CANCELLED")) useEditor.getState().toast({ kind: "error", text: errorText(e) });
  }
}

/** `keep` adds what was recorded to Media; otherwise it is deleted. */
export async function stopRecording(keep: boolean) {
  if (!useScreen.getState().recording || useScreen.getState().stopping) return;
  useScreen.setState({ stopping: true });
  const { toast, setSnap, snap: before } = useEditor.getState();
  const { clicks } = useScreen.getState().recording!;
  try {
    const snap = await api.screenRecordStop(keep, !!before && !formatPicked.has(before.path), currentEpoch());
    if (snap) {
      setSnap(snap);
      showAllMedia();
      const added = snap.project.assets[snap.project.assets.length - 1];
      const { width, height } = snap.project.canvas;
      const shaped = before && (before.project.canvas.width !== width || before.project.canvas.height !== height);
      const unseen = clicks || saidNoClicks ? "" : ". Wayland hides clicks, so it won't zoom in on them";
      saidNoClicks ||= !clicks;
      toast({ kind: "success", text: `${added?.name ?? "The recording"} is in Media${shaped ? ", and the project has its shape" : ""}${unseen}`, action: undoAction(snap) });
    } else if (!keep) toast({ kind: "info", text: "Recording deleted" });
    useScreen.setState({ recording: null });
  } catch (e) {
    toast({ kind: "error", text: errorText(e) });
    // A recording the project refused stays, to be added again or deleted.
    useScreen.setState({ recording: await api.screenRecording().catch(() => null) });
  } finally {
    useScreen.setState({ stopping: false });
  }
}
