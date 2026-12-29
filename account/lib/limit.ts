/** Counts what comes for each key within `windowMs`, in memory, and answers how many seconds to wait once `max` came, 0 before. */
export function requestCounter(max: number, windowMs: number): (key: string) => number {
  const windows = new Map<string, { start: number; count: number }>();
  return (key) => {
    const now = performance.now();
    for (const [other, { start }] of windows) {
      if (now - start < windowMs) break;
      windows.delete(other);
    }
    const window = windows.get(key) ?? { start: now, count: 0 };
    if (window.count >= max) return Math.ceil((window.start + windowMs - now) / 1000);
    window.count++;
    windows.set(key, window);
    return 0;
  };
}
