import { useRef, useState } from 'react';
import {
  KeyboardAvoidingView,
  Modal,
  PanResponder,
  Platform,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
  useWindowDimensions,
  type ModalProps,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import { readHex, toHex, toHsv, type Hsv } from './colors';
import { useLayout, useSides } from './layout';
import { MessageHost } from './Messages';
import { setSettings, useSettings } from './settings';
import { color, field, font } from './theme';
import { SheetHeader } from './ui';

type Ask = {
  title: string;
  value: string;
  /** Each colour while the finger moves. */
  onMove?: (value: string) => void;
  /** The colour to keep, once per touch, all with the same `key`, so a visit to the picker is one undo step. */
  onDone: (value: string, key: string) => void;
};

const RECENT = 8;
/** Without these a modal turns a window that lies down upright. */
const TURNED: ModalProps['supportedOrientations'] = ['portrait', 'landscape'];
const EDITOR_PANEL_WIDTH = 320;
const HUES = 'linear-gradient(to right, #ff0000, #ffff00, #00ff00, #00ffff, #0000ff, #ff00ff, #ff0000)';

const useAsk = create<{ ask: Ask | null }>(() => ({ ask: null }));

export const pickColor = (ask: Ask) => useAsk.setState({ ask });

let visits = 0;

/** Where `pickColor` shows; the root layout holds one. */
export function ColorPickerHost() {
  const ask = useAsk((s) => s.ask);
  return ask && <Picker ask={ask} />;
}

const clamp = (v: number) => Math.min(1, Math.max(0, v));

function Picker({ ask }: { ask: Ask }) {
  const insets = useSafeAreaInsets();
  const { left, right } = useSides();
  const layout = useLayout();
  const { width, height } = useWindowDimensions();
  const sideways = layout === 'phone' && width > height;
  const [openedSideways] = useState(sideways);
  const recent = useSettings((s) => s.recentColors);
  const [hsv, setHsv] = useState(() => toHsv(ask.value));
  const [typed, setTyped] = useState<string | null>(null);
  const kept = useRef(ask.value.toLowerCase());
  const key = useRef(`color:${++visits}`);
  const hex = toHex(hsv);

  const move = (next: Hsv) => {
    setHsv(next);
    ask.onMove?.(toHex(next));
  };
  const keep = (value: string) => {
    if (value === kept.current) return;
    kept.current = value;
    ask.onDone(value, key.current);
  };
  const choose = (value: string) => {
    setHsv(toHsv(value));
    keep(value);
  };
  const close = () => {
    if (kept.current !== ask.value.toLowerCase())
      setSettings({ recentColors: [kept.current, ...recent.filter((c) => c !== kept.current)].slice(0, RECENT) });
    useAsk.setState({ ask: null });
  };

  return (
    <Modal
      transparent
      statusBarTranslucent
      navigationBarTranslucent
      supportedOrientations={layout !== 'phone' || openedSideways ? TURNED : ['portrait']}
      animationType="slide"
      onRequestClose={close}>
      <Pressable accessibilityLabel="Close" style={StyleSheet.absoluteFill} onPress={close} />
      <KeyboardAvoidingView behavior={Platform.OS === 'ios' ? 'padding' : 'height'} style={styles.bottom} pointerEvents="box-none">
        <View
          style={[
            styles.sheet,
            { marginLeft: left, marginRight: right, paddingBottom: insets.bottom + 12 },
            sideways && [styles.beside, { width: EDITOR_PANEL_WIDTH + insets.right, paddingRight: insets.right }],
          ]}>
          <SheetHeader title={ask.title} onClose={close} closeLabel="Done" />
          <View style={styles.content}>
            <Area
              label="Saturation and brightness"
              value={`${Math.round(hsv.s * 100)} % saturation, ${Math.round(hsv.v * 100)} % brightness`}
              style={[styles.square, sideways && styles.squareBeside, { backgroundColor: toHex({ h: hsv.h, s: 1, v: 1 }) }]}
              at={{ x: hsv.s, y: 1 - hsv.v }}
              onStep={(d) => {
                const next = { ...hsv, v: clamp(hsv.v + d * 0.05) };
                move(next);
                keep(toHex(next));
              }}
              onMove={(x, y) => move({ ...hsv, s: x, v: 1 - y })}
              onDone={(x, y) => keep(toHex({ ...hsv, s: x, v: 1 - y }))}>
              <View style={styles.white} />
              <View style={styles.black} />
            </Area>
            <Area
              label="Hue"
              value={`${Math.round(hsv.h)} degrees`}
              style={styles.hue}
              at={{ x: hsv.h / 360, y: 0.5 }}
              onStep={(d) => {
                const next = { ...hsv, h: (hsv.h + d * 10 + 360) % 360 };
                move(next);
                keep(toHex(next));
              }}
              onMove={(x) => move({ ...hsv, h: Math.min(359.9, x * 360) })}
              onDone={(x) => keep(toHex({ ...hsv, h: Math.min(359.9, x * 360) }))}
            />
            <View style={styles.row}>
              <View style={[styles.swatch, { backgroundColor: hex }]} />
              <TextInput
                accessibilityLabel="Color code"
                value={typed ?? hex}
                onChangeText={(text) => {
                  setTyped(text);
                  const read = readHex(text);
                  if (read) choose(read);
                }}
                onBlur={() => setTyped(null)}
                autoCapitalize="none"
                autoCorrect={false}
                maxLength={7}
                selectionColor={color.accent}
                style={styles.code}
              />
              <View style={styles.recent}>
                {recent.map((c) => (
                  <Pressable
                    key={c}
                    accessibilityRole="button"
                    accessibilityLabel={`Recent color ${c}`}
                    hitSlop={6}
                    onPress={() => choose(c)}
                    style={[styles.dot, { backgroundColor: c }]}
                  />
                ))}
              </View>
            </View>
          </View>
        </View>
      </KeyboardAvoidingView>
      {Platform.OS === 'android' && <MessageHost />}
    </Modal>
  );
}

function Area({
  label,
  value,
  at,
  style,
  children,
  onMove,
  onDone,
  onStep,
}: {
  label: string;
  value: string;
  at: { x: number; y: number };
  style: object;
  children?: React.ReactNode;
  onMove: (x: number, y: number) => void;
  onDone: (x: number, y: number) => void;
  onStep: (direction: 1 | -1) => void;
}) {
  const [size, setSize] = useState({ width: 1, height: 1 });
  const props = useRef({ size, onMove, onDone });
  props.current = { size, onMove, onDone };
  const start = useRef({ x: 0, y: 0 });
  const last = useRef({ x: 0, y: 0 });
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => {
        const { width, height } = props.current.size;
        start.current = { x: e.nativeEvent.locationX / width, y: e.nativeEvent.locationY / height };
        last.current = { x: clamp(start.current.x), y: clamp(start.current.y) };
        props.current.onMove(last.current.x, last.current.y);
      },
      onPanResponderMove: (_, g) => {
        const { width, height } = props.current.size;
        last.current = { x: clamp(start.current.x + g.dx / width), y: clamp(start.current.y + g.dy / height) };
        props.current.onMove(last.current.x, last.current.y);
      },
      onPanResponderRelease: () => props.current.onDone(last.current.x, last.current.y),
      onPanResponderTerminate: () => props.current.onDone(last.current.x, last.current.y),
    }),
  ).current;
  return (
    <View
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel={label}
      accessibilityValue={{ text: value }}
      accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
      onAccessibilityAction={(e) => onStep(e.nativeEvent.actionName === 'increment' ? 1 : -1)}
      onLayout={(e) => setSize({ width: e.nativeEvent.layout.width, height: e.nativeEvent.layout.height })}
      style={style}
      {...responder.panHandlers}>
      <View pointerEvents="none" style={StyleSheet.absoluteFill}>
        {children}
        <View style={[styles.knob, { left: at.x * size.width - KNOB / 2, top: at.y * size.height - KNOB / 2 }]} />
      </View>
    </View>
  );
}

