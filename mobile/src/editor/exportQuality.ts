import { useEffect, useState } from 'react';

import { message, result } from '../engine';
import type { Quality } from '../../../src/lib/types';

export type { Quality };

export const QUALITIES: { label: string; value: Quality }[] = [
  { label: 'Smaller', value: 'small' },
  { label: 'Balanced', value: 'recommended' },
  { label: 'Best', value: 'high' },
];

/** The codec a video goes out in, how many bytes a second of it takes, and why the phone cannot write it. */
export type Estimate = { codec: string; bytesPerSecond: Record<Quality, number>; refused: string | null };

/**
 * What the engine's job `method` answers to `args`, asked again when they change or come back; without `args` it is not
 * asked. The last answer stays until the next one comes, and `asking` tells them apart.
 */
export function useAnswer<T>(method: string, args: object | null) {
  const key = args && JSON.stringify(args);
  const [state, setState] = useState<{ key: string | null; answer: T | null; error: string | null }>({
    key: null,
    answer: null,
    error: null,
  });
  useEffect(() => {
    if (!key) return;
    let live = true;
    result<T>(method, JSON.parse(key)).then(
      (answer) => live && setState({ key, answer, error: null }),
      (e) => live && setState({ key, answer: null, error: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [method, key]);
  return { answer: state.answer, error: state.key === key ? state.error : null, asking: key !== null && state.key !== key };
}
