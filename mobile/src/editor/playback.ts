import { useEffect } from 'react';

import { SPEEDS, speedLabel } from '../../../src/lib/speeds';
import { showActionSheet } from '../ActionSheet';
import { call, useEngine } from '../engine';
import { setSettings, useSettings } from '../settings';

/** How this phone plays and shows the preview: none of it is part of the project or the export. */

/** Plays from the playhead at the chosen speed, or pauses. */
export function togglePlay() {
  const { playing } = useEngine.getState().transport;
  return call(playing ? 'pause' : 'play', playing ? {} : { rate: useSettings.getState().previewSpeed });
}

/** Lets the user choose the speed Play plays at; while the video plays it goes on at it. */
export function chooseSpeed() {
  const now = useSettings.getState().previewSpeed;
  showActionSheet(
    {
      title: `Preview speed, now ${speedLabel(now)}`,
      options: [...SPEEDS.map(speedLabel), 'Cancel'],
      cancelButtonIndex: SPEEDS.length,
      userInterfaceStyle: 'dark',
    },
    (i) => {
      const speed = SPEEDS[i];
      if (speed === undefined || speed === now) return;
      setSettings({ previewSpeed: speed });
      if (useEngine.getState().transport.playing) call('play', { rate: speed }).catch(() => {});
    },
  );
}

/** While the editor is open the preview is as loud as chosen; its sound comes back for what plays elsewhere. */
export function useMutedPreview() {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const muted = useSettings((s) => s.previewMuted);
  useEffect(() => {
    if (!epoch || !muted) return;
    call('previewMuted', { on: true, epoch }).catch(() => {});
    return () => {
      call('previewMuted', { on: false, epoch }).catch(() => {});
    };
  }, [epoch, muted]);
}
