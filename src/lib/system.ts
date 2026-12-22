export const MAC = navigator.userAgent.includes("Mac");
export const WINDOWS = navigator.userAgent.includes("Windows");

/** What the system calls the place deleted files go to. */
export const TRASH = WINDOWS ? "Recycle Bin" : "Trash";
