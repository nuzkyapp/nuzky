import { File, Paths } from 'expo-file-system';
import { NetworkStateType, getNetworkStateAsync, useNetworkState, type NetworkState } from 'expo-network';
import { create } from 'zustand';

import { skinTone, type SkinTone } from '../../src/lib/emoji';
import { readLayouts, type SavedLayout } from '../../src/lib/layoutParts';
import type { AudioFormat, SavedOptions } from '../../src/lib/exportOptions';
import type { AudioLoudness, ReelFinish, ReelFraming, TimelineFormat } from '../../src/lib/types';

export type AiProvider = 'claude' | 'openrouter' | 'chatgpt';

export type Settings = {
  setUp: boolean;
  speechModel: string;
  /** The language spoken in the videos as Whisper names it, or `auto`. */
  speechLanguage: string;
  /** The user chose that language; before Dec 2026 the phone's was kept as if they had. */
  speechLanguageChosen: boolean;
  exactTiming: boolean;
  /** How many times faster pauses play instead of being cut; null cuts them. */
  pauseSpeed: number | null;
  /** Cut words stay in the transcript, struck through. */
  showCuts: boolean;
  /** The short side exports start at; null is the project's own. */
  exportResolution: number | null;
  /** The rest of what the last export of a video chose, and of the sound alone. */
  exportOptions: Omit<SavedOptions, 'resolution'>;
  exportSound: { format: AudioFormat; loudness: AudioLoudness };
  exportTimeline: TimelineFormat;
  /** A recap ends with Nuzky's card. */
  recapEndCard: boolean;
  saveToAlbum: boolean;
  /** The editor's preview plays without sound. */
  previewMuted: boolean;
  /** The speed Play plays the editor's preview at. */
  previewSpeed: number;
  /** The preview of a vertical video shows what Reels and TikTok cover of it. */
  safeZone: boolean;
  /** The model the AI edits with now, Claude's, OpenRouter's or ChatGPT's. */
  aiModel: string | null;
  /** The model and the effort picked last for each. */
  aiChoices: Partial<Record<AiProvider, { model?: string; effort?: string }>>;
  /** Whose AI the user agreed to send the transcript and the frames to. */
  aiConsent: Partial<Record<AiProvider, boolean>>;
  /** Colours picked lately, the last one first, as `#rrggbb`. */
  recentColors: string[];
  /** Places and edges of clips the user saved to use again. */
  layouts: SavedLayout[];
  /** The skin tone of the emoji that have one, as `SkinTone` counts them. */
  skinTone: SkinTone;
  /** How Home sorts the projects. */
  projectSort: 'recent' | 'name';
  /** The version of Nuzky that ran last. */
  ran: string | null;
  /** The version before the ones whose notes were not opened yet. */
  newSince: string | null;
  /** The account was offered before anything else, once. */
  signInOffered: boolean;
  /** Home no longer says to sign in on a computer too. */
  computerHintClosed: boolean;
  /** Your style no longer offers the Nuzky account. */
  styleSignInClosed: boolean;
  /** The version of the style Nuzky rewrote by itself whose card was closed. */
  styleRewrittenClosed: number;
  /** What each reel of a long video gets once made, and how a wide picture fills its 9:16 frame. */
  reelFinish: ReelFinish;
  reelFraming: ReelFraming;
};

const DEFAULTS: Settings = {
  setUp: false,
  speechModel: 'small',
  speechLanguage: 'auto',
  speechLanguageChosen: false,
  exactTiming: true,
  pauseSpeed: null,
  showCuts: true,
  exportResolution: null,
  exportOptions: {},
  exportSound: { format: 'wav', loudness: 'project' },
  exportTimeline: 'xml',
  recapEndCard: true,
  saveToAlbum: true,
  previewMuted: false,
  previewSpeed: 1,
  safeZone: false,
  aiModel: null,
  aiChoices: {},
  aiConsent: {},
  recentColors: [],
  layouts: [],
  skinTone: 0,
  projectSort: 'recent',
  ran: null,
  newSince: null,
  signInOffered: false,
  computerHintClosed: false,
  styleSignInClosed: false,
  styleRewrittenClosed: 0,
  reelFinish: { clean: true, captions: true, zooms: true },
  reelFraming: 'crop',
};

const file = () => new File(Paths.document, 'nuzky', 'settings.json');

/** The language chosen, else the one heard in each video. */
function keptLanguage({ speechLanguage, speechLanguageChosen }: Partial<Settings>) {
  const phone = Intl.DateTimeFormat().resolvedOptions().locale.slice(0, 2).toLowerCase();
  return speechLanguage && (speechLanguageChosen || speechLanguage !== phone) ? speechLanguage : 'auto';
}

function read(): Settings {
  try {
    const kept = JSON.parse(file().textSync());
    return { ...DEFAULTS, ...kept, speechLanguage: keptLanguage(kept), layouts: readLayouts(kept.layouts), skinTone: skinTone(kept.skinTone) };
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

function network(state: NetworkState) {
  const online = state.isInternetReachable ?? state.isConnected ?? true;
  return { online, cellular: online && state.type === NetworkStateType.CELLULAR };
}

/** Whether the phone is online, and whether that is over mobile data. */
export const useOnline = () => network(useNetworkState());

/** Whether a download now would use mobile data. */
export const onCellular = async () => network(await getNetworkStateAsync()).cellular;
