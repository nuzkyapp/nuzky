import { Paths } from 'expo-file-system';

export function fileSize(bytes: number, decimals = 0): string {
  if (bytes < 1e5) return `${Math.round(bytes / 1e3)} kB`;
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(bytes >= 1e10 ? 0 : 1)} GB`;
  return `${(bytes / 1e6).toFixed(bytes < 1e6 ? 1 : decimals)} MB`;
}

/** The largest box of `aspect` in `width` × `height`. */
export function fit(aspect: number, width: number, height: number) {
  const w = Math.max(0, Math.min(width, height * aspect));
  return { width: w, height: w / aspect };
}

/** What is free on the phone, in bytes, when the system says it. */
export function freeSpace(): number | null {
  try {
    return Paths.availableDiskSpace;
  } catch {
    return null;
  }
}
