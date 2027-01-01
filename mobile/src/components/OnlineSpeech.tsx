import { CircleAlert, X } from 'lucide-react-native';
import { Linking, Pressable, StyleSheet, Text, View } from 'react-native';

import { againLabel, isOld, isOnline, offerText, offerTitle, priceLine } from '../../../src/lib/onlineWords';
import type { OnlineSpeech } from '../../../src/lib/types';
import { fail, latestJob, useEngine } from '../engine';
import { chooseElevenLabs, notNow } from '../onlineSpeech';
import { useSettings } from '../settings';
import { useSpeechFailure } from '../speech';
import { color, font } from '../theme';
import type { Job } from '../types';
import { Button } from '../ui';

/** What ElevenLabs charges for the transcript that starts beside it. Words that are from this phone can be recognised anew
 * with `again`. */
export function OnlinePrice({ look, again, job }: { look: OnlineSpeech | null; again?: () => void; job?: Job | null }) {
  if (!look?.on || isOnline(job?.phase)) return null;
  if (again && !job && isOld(look))
    return (
      <View style={styles.old}>
        <Text style={styles.price}>These words are from this phone.</Text>
        <Button kind="raised" height={44} label={againLabel(look)} onPress={again} />
      </View>
    );
  const line = priceLine(look);
  return <Text style={styles.price}>ElevenLabs: {line[0].toLowerCase() + line.slice(1)}</Text>;
}

const HELP: [code: string, label: string, url: string][] = [
  ['KEY_NOT_ALLOWED', 'Open keys', 'https://elevenlabs.io/app/settings/api-keys'],
  ['ELEVENLABS_KEY', 'Open keys', 'https://elevenlabs.io/app/settings/api-keys'],
  ['OUT_OF_CREDITS', 'Add credits', 'https://elevenlabs.io/app/subscription'],
];

/** Why the last recognition of the `kind` failed, with the page at ElevenLabs that helps when it is about the account. */
export function SpeechFailure({ kind }: { kind: 'captions' | 'transcribe' }) {
  const why = useSpeechFailure(kind);
  const error = useEngine((s) => latestJob(kind)(s)?.error);
  const help = HELP.find(([code]) => error?.includes(code));
  if (!why) return null;
  return (
    <View accessibilityRole="alert" style={styles.failure}>
      <CircleAlert size={16} color={color.danger} style={styles.icon} />
      <Text style={styles.why}>{why}</Text>
      {help && (
        <Pressable accessibilityRole="link" hitSlop={14} onPress={() => Linking.openURL(help[2]).catch(fail)}>
          <Text style={styles.link}>{help[1]}</Text>
        </Pressable>
      )}
    </View>
  );
}

/** Offers ElevenLabs where this phone gets many words wrong, until it is used or Not now is chosen. `again` recognises anew
 * what was already recognised here, and `remakes` the captions then. */
export function OnlineOffer({ look, again, remakes = false, clipIds = null }: { look: OnlineSpeech | null; again: () => void; remakes?: boolean; clipIds?: string[] | null }) {
  const closed = useSettings((s) => s.onlineOffersClosed);
  const short = look?.short;
  if (!short || look.on || closed.includes(short.language)) return null;
  return (
    <View style={styles.card}>
      <View style={styles.head}>
        <Text accessibilityRole="header" style={styles.title}>
          {offerTitle(short, 'phone')}
        </Text>
        <Pressable accessibilityRole="button" accessibilityLabel="Not now" hitSlop={14} onPress={() => notNow(short.language)}>
          <X size={18} color={color.muted} />
        </Pressable>
      </View>
      <Text style={styles.text}>{offerText(short, 'phone')}</Text>
      <Button kind="raised" height={44} label={short.made ? (look.agreed ? againLabel(look) : 'Transcribe with ElevenLabs…') : look.agreed ? 'Use ElevenLabs' : 'Use ElevenLabs…'} onPress={() => chooseElevenLabs(short.made ? again : null, remakes, clipIds)} />
    </View>
  );
}

const styles = StyleSheet.create({
  old: { gap: 8 },
  price: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, fontVariant: ['tabular-nums'], paddingHorizontal: 2 },
  failure: { flexDirection: 'row', alignItems: 'flex-start', gap: 8 },
  icon: { marginTop: 1 },
  why: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 13, lineHeight: 18 },
  card: { backgroundColor: color.well, borderRadius: 14, padding: 14, gap: 8 },
  head: { flexDirection: 'row', alignItems: 'flex-start', gap: 12 },
  title: { flex: 1, color: color.fg, fontFamily: font.semibold, fontSize: 15, lineHeight: 20 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
