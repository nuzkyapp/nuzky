import { useEffect, useRef, useState, type ComponentRef } from 'react';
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
  type KeyboardTypeOptions,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import { color, field, font } from './theme';

type Prompt = { title: string; message?: string; buttons: AlertButton[]; value: string; keyboard?: KeyboardTypeOptions };
/** Every sheet has Cancel, and at most one choice in red. */
type SheetOptions = ActionSheetIOSOptions & { cancelButtonIndex: number; destructiveButtonIndex?: number };
type Open = { kind: 'sheet'; options: SheetOptions; pick: (index: number) => void } | ({ kind: 'prompt' } & Prompt) | null;

const useOpen = create<{ open: Open }>(() => ({ open: null }));

/** ActionSheetIOS on iOS; the same choices in a sheet elsewhere, answering the same indexes. */
export function showActionSheet(options: SheetOptions, pick: (index: number) => void) {
  if (Platform.OS === 'ios') ActionSheetIOS.showActionSheetWithOptions(options, pick);
  else useOpen.setState({ open: { kind: 'sheet', options, pick } });
}

/** Alert.prompt on iOS; the same question with a text field elsewhere. */
export function prompt(title: string, message: string | undefined, buttons: AlertButton[], value = '', keyboard?: KeyboardTypeOptions) {
  if (Platform.OS === 'ios') Alert.prompt(title, message, buttons, 'plain-text', value, keyboard);
  else useOpen.setState({ open: { kind: 'prompt', title, message, buttons, value, keyboard } });
}

/** Asks for a line of text, with Cancel and `label`, red for what cannot be undone, and gives it to `take` without the spaces around it. */
export function promptText(title: string, message: string | undefined, value: string, label: string, take: (text: string) => unknown, destructive = false) {
  const onPress = (typed?: string) => void take((typed ?? '').trim());
  prompt(title, message, [{ text: 'Cancel', style: 'cancel' }, { text: label, ...(destructive ? { style: 'destructive' } : { isPreferred: true }), onPress }], value);
}

type Numbers = { min: number; max: number; format: (value: number) => string };

/** A typed number with or without its unit, or NaN. */
const readNumber = (text: string) =>
  Number(/^\s*(-?(?:\d+\.?\d*|\.\d+))[^\d]*$/.exec(text.replace(',', '.').replace('\u2212', '-'))?.[1] ?? NaN);

/**
 * Asks for a number in place of the one that shows as `now`, and asks again when what is typed is none or out of range.
 * The field starts empty: iOS puts the cursor after what stands in it, so typing would add to the old number.
 */
export function promptNumber(title: string, now: string, numbers: Numbers, onSet: (value: number) => void, again = false) {
  const { min, max, format } = numbers;
  const range = `${format(min)} to ${format(max)}`;
  prompt(
    title,
    again ? `Type a number from ${range}.` : `${now} now, ${range}`,
    [
      { text: 'Cancel', style: 'cancel' },
      {
        text: 'Set',
        isPreferred: true,
        onPress: (typed?: string) => {
          if (!typed?.trim()) return;
          const value = readNumber(typed);
          if (value >= min && value <= max) onSet(value);
          else promptNumber(title, now, numbers, onSet, true);
        },
      },
    ],
    '',
    min >= 0 ? 'decimal-pad' : Platform.OS === 'ios' ? 'numbers-and-punctuation' : 'numeric',
  );
}

/** Android opens no keyboard for a field of a modal whose window has no focus yet, which comes shortly after it shows. */
const WINDOW_FOCUS_MS = 100;

/** Where the sheets of `showActionSheet` and `prompt` appear off iOS; the root layout holds one. */
export function ActionSheetHost() {
  const open = useOpen((s) => s.open);
  const insets = useSafeAreaInsets();
  const [text, setText] = useState('');
  const input = useRef<ComponentRef<typeof TextInput>>(null);
  const windowShown = useRef(false);
  if (!open) windowShown.current = false;
  useEffect(() => setText(open?.kind === 'prompt' ? open.value : ''), [open]);
  if (Platform.OS === 'ios' || !open) return null;

  const close = () => useOpen.setState({ open: null });
  const choose = (index: number | undefined) => {
    close();
    if (open.kind === 'sheet' && index !== undefined) open.pick(index);
  };
  const cancel = () => {
    if (open.kind === 'sheet') return choose(open.options.cancelButtonIndex);
    close();
    open.buttons.find((b) => b.style === 'cancel')?.onPress?.();
  };

  const focusOnceShown = () => {
    windowShown.current = true;
    setTimeout(() => input.current?.focus(), WINDOW_FOCUS_MS);
  };

  return (
    <Modal transparent statusBarTranslucent navigationBarTranslucent animationType="fade" onShow={focusOnceShown} onRequestClose={cancel}>
      <Pressable accessibilityLabel="Close" style={styles.backdrop} onPress={cancel} />
      {open.kind === 'sheet' ? (
        <View style={[styles.sheet, { paddingBottom: insets.bottom + 8 }]}>
          {!!open.options.title && <Text style={styles.title}>{open.options.title}</Text>}
          {!!open.options.message && <Text style={[styles.title, styles.detail]}>{open.options.message}</Text>}
          <ScrollView style={styles.list}>
            {open.options.options.map((label, i) => {
              const off = open.options.disabledButtonIndices?.includes(i);
              return i === open.options.cancelButtonIndex ? null : (
                <Pressable
                  key={i}
                  accessibilityRole="button"
                  accessibilityState={{ disabled: off }}
                  disabled={off}
                  onPress={() => choose(i)}
                  style={[styles.option, off && styles.off]}>
                  <Text style={[styles.label, i === open.options.destructiveButtonIndex && { color: color.danger }]}>{label}</Text>
                </Pressable>
              );
            })}
          </ScrollView>
          <Pressable accessibilityRole="button" onPress={cancel} style={styles.option}>
            <Text style={[styles.label, styles.cancel]}>{open.options.options[open.options.cancelButtonIndex]}</Text>
          </Pressable>
        </View>
      ) : (
        <View style={styles.dialog}>
          <Text style={styles.question}>{open.title}</Text>
          {!!open.message && <Text style={styles.message}>{open.message}</Text>}
          <TextInput
            ref={input}
            autoFocus={windowShown.current}
            multiline
            keyboardType={open.keyboard}
            value={text}
            onChangeText={setText}
            style={styles.input}
            selectionColor={color.accent}
          />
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
  detail: { fontFamily: font.regular, marginTop: -8, paddingTop: 0 },
  option: { minHeight: 52, justifyContent: 'center', paddingHorizontal: 20 },
  off: { opacity: 0.4 },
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
    ...field.box,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 16,
    paddingHorizontal: 12,
    paddingVertical: 10,
    maxHeight: 160,
  },
  buttons: { flexDirection: 'row', justifyContent: 'flex-end', gap: 24, paddingTop: 4 },
  button: { color: color.accent, fontFamily: font.semibold, fontSize: 15 },
});
