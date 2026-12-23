import { create } from "zustand";

export const MAC = navigator.userAgent.includes("Mac");
export const WINDOWS = navigator.userAgent.includes("Windows");

/** Set at boot: in a Flatpak that keeps the computer's programs from Nuzky, the terminal command that lets it start them. */
export const useSandbox = create<{ allowPrograms: string | null }>(() => ({ allowPrograms: null }));

/** What the system calls the place deleted files go to. */
export const TRASH = WINDOWS ? "Recycle Bin" : "Trash";
