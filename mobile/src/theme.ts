import { Platform, StyleSheet } from 'react-native';

import { clock, formatLength, formatTime } from '../../src/lib/time';

export const color = {
  bg: '#060607',
  stage: '#000000',
  panel: '#18181b',
  well: '#111113',
  raised: '#2c2c30',
  fg: '#f2f2f5',
  muted: '#a1a1a9',
  subtle: '#6e6e75',
  accent: '#2997ff',
  accentStrong: '#0071e3',
  /** Under what is chosen, and the line around it. */
  accentTint: '#2997ff2e',
  accentEdge: '#2997ff80',
  ok: '#30d158',
  danger: '#ff453a',
  warn: '#ff9f0a',
  hairline: '#ffffff14',
  rim: '#ffffff24',
  playhead: '#ff5837',
  video: '#17243c',
  image: '#43468e',
  sound: '#12302a',
  soundFg: '#d6efe3',
  soundIcon: '#8fd9b4',
  soundBars: '#4cc38ae6',
  text: '#2b3448',
  textOn: '#36445f',
  textFg: '#dce2ee',
  textIcon: '#a9b4ca',
  captions: '#4b3a80',
  captionsQuiet: '#4b3a808c',
  shape: '#1d6670',
  adjustment: '#7a3566',
  graphic: '#8a2e2a',
};

export const font = {
  regular: 'Inter_400Regular',
  medium: 'Inter_500Medium',
  semibold: 'Inter_600SemiBold',
  bold: 'Inter_700Bold',
  mono: 'GeistMono_400Regular',
  monoMedium: 'GeistMono_500Medium',
  monoSemibold: 'GeistMono_600SemiBold',
};

/** A chip among several, and the one that is chosen, as the desktop's `Chip`. */
export const choice = StyleSheet.create({
  chip: { backgroundColor: '#ffffff0f', borderWidth: 1, borderColor: 'transparent' },
  on: { backgroundColor: color.accentTint, borderColor: color.accentEdge },
  label: { color: color.muted },
  labelOn: { color: color.fg },
});

/** What a text is typed into. */
export const field = StyleSheet.create({
  box: { borderRadius: 12, borderWidth: 1, borderColor: '#ffffff14', backgroundColor: '#ffffff0e' },
});

export const liquidGlass = Platform.OS === 'ios' && parseInt(String(Platform.Version), 10) >= 26;

/** How far text in a place of a fixed height grows with the system's text size: bars, tabs, chips and the timeline. Text
 * elsewhere grows as far as the system asks. */
export const FIXED_TEXT = 1.2;

/** How far a screen's title and the names in tiles grow, which have only the width of the screen or of their tile. From
 * this size on a row's value stands under its label. */
export const LARGE_TEXT = 1.6;

/** What the phone calls the place exports are saved to. */
export const gallery = Platform.OS === 'android' ? 'Gallery' : 'Photos';

export const type = StyleSheet.create({
  muted: { fontFamily: font.regular, fontSize: 13, color: color.muted },
  timecode: { fontFamily: font.monoSemibold, fontSize: 13, color: color.fg },
  ruler: { fontFamily: font.monoMedium, fontSize: 10, color: color.muted },
  measure: { fontFamily: font.mono, fontSize: 12, color: color.muted },
});

/** A length or a moment as people read it, rounded as on the desktop and in what the AI changed; with `tenths` to a tenth. */
export const time = (us: number, tenths = false) => (tenths ? clock(us) : formatLength(us));

/** Half a millisecond on: a changed speed leaves a length some microseconds short of a whole second. */
export const timecode = (us: number, fraction = true) => formatTime(us + 500, fraction);
