import { useEffect, useState } from 'react';

import { call } from '../engine';

export type Quality = 'small' | 'recommended' | 'high';

export const QUALITIES: { label: string; value: Quality }[] = [
  { label: 'Smaller', value: 'small' },
  { label: 'Balanced', value: 'recommended' },
  { label: 'Best', value: 'high' },
];

export type Estimate = { codec: string; bytes: Record<Quality, number> };

export function useExportEstimate(side: number, fps: number, durationUs: number): Estimate | null {
  const [estimate, setEstimate] = useState<Estimate | null>(null);
  useEffect(() => {
    let current = true;
    call<Estimate>('exportEstimate', { resolution: side, fps })
      .then((answer) => current && setEstimate(answer))
      .catch(() => current && setEstimate(null));
    return () => {
      current = false;
    };
  }, [side, fps, durationUs]);
  return estimate;
}
