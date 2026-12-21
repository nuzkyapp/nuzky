import { useEffect } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { NAMES, loadChats, openChat, useAi } from '../../ai';
import { useEngine } from '../../engine';
import { hourCycle } from '../../phone';
import { color, font } from '../../theme';
import { useBack } from '../../useBack';

/** "Today 10:42", "Yesterday 21:47", "28 Sep 18:02". */
export function dayAndTime(ms: number) {
  const at = new Date(ms);
  const day = (back: number) => new Date(Date.now() - back * 86_400_000).toDateString();
  const date = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short' }).format(at);
  const name = at.toDateString() === day(0) ? 'Today' : at.toDateString() === day(1) ? 'Yesterday' : date;
  return `${name} ${new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit', hourCycle: hourCycle() }).format(at)}`;
}

/** The chats the project keeps, newest first, in the conversation's place: one opens to read and to go on with. */
export function Chats({ onBack }: { onBack: () => void }) {
  const chats = useAi((s) => s.chats);
  const current = useAi((s) => s.chat);
  const left = useEngine((s) => Object.values(s.jobs).some((job) => job.id.startsWith('agent:') && !job.done));
  useBack(() => {
    onBack();
    return true;
  });
  useEffect(() => void loadChats(), []);
  if (!chats) return <ActivityIndicator color={color.muted} style={styles.loading} />;
  return (
    <ScrollView style={styles.flex} contentContainerStyle={styles.list}>
      {left && <Text style={styles.note}>Opening another chat stops what the AI is still doing.</Text>}
      {chats.map((chat) => {
        const open = chat.id === current;
        return (
          <Pressable
            key={chat.id}
            accessibilityRole="button"
            accessibilityState={{ selected: open }}
            onPress={() => (open ? onBack() : openChat(chat.id).then(onBack))}
            style={({ pressed }) => [styles.row, pressed && styles.pressed]}>
            <Text numberOfLines={1} style={styles.title}>
              {chat.title || 'Untitled chat'}
            </Text>
            <View style={styles.line}>
              <Text style={styles.detail}>
                {NAMES[chat.agent] ?? 'AI'} · {dayAndTime(chat.updatedMs)}
              </Text>
              {open && <Text style={styles.open}>Open now</Text>}
            </View>
          </Pressable>
        );
      })}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  flex: { flex: 1 },
  loading: { marginTop: 24 },
  list: { paddingHorizontal: 16, paddingBottom: 16 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4, paddingBottom: 6 },
  row: { minHeight: 56, justifyContent: 'center', gap: 3, paddingHorizontal: 4, borderBottomWidth: 1, borderBottomColor: color.hairline },
  pressed: { opacity: 0.6 },
  title: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  line: { flexDirection: 'row', justifyContent: 'space-between' },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  open: { color: color.accent, fontFamily: font.medium, fontSize: 12 },
});
