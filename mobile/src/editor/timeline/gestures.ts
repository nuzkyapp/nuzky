import * as Haptics from 'expo-haptics';
import { useRef } from 'react';
import { PanResponder, type PanResponderGestureState } from 'react-native';
import { create } from 'zustand';

import type { TrimLimits, Trimmed } from '../../../../src/lib/moves';
import type { Clip, Track } from '../../types';
import type { Move } from './drop';

/** How long a finger rests on a clip before it lifts to move, as iOS lifts a row to reorder it. */
const LIFT_MS = 350;
/** How near an edge comes to another edge or the playhead before it snaps there. */
export const SNAP_PX = 10;
export const useMove = create<{ move: Move | null }>(() => ({ move: null }));

/** A side of the selected clip under the finger, and where it leaves the clip. */
export type Trim = {
  clip: Clip;
  track: Track;
  side: 'left' | 'right';
  limits: TrimLimits;
  candidates: number[];
  t0: number;
  snapUs: number | null;
  result: Trimmed;
};

export const useTrim = create<{ trim: Trim | null }>(() => ({ trim: null }));

export type LiftHandlers = {
  onTap: (clipId: string) => void;
  /** The finger rested on the clip `y` below its top; false when it cannot move, which keeps the timeline scrolling. */
  onLift: (clipId: string, y: number) => boolean;
  onDrag: (dx: number, dy: number, pageX: number) => void;
  onDrop: () => void;
  onCancel: () => void;
};

/** A tap, or a long press that lifts the clip and then moves it with the finger; moving before the lift scrolls. */
export function useLift(handlers: LiftHandlers | undefined, clipId: string) {
  const props = useRef({ handlers, clipId });
  props.current = { handlers, clipId };
  const state = useRef<{ timer: ReturnType<typeof setTimeout> | null; lifted: boolean }>({ timer: null, lifted: false });
  const settle = () => {
    if (state.current.timer) clearTimeout(state.current.timer);
    const lifted = state.current.lifted;
    state.current = { timer: null, lifted: false };
    return lifted;
  };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => !!props.current.handlers,
      onPanResponderTerminationRequest: () => !state.current.lifted,
      onPanResponderGrant: (e) => {
        const y = e.nativeEvent.locationY;
        state.current.timer = setTimeout(() => {
          state.current.timer = null;
          state.current.lifted = props.current.handlers?.onLift(props.current.clipId, y) ?? false;
          if (state.current.lifted) Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Medium).catch(() => {});
        }, LIFT_MS);
      },
      onPanResponderMove: (e, g) => {
        if (state.current.lifted) props.current.handlers?.onDrag(g.dx, g.dy, e.nativeEvent.pageX);
        else if (state.current.timer && Math.hypot(g.dx, g.dy) > 8) settle();
      },
      onPanResponderRelease: (_, g: PanResponderGestureState) => {
        const waiting = !!state.current.timer;
        if (settle()) props.current.handlers?.onDrop();
        else if (waiting && Math.hypot(g.dx, g.dy) <= 8) props.current.handlers?.onTap(props.current.clipId);
      },
      onPanResponderTerminate: () => {
        if (settle()) props.current.handlers?.onCancel();
      },
    }),
  ).current;
  return responder.panHandlers;
}
