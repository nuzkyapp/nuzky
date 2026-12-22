import { create } from 'zustand';

import { call, useEngine } from '../engine';

/** Whether the preview shows edits a finger or a control is still making. */
export const useShowing = create<{ on: boolean }>(() => ({ on: false }));

type Shown = { cmds: object[] | null; tUs?: number; epoch?: string };

let wanted: Shown | null = null;
let busy = false;

async function show() {
  if (busy) return;
  busy = true;
  while (wanted) {
    const { tUs, ...shown }: Shown = wanted;
    wanted = null;
    await call('previewEdits', shown)
      .then(() => tUs !== undefined && call('seek', { tUs }))
      .catch(() => {});
  }
  busy = false;
}

/**
 * Shows the project with `cmds` applied in the preview while a finger or a control still moves, without changing the
 * project: the frame at `tUs` when given, else the one under the playhead. Only the last of several asked for quickly
 * is drawn. `endEdits` follows once the control is let go.
 */
export function showEdits(cmds: object[], tUs?: number) {
  if (useEngine.getState().snapshot?.openRunLabel) return;
  useShowing.setState({ on: true });
  wanted = { cmds, tUs: tUs === undefined ? undefined : Math.round(tUs), epoch: useEngine.getState().snapshot?.sessionEpoch };
  show();
}

/** Shows the project as it is again, at the playhead; while the video plays it plays on, as moving there would break its sound. */
export function endEdits() {
  useShowing.setState({ on: false });
  const { snapshot, transport } = useEngine.getState();
  if (!snapshot) return void (wanted = null);
  wanted = { cmds: null, tUs: transport.playing ? undefined : Math.round(transport.tUs), epoch: snapshot.sessionEpoch };
  show();
}
