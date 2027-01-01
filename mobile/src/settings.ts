import { File, Paths } from 'expo-file-system';
import { NetworkStateType, getNetworkStateAsync, useNetworkState, type NetworkState } from 'expo-network';
import { create } from 'zustand';

import { skinTone, type SkinTone } from '../../src/lib/emoji';
import { readLayouts, type SavedLayout } from '../../src/lib/layoutParts';
import type { AudioFormat, SavedOptions } from '../../src/lib/exportOptions';
import type { AudioLoudness, ReelFinish, ReelFraming, TimelineFormat } from '../../src/lib/types';

export type AiProvider = 'claude' | 'openrouter' | 'chatgpt';

/** What the intro keeps over a restart; where it stands is read from the project. */
export type KeptIntro = {
  /** The file of the project it runs on; null while a video is being picked. */
  project: string | null;
  skipped: boolean;
  /** The pauses that stay in the video, as `PauseGhost` names them. */
  kept: string[];
  /** The person went on from the pauses, so the kept ones do not hold the intro up. */
  settled: boolean;
  /** The person went on without waiting for the captions. */
  later: boolean;
  /** The caption style tapped before the words were there. */
  style: string | null;
  /** Its screen was open last, so the next start goes back to it. */
  open: boolean;
  /** It ended; only the kept pauses still count. */
  done: boolean;
};

/** The steps of the setup after the first launch, in their order. */
export const WELCOME_STEPS = ['cut', 'account', 'ai', 'fingers', 'improve', 'done'] as const;
export type WelcomeStep = (typeof WELCOME_STEPS)[number];

export type Settings = {
  /** Nuzky was set up on this phone, now or before the setup became the welcome. */
  setUp: boolean;
  /** Where the welcome goes on; `over` once it was finished or skipped, and then it never opens by itself. */
  welcome: WelcomeStep | 'over';
  /** The team whose projects the home screen shows; null shows the personal ones, as does a team one is not in. */
  shownTeam: string | null;
  /** The teams the user was told they are in. */
  knownTeams: string[];
  /** The gestures of the timeline were tried in it. */
  gesturesTried: boolean;
  /** The user edits alone, also with an AI connected, until they pick one again. */
  justMe: boolean;
  speechModel: string;
  /** The user picked the captions model; until then it follows what suits this phone and the language. */
  speechModelChosen: boolean;
  /** The user was told that the captions model Fast is gone, or never had it. */
  fastGone: boolean;
  /** The language spoken in the videos as Whisper names it, or `auto`. */
  speechLanguage: string;
  /** The user chose that language; before Dec 2026 the phone's was kept as if they had. */
  speechLanguageChosen: boolean;
  exactTiming: boolean;
  /** The languages in which the offer to transcribe with ElevenLabs was closed. */
  onlineOffersClosed: string[];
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
  /** The editor's preview plays on from the start when the video ends. */
  previewLoop: boolean;
  /** The preview of a vertical video shows what Reels and TikTok cover of it. */
  safeZone: boolean;
  /** The intro that runs or was skipped, null without one. */
  intro: KeptIntro | null;
  /** New projects draw the pauses worth cutting and an empty lane for a song. */
  drawNextMove: boolean;
  /** The files of the projects that draw them while the setting is on, the newest last. */
  drawNextMoveIn: string[];
  /** The model the AI edits with now, Claude's, OpenRouter's or ChatGPT's. */
  aiModel: string | null;
  /** The model and the effort picked last for each. */
  aiChoices: Partial<Record<AiProvider, { model?: string; effort?: string }>>;
  /** Whose AI the user agreed to send the transcript and the frames to. */
  aiConsent: Partial<Record<AiProvider, boolean>>;
  /** Who made the last sound, to be chosen first again. */
  soundMaker: 'openrouter' | 'elevenlabs' | null;
  /** The voice text was read aloud with last, by its id. */
  readVoice: string | null;
  /** The languages chosen for a voice or a dub, the last one first. */
  languages: string[];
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
  welcome: 'cut',
  shownTeam: null,
  knownTeams: [],
  gesturesTried: false,
  justMe: false,
  speechModel: 'small',
  speechModelChosen: false,
  fastGone: false,
  speechLanguage: 'auto',
  speechLanguageChosen: false,
  exactTiming: true,
  onlineOffersClosed: [],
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
  previewLoop: false,
  safeZone: false,
  intro: null,
  drawNextMove: false,
  drawNextMoveIn: [],
  aiModel: null,
  aiChoices: {},
  aiConsent: {},
  soundMaker: null,
  readVoice: null,
  languages: [],
  recentColors: [],
  layouts: [],
  skinTone: 0,
  projectSort: 'recent',
  ran: null,
  newSince: null,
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
    const speechModelChosen = kept.speechModelChosen ?? (kept.speechModel ?? DEFAULTS.speechModel) !== DEFAULTS.speechModel;
    return { ...DEFAULTS, ...kept, speechModelChosen, speechLanguage: keptLanguage(kept), layouts: readLayouts(kept.layouts), skinTone: skinTone(kept.skinTone) };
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

const DRAWN_KEPT = 200;

/** The project at `path` draws its next move from now on, if new projects do. */
export function drawNextMoveIn(path: string) {
  const { drawNextMove, drawNextMoveIn: kept } = useSettings.getState();
  const name = path.split('/').pop();
  if (drawNextMove && name) setSettings({ drawNextMoveIn: [...kept.filter((other) => other !== name), name].slice(-DRAWN_KEPT) });
}

function network(state: NetworkState) {
  const online = state.isInternetReachable ?? state.isConnected ?? true;
  return { online, cellular: online && state.type === NetworkStateType.CELLULAR };
}

/** Whether the phone is online, and whether that is over mobile data. */
export const useOnline = () => network(useNetworkState());

/** Whether a download now would use mobile data. */
export const onCellular = async () => network(await getNetworkStateAsync()).cellular;
