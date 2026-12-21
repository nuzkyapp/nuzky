/** The resolutions, by their shorter side, and the frame rates a project and its export can have. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
export const RESOLUTIONS = [
  { id: 720, label: "720p" },
  { id: 1080, label: "1080p" },
  { id: 1440, label: "1440p" },
  { id: 2160, label: "4K" },
];
export const FRAME_RATES = [24, 25, 30, 50, 60];

const NAMES: Record<number, string> = { 720: "HD", 1080: "FHD", 1440: "2K", 2160: "4K" };
/** What the shorter side `short` is called, short enough for a chip. */
export const resolutionName = (short: number) => NAMES[short] ?? `${short}p`;
