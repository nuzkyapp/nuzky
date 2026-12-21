import { CircleAlert, Info, X } from 'lucide-react-native';
import { useEffect } from 'react';
import { Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { FullWindowOverlay } from 'react-native-screens';

import { useEngine, type Offer } from './engine';
import { color, font } from './theme';

const SHOWN_MS = 5000;
/** With something to press, long enough to read it and decide. */
const OFFERED_MS = 10_000;

/** Tells the user what happened or why something cannot happen now, over any screen or sheet, with what can be done
 * about it, such as Undo. */
export const say = (text: string, offer: Offer | null = null) => useEngine.setState({ info: text, offer, infoStays: false });

const forget = () => useEngine.setState({ info: null, offer: null, infoStays: false });

/** The app's messages, over every screen and sheet: they go by themselves unless they tell of a state that lasts. */
export function MessageHost() {
  const insets = useSafeAreaInsets();
  const error = useEngine((s) => s.error);
  const info = useEngine((s) => s.info);
  const offer = useEngine((s) => s.offer);
  const stays = useEngine((s) => s.infoStays);
  const lasting = useEngine((s) => s.saveFailed || (!!s.error && s.error === s.previewError));
  useEffect(() => {
    if (!error || lasting) return;
    const timer = setTimeout(() => useEngine.setState((s) => (s.error === error ? { error: null } : {})), SHOWN_MS);
    return () => clearTimeout(timer);
  }, [error, lasting]);
  useEffect(() => {
    if (!info || stays) return;
    const timer = setTimeout(forget, offer ? OFFERED_MS : SHOWN_MS);
    return () => clearTimeout(timer);
  }, [info, offer, stays]);
  if (!error && !info) return null;
  const messages = (
    <View pointerEvents="box-none" style={[styles.host, { top: insets.top + 50, left: insets.left + 16, right: insets.right + 16 }]}>
      {error && <Message key={error} text={error} failed onClose={() => useEngine.setState({ error: null })} />}
      {info && <Message key={info} text={info} offer={offer} onClose={forget} />}
    </View>
  );
  if (Platform.OS !== 'ios') return messages;
  return (
    <FullWindowOverlay unstable_accessibilityContainerViewIsModal={false}>
      <View pointerEvents="box-none" style={StyleSheet.absoluteFill}>
        {messages}
      </View>
    </FullWindowOverlay>
  );
}

function Message({ text, failed, offer, onClose }: { text: string; failed?: boolean; offer?: Offer | null; onClose: () => void }) {
  const Icon = failed ? CircleAlert : Info;
  return (
    <View style={styles.message}>
      <Pressable
        accessibilityRole="alert"
        accessibilityLiveRegion="polite"
        accessibilityHint="Dismisses the message"
        onPress={onClose}
        style={styles.body}>
        <Icon size={18} color={failed ? color.danger : color.accent} />
        <Text style={styles.text}>{text}</Text>
        {!offer && <X size={16} color={color.muted} />}
      </Pressable>
      {offer && (
        <Pressable
          accessibilityRole="button"
          onPress={() => {
            onClose();
            offer.run();
          }}
          style={styles.offer}>
          <Text style={styles.offerLabel}>{offer.label}</Text>
        </Pressable>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  host: { position: 'absolute', alignItems: 'center', gap: 8 },
  message: {
    maxWidth: 440,
    flexDirection: 'row',
    alignItems: 'center',
    borderRadius: 12,
    borderWidth: 1,
    borderColor: color.rim,
    backgroundColor: color.raised,
  },
  body: { flexShrink: 1, flexDirection: 'row', alignItems: 'center', gap: 10, padding: 12 },
  text: { flexShrink: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  offer: { minHeight: 44, justifyContent: 'center', paddingHorizontal: 14 },
  offerLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
});
