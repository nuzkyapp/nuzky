import * as Linking from 'expo-linking';
import { create } from 'zustand';

import { useEngine } from '../engine';
import { knowReducedMotion } from '../phone';
import { setSettings, useSettings } from '../settings';

/** Whether the welcome opens in this start; null until that is known. */
export const useWelcome = create<{ due: boolean | null }>(() => ({ due: null }));

/** Once per start: the welcome opens for everybody who has not finished or skipped it, unless Nuzky just crashed or was
 * opened by a link, such as a sign-in code. Then it waits for the next start. */
export async function startWelcome() {
  await knowReducedMotion();
  const over = useSettings.getState().welcome === 'over';
  const link = over ? null : await Linking.getInitialURL().catch(() => null);
  const leads = !!link && !!Linking.parse(link).path;
  useWelcome.setState({ due: !over && !leads && !useEngine.getState().crashed });
}

/** The welcome was finished or skipped: it does not open by itself again. */
export function endWelcome() {
  setSettings({ welcome: 'over', setUp: true });
  useWelcome.setState({ due: false });
}
