import { Platform, StyleSheet } from 'react-native';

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
  ok: '#30d158',
  danger: '#ff453a',
  warn: '#ff9f0a',
  hairline: '#ffffff14',
  rim: '#ffffff24',
  video: '#245891',
  image: '#43468e',
  sound: '#17603c',
  text: '#865316',
  captions: '#5a3f9a',
};

export const font = {
  regular: 'Inter_400Regular',
  medium: 'Inter_500Medium',
  semibold: 'Inter_600SemiBold',
  bold: 'Inter_700Bold',
  extrabold: 'Inter_800ExtraBold',
  mono: 'JetBrainsMono_400Regular',
  monoMedium: 'JetBrainsMono_500Medium',
  monoSemibold: 'JetBrainsMono_600SemiBold',
};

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
  sheetTitle: { fontFamily: font.semibold, fontSize: 17, color: color.fg },
  panelTitle: { fontFamily: font.semibold, fontSize: 15, color: color.fg },
  body: { fontFamily: font.regular, fontSize: 13, color: color.fg },
  muted: { fontFamily: font.regular, fontSize: 13, color: color.muted },
  label: { fontFamily: font.medium, fontSize: 11, color: color.muted },
  timecode: { fontFamily: font.monoSemibold, fontSize: 13, color: color.fg },
  ruler: { fontFamily: font.monoMedium, fontSize: 10, color: color.muted },
  measure: { fontFamily: font.mono, fontSize: 12, color: color.muted },
});

/** Seconds of `us`, half a millisecond on: a changed speed leaves a length some microseconds short of a whole second. */
const secondsOf = (us: number) => (Math.max(0, us) + 500) / 1e6;

export function time(us: number, tenths = false): string {
  const total = secondsOf(us);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(Math.floor(total % 60)).padStart(2, '0');
  const base = h > 0 ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
  return tenths ? `${base}.${Math.floor((total % 1) * 10)}` : base;
}

export function timecode(us: number, fraction = true): string {
  const total = secondsOf(us);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = Math.floor(total % 60);
  const base = `${h > 0 ? `${h}:` : ''}${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return fraction ? `${base}.${String(Math.floor((total * 100) % 100)).padStart(2, '0')}` : base;
}
