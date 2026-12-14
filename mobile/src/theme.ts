import { Platform, StyleSheet } from 'react-native';

export const color = {
  bg: '#060607',
  panel: '#18181b',
  well: '#111113',
  raised: '#2c2c30',
  fg: '#f2f2f5',
  muted: '#a1a1a9',
  accent: '#2997ff',
  accentStrong: '#0071e3',
  ok: '#30d158',
  danger: '#ff453a',
  warn: '#ff9f0a',
  hairline: '#ffffff14',
  video: '#245891',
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
};

export const liquidGlass = Platform.OS === 'ios' && parseInt(String(Platform.Version), 10) >= 26;

/** What the phone calls the place exports are saved to. */
export const gallery = Platform.OS === 'android' ? 'Gallery' : 'Photos';

export const type = StyleSheet.create({
  sheetTitle: { fontFamily: font.semibold, fontSize: 17, color: color.fg },
  panelTitle: { fontFamily: font.semibold, fontSize: 15, color: color.fg },
  body: { fontFamily: font.regular, fontSize: 13, color: color.fg },
  muted: { fontFamily: font.regular, fontSize: 13, color: color.muted },
  label: { fontFamily: font.medium, fontSize: 11, color: color.muted },
});

export function time(us: number, tenths = false): string {
  const total = Math.max(0, us) / 1e6;
  const minutes = Math.floor(total / 60);
  const seconds = total - minutes * 60;
  const whole = Math.floor(seconds).toString().padStart(2, '0');
  return tenths ? `${minutes}:${whole}.${Math.floor((seconds % 1) * 10)}` : `${minutes}:${whole}`;
}
