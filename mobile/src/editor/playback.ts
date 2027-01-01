import { useFocusEffect } from 'expo-router';
import { useCallback } from 'react';

import { projectDuration } from '../../../src/lib/project';
import { SPEEDS, speedLabel } from '../../../src/lib/speeds';
import { showActionSheet } from '../ActionSheet';
import { call, useEngine } from '../engine';
import { setSettings, useSettings } from '../settings';
import { useVoiceover, type Phase } from './voiceover';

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

/** While a voiceover is being taken the end of the video is the end of the take. */
const TAKING: Phase[] = ['countdown', 'recording', 'stopping'];

/** While the editor is in front and Loop is on, the preview that reached the end of the video plays on from its start. */
export function useLoopedPreview() {
  useFocusEffect(
    useCallback(
      () =>
        useEngine.subscribe(({ snapshot, transport }, before) => {
          if (transport.playing || !before.transport.playing || !snapshot) return;
          if (snapshot.sessionEpoch !== before.snapshot?.sessionEpoch || transport.turnedUs < projectDuration(snapshot.project)) return;
          const { previewLoop, previewSpeed } = useSettings.getState();
          if (previewLoop && !TAKING.includes(useVoiceover.getState().phase)) call('play', { rate: previewSpeed }).catch(() => {});
        }),
      [],
    ),
  );
}

/** While the editor is in front the preview is as loud as chosen; its sound comes back for what plays on a screen over it,
 * where a video that still plays would suddenly be heard, so it stops. */
export function useMutedPreview() {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const muted = useSettings((s) => s.previewMuted);
  useFocusEffect(
    useCallback(() => {
      if (!epoch || !muted) return;
      call('previewMuted', { on: true, epoch }).catch(() => {});
      return () => {
        if (useSettings.getState().previewMuted && useEngine.getState().transport.playing) call('pause').catch(() => {});
        call('previewMuted', { on: false, epoch }).catch(() => {});
      };
    }, [epoch, muted]),
  );
}