const KNOB = 26;

const styles = StyleSheet.create({
  bottom: { flex: 1, justifyContent: 'flex-end' },
  sheet: {
    backgroundColor: color.panel,
    borderTopLeftRadius: 28,
    borderTopRightRadius: 28,
    borderWidth: 1,
    borderBottomWidth: 0,
    borderColor: color.rim,
  },
  beside: { alignSelf: 'flex-end', borderTopRightRadius: 0 },
  content: { paddingHorizontal: 20, gap: 18 },
  square: { height: 190, borderRadius: 14 },
  squareBeside: { height: 150 },
  white: { ...StyleSheet.absoluteFill, borderRadius: 14, backgroundImage: 'linear-gradient(to right, #ffffff, #ffffff00)' },
  black: { ...StyleSheet.absoluteFill, borderRadius: 14, backgroundImage: 'linear-gradient(to top, #000000, #00000000)' },
  hue: { height: 26, borderRadius: 13, backgroundImage: HUES },
  knob: {
    position: 'absolute',
    width: KNOB,
    height: KNOB,
    borderRadius: KNOB / 2,
    borderWidth: 3,
    borderColor: '#fff',
    boxShadow: '0px 1px 4px #000000a0',
  },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  swatch: { width: 36, height: 36, borderRadius: 10, borderWidth: 1, borderColor: color.rim },
  code: {
    ...field.box,
    width: 104,
    height: 40,
    paddingHorizontal: 12,
    color: color.fg,
    fontFamily: font.mono,
    fontSize: 15,
  },
  recent: { flex: 1, flexDirection: 'row', justifyContent: 'flex-end', gap: 10, overflow: 'hidden' },
  dot: { width: 24, height: 24, borderRadius: 12, borderWidth: 1, borderColor: color.rim },
});
