import { create } from 'zustand';

import { call } from './engine';
import type { StyleAction, StyleView } from '../../src/lib/types';

export type { StyleView };

type StyleState = { view: StyleView | null; busy: boolean };

/** The creator's style as the engine keeps it, the same EDIT.md the desktop and agents read with get_style. */
export const useStyle = create<StyleState>(() => ({ view: null, busy: false }));

export async function loadStyle() {
  useStyle.setState({ view: await call<StyleView>('styleView') });
}

/** Changes the style and shows it as the engine answers; one change at a time. */
export async function changeStyle(action: StyleAction) {
  if (useStyle.getState().busy) return;
  useStyle.setState({ busy: true });
  try {
    useStyle.setState({ view: await call<StyleView>('styleAct', { action }) });
  } finally {
    useStyle.setState({ busy: false });
  }
}
