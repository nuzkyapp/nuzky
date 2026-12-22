/** The preview's playback speeds, also the steps J and L go through. The phone app shares them, so this imports nothing of Tauri, the store or the DOM. */
export const SPEEDS = [0.5, 1, 1.5, 2, 3];

/** "1.5x" */
export const speedLabel = (speed: number) => `${speed}x`;
