import { File, Paths } from 'expo-file-system';
import { NetworkStateType, useNetworkState } from 'expo-network';
import { create } from 'zustand';

import { readLayouts, type SavedLayout } from '../../src/lib/layoutParts';

export type Settings = {
  setUp: boolean;
  speechModel: string;
  exactTiming: boolean;
  exportResolution: number;
  saveToAlbum: boolean;
  /** The ChatGPT model the AI panel edits with. */
  aiModel: string | null;
  /** Colours picked lately, the last one first, as `#rrggbb`. */
  recentColors: string[];
  /** Places and edges of clips the user saved to use again. */
  layouts: SavedLayout[];
};

const DEFAULTS: Settings = {
  setUp: false,
  speechModel: 'small',
  exactTiming: true,
  exportResolution: 1080,
  saveToAlbum: true,
  aiModel: null,
  recentColors: [],
  layouts: [],
};

const file = () => new File(Paths.document, 'nuzky', 'settings.json');

function read(): Settings {
  try {
    const kept = JSON.parse(file().textSync());
    return { ...DEFAULTS, ...kept, layouts: readLayouts(kept.layouts) };
  } catch {
    return DEFAULTS;
  }
}

export const useSettings = create<Settings>(read);

/** Changes settings and keeps them in the app's own folder. */
export function setSettings(change: Partial<Settings>) {
  useSettings.setState(change);
  const target = file();
  if (!target.parentDirectory.exists) target.parentDirectory.create({ intermediates: true });
  target.write(JSON.stringify(useSettings.getState()));
}

/** Whether the phone is online, and whether that is over mobile data. */
export function useOnline() {
  const state = useNetworkState();
  const online = state.isInternetReachable ?? state.isConnected ?? true;
  return { online, cellular: online && state.type === NetworkStateType.CELLULAR };
}
