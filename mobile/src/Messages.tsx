import { CircleAlert, Info, X } from 'lucide-react-native';
import { useEffect } from 'react';
import { Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { FullWindowOverlay } from 'react-native-screens';

import { useEngine } from './engine';
import { color, font } from './theme';

const SHOWN_MS = 5000;

/** Tells the user what happened or why something cannot happen now, over any screen or sheet. */
export const say = (text: string) => useEngine.setState({ info: text });

/** The app's messages, over every screen and sheet: they go by themselves unless they tell of a state that lasts. */
export function MessageHost() {
  const insets = useSafeAreaInsets();
  const error = useEngine((s) => s.error);
  const info = useEngine((s) => s.info);
  const lasting = useEngine((s) => s.saveFailed || (!!s.error && s.error === s.previewError));
  useEffect(() => {
    if (!error || lasting) return;
    const timer = setTimeout(() => useEngine.setState((s) => (s.error === error ? { error: null } : {})), SHOWN_MS);
    return () => clearTimeout(timer);
  }, [error, lasting]);
  useEffect(() => {
    if (!info) return;
    const timer = setTimeout(() => useEngine.setState((s) => (s.info === info ? { info: null } : {})), SHOWN_MS);
    return () => clearTimeout(timer);
  }, [info]);
  if (!error && !info) return null;
  const messages = (
    <View pointerEvents="box-none" style={[styles.host, { top: insets.top + 50, left: insets.left + 16, right: insets.right + 16 }]}>
      {error && <Message key={error} text={error} failed onClose={() => useEngine.setState({ error: null })} />}
      {info && <Message key={info} text={info} onClose={() => useEngine.setState({ info: null })} />}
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

function Message({ text, failed, onClose }: { text: string; failed?: boolean; onClose: () => void }) {
  const Icon = failed ? CircleAlert : Info;
  return (
    <Pressable
      accessibilityRole="alert"
      accessibilityLiveRegion="polite"
      accessibilityHint="Dismisses the message"
      onPress={onClose}
      style={styles.message}>
      <Icon size={18} color={failed ? color.danger : color.accent} />
      <Text style={styles.text}>{text}</Text>
      <X size={16} color={color.muted} />
    </Pressable>
  );
}

const styles = StyleSheet.create({
  host: { position: 'absolute', alignItems: 'center', gap: 8 },
  message: {
    maxWidth: 440,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
    padding: 12,
    borderRadius: 12,
    borderWidth: 1,
    borderColor: color.rim,
    backgroundColor: color.raised,
  },
  text: { flexShrink: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
