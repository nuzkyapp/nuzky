import { create } from "zustand";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { SPEEDS as SHARED_SPEEDS } from "./speeds";

const MUTED_KEY = "nuzky.previewMuted";
const VOLUME_KEY = "nuzky.previewVolume";
const SPEED_KEY = "nuzky.previewSpeed";
const LOOP_KEY = "nuzky.previewLoop";

/** The preview's playback speeds, also the steps J and L go through: the phone's, and a slow one to look closely. */
export const SPEEDS = [0.25, ...SHARED_SPEEDS];
const savedSpeed = Number(localStorage.getItem(SPEED_KEY));
const savedVolume = Number(localStorage.getItem(VOLUME_KEY) ?? 1);
/** What turning the sound on brings back after the slider was pulled down to 0. */
const VOLUME_AFTER_ZERO = 0.5;

/** How this computer plays the preview; none of it is part of the project or the export. */
export const usePreview = create(() => ({
  muted: localStorage.getItem(MUTED_KEY) === "1",
  /** From 0 to 1, kept while muted. */
  volume: savedVolume >= 0 && savedVolume <= 1 ? savedVolume : 1,
  /** Playing on from the other end when the timeline ends. */
  loop: localStorage.getItem(LOOP_KEY) === "1",
  /** The speed Play plays forwards at. */
  speed: SPEEDS.includes(savedSpeed) ? savedSpeed : 1,
  /** The speed the timeline plays at now, below zero backwards; 1 when paused. */
  rate: 1,
  full: false,
  /** The share of the frame's width, from the left, shown before the clips' adjustments; `null` when not comparing. */
  compare: null as number | null,
}));

export function toggleCompare() {
  usePreview.setState({ compare: usePreview.getState().compare === null ? 0.5 : null });
}

export function rememberSpeed(speed: number) {
  localStorage.setItem(SPEED_KEY, String(speed));
  usePreview.setState({ speed });
}

/** "1.5×" */
export const speedLabel = (speed: number) => `${speed}×`;

function rememberSound(muted: boolean, volume: number) {
  localStorage.setItem(MUTED_KEY, muted ? "1" : "0");
  localStorage.setItem(VOLUME_KEY, String(volume));
  usePreview.setState({ muted, volume });
}

export function toggleMuted() {
  const { muted, volume } = usePreview.getState();
  rememberSound(!muted, volume || VOLUME_AFTER_ZERO);
}

/** Moving the slider turns a muted preview on; at 0 it is muted. */
export const setVolume = (volume: number) => rememberSound(volume === 0, volume);

export function toggleLoop() {
  const loop = !usePreview.getState().loop;
  localStorage.setItem(LOOP_KEY, loop ? "1" : "0");
  usePreview.setState({ loop });
}

/** The UI flows replace its full screen calls, so a run never takes over the screen. */
export const appWindow = getCurrentWindow();
/** A window already in full screen stays in it when the preview leaves. */
let windowWasFull = false;
// One window change at a time: a quick second press must know what the first one found.
let windowChange = Promise.resolve();

export function toggleFullPreview() {
  const full = !usePreview.getState().full;
  usePreview.setState({ full });
  const change = async () => {
    if (full) windowWasFull = await appWindow.isFullscreen();
    if (!windowWasFull) await appWindow.setFullscreen(full);
  };
  windowChange = windowChange.then(change, change);
  return windowChange;
}
