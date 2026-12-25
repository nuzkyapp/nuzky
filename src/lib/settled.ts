import { useEffect, useState } from "react";
import { currentEpoch } from "./store";

/**
 * What `ask` answers for `key`, null until it does, when it fails and while there is no key. It is asked again when `again`
 * changes, once that rested for `restMs`, so a drag does not ask at every step; an answer for another project is dropped.
 * `ask` stays the same function between renders.
 */
export function useSettled<T>(key: string | null, again: string, restMs: number, ask: (key: string, epoch: string | undefined) => Promise<T>): T | null {
  const [found, setFound] = useState<T | null>(null);
  useEffect(() => {
    if (key === null) return;
    let current = true;
    const epoch = currentEpoch();
    const timer = setTimeout(() => {
      ask(key, epoch).then(
        (answer) => current && currentEpoch() === epoch && setFound(answer),
        () => current && setFound(null),
      );
    }, restMs);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [key, again, restMs, ask]);
  return key === null ? null : found;
}
