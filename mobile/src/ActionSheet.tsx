import { useEffect, useState } from 'react';
import {
  ActionSheetIOS,
  Alert,
  Modal,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
  Platform,
  type ActionSheetIOSOptions,
  type AlertButton,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import { color, font } from './theme';

type Prompt = { title: string; message?: string; buttons: AlertButton[]; value: string };
type Open =
  | { kind: 'sheet'; options: ActionSheetIOSOptions; pick: (index: number) => void }
  | ({ kind: 'prompt' } & Prompt)
  | null;

const useOpen = create<{ open: Open }>(() => ({ open: null }));

/** ActionSheetIOS on iOS; the same choices in a sheet elsewhere, answering the same indexes. */
export function showActionSheet(options: ActionSheetIOSOptions, pick: (index: number) => void) {
  if (Platform.OS === 'ios') ActionSheetIOS.showActionSheetWithOptions(options, pick);
  else useOpen.setState({ open: { kind: 'sheet', options, pick } });
}

/** Alert.prompt on iOS; the same question with a text field elsewhere. */
export function prompt(title: string, message: string | undefined, buttons: AlertButton[], value = '') {
  if (Platform.OS === 'ios') Alert.prompt(title, message, buttons, 'plain-text', value);
  else useOpen.setState({ open: { kind: 'prompt', title, message, buttons, value } });
}

/** Where the sheets of `showActionSheet` and `prompt` appear off iOS; the root layout holds one. */
export function ActionSheetHost() {
  const open = useOpen((s) => s.open);
  const insets = useSafeAreaInsets();
  const [text, setText] = useState('');
  useEffect(() => setText(open?.kind === 'prompt' ? open.value : ''), [open]);
  if (Platform.OS === 'ios' || !open) return null;

  const close = () => useOpen.setState({ open: null });
  const choose = (index: number | undefined) => {
    close();
    if (open.kind === 'sheet' && index !== undefined) open.pick(index);
  };
  const cancel = () => {
    if (open.kind === 'sheet') return choose(open.options.cancelButtonIndex ?? open.options.options.length);
    close();
    open.buttons.find((b) => b.style === 'cancel')?.onPress?.();
  };

  return (
    <Modal transparent statusBarTranslucent navigationBarTranslucent animationType="fade" onRequestClose={cancel}>
      <Pressable accessibilityLabel="Close" style={styles.backdrop} onPress={cancel} />
      {open.kind === 'sheet' ? (
        <View style={[styles.sheet, { paddingBottom: insets.bottom + 8 }]}>
          {!!open.options.title && <Text style={styles.title}>{open.options.title}</Text>}
          <ScrollView style={styles.list}>
            {open.options.options.map((label, i) =>
              i === open.options.cancelButtonIndex ? null : (
                <Pressable key={i} accessibilityRole="button" onPress={() => choose(i)} style={styles.option}>
                  <Text style={[styles.label, destructive(open.options, i) && { color: color.danger }]}>{label}</Text>
                </Pressable>
              ),
            )}
          </ScrollView>
          {open.options.cancelButtonIndex !== undefined && (
            <Pressable accessibilityRole="button" onPress={cancel} style={styles.option}>
              <Text style={[styles.label, styles.cancel]}>{open.options.options[open.options.cancelButtonIndex]}</Text>
            </Pressable>
          )}
        </View>
      ) : (
        <View style={styles.dialog}>
          <Text style={styles.question}>{open.title}</Text>
          {!!open.message && <Text style={styles.message}>{open.message}</Text>}
          <TextInput autoFocus multiline value={text} onChangeText={setText} style={styles.input} selectionColor={color.accent} />
          <View style={styles.buttons}>
            {open.buttons.map((button) => (
              <Pressable
                key={button.text}
                accessibilityRole="button"
                onPress={() => {
                  close();
                  button.onPress?.(text as never);
                }}
                hitSlop={8}>
                <Text style={[styles.button, button.style === 'destructive' && { color: color.danger }]}>{button.text}</Text>
              </Pressable>
            ))}
          </View>
        </View>
      )}
    </Modal>
  );
}

const destructive = (options: ActionSheetIOSOptions, i: number) =>
  Array.isArray(options.destructiveButtonIndex) ? options.destructiveButtonIndex.includes(i) : options.destructiveButtonIndex === i;

const styles = StyleSheet.create({
  backdrop: { position: 'absolute', top: 0, left: 0, right: 0, bottom: 0, backgroundColor: '#00000099' },
  sheet: {
    position: 'absolute',
    left: 0,
    right: 0,
    bottom: 0,
    maxHeight: '70%',
    backgroundColor: color.panel,
    borderTopLeftRadius: 20,
    borderTopRightRadius: 20,
    paddingTop: 8,
  },
  list: { flexGrow: 0 },
  title: { color: color.muted, fontFamily: font.medium, fontSize: 13, paddingHorizontal: 20, paddingVertical: 12 },
  option: { minHeight: 52, justifyContent: 'center', paddingHorizontal: 20 },
  label: { color: color.fg, fontFamily: font.regular, fontSize: 16 },
  cancel: { color: color.muted },
  dialog: {
    position: 'absolute',
    left: 24,
    right: 24,
    top: '25%',
    backgroundColor: color.panel,
    borderRadius: 20,
    padding: 20,
    gap: 12,
  },
  question: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  message: { color: color.muted, fontFamily: font.regular, fontSize: 14 },
  input: {
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 16,
    backgroundColor: color.well,
    borderRadius: 10,
    paddingHorizontal: 12,
    paddingVertical: 10,
    maxHeight: 160,
  },
  buttons: { flexDirection: 'row', justifyContent: 'flex-end', gap: 24, paddingTop: 4 },
  button: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
});
