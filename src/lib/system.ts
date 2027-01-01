import { create } from "zustand";

export const MAC = navigator.userAgent.includes("Mac");
export const WINDOWS = navigator.userAgent.includes("Windows");
export const LINUX = !MAC && !WINDOWS;

/** What the app calls the computer it runs on. */
export const THIS_COMPUTER = MAC ? "This Mac" : "This computer";
export const ON_THIS_COMPUTER = MAC ? "on this Mac" : "on this computer";

/** Set at boot: in a Flatpak that keeps the computer's programs from Nuzky, the terminal command that lets it start them. */
export const useSandbox = create<{ allowPrograms: string | null }>(() => ({ allowPrograms: null }));

/** What to do when the system keychain refuses Nuzky. */
export const KEYCHAIN_HELP = MAC || WINDOWS ? "Allow Nuzky when the system asks." : "Start GNOME Keyring or KWallet, then restart Nuzky.";

/** What the system calls the place deleted files go to. */
export const TRASH = WINDOWS ? "Recycle Bin" : "Trash";

/** Where in the window a file is dragged, in CSS px. Tauri calls the position physical, but only on Windows it is; macOS and GTK give it in CSS px already. */
export const dragPoint = ({ x, y }: { x: number; y: number }) => {
  const k = WINDOWS ? window.devicePixelRatio || 1 : 1;
  return { x: x / k, y: y / k };
};
