import type { LucideIcon } from 'lucide-react-native';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import {
  AccessibilityInfo,
  Animated,
  Easing,
  Modal,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  useWindowDimensions,
  type GestureResponderEvent,
  type HostInstance,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { create } from 'zustand';

import { glassShadow } from './Glass';
import { useReducedMotion } from './phone';
import { color, font } from './theme';

export type MenuItem = { Icon: LucideIcon; label: string; run: () => void };

type Place = { left: number; right: number; bottom: number };
type Open = { id: number; items: MenuItem[]; button: HostInstance; place: Place };

const ANDROID = Platform.OS === 'android';
const EDGE = 12;
const GAP = 8;
const GROW_MS = 140;
const FADE_MS = 150;

let opened = 0;

const useMenu = create<{ open: Open | null }>(() => ({ open: null }));

/** Opens Nuzky's own menu at the button whose press `event` is. */
export function showMenu({ currentTarget }: GestureResponderEvent, items: MenuItem[]) {
  const button = currentTarget as HostInstance;
  button.measure((_x, _y, width, height, left, top) => useMenu.setState({ open: { id: ++opened, items, button, place: { left, right: left + width, bottom: top + height } } }));
}

const focus = (on: HostInstance) => AccessibilityInfo.sendAccessibilityEvent(on, 'focus');

const animate = (value: Animated.Value, toValue: number, duration: number, easing: (t: number) => number, done?: () => void) =>
  Animated.timing(value, { toValue, duration, easing, useNativeDriver: true }).start(done);

/** Where `showMenu` shows; the root layout holds one. */
export function MenuHost() {
  const open = useMenu((s) => s.open);
  return open && <Menu key={open.id} open={open} />;
}

function Menu({ open }: { open: Open }) {
  const { items, button, place } = open;
  const { width, height } = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const still = useReducedMotion();
  const [grown] = useState(() => new Animated.Value(0));
  const [seen] = useState(() => new Animated.Value(1));
  const [closing, setClosing] = useState(false);
  const [chosen, setChosen] = useState<MenuItem | null>(null);
  const [openedIn] = useState({ width, height });
  const first = useRef<HostInstance>(null);
  const atRight = place.left + place.right > width;
  const top = insets.top + EDGE;

  const close = () => {
    if (closing) return;
    setClosing(true);
    animate(seen, 0, still ? 0 : FADE_MS, Easing.out(Easing.ease), () => useMenu.setState((s) => (s.open === open ? { open: null } : {})));
    focus(button);
  };
  const choose = (item: MenuItem) => {
    if (closing) return;
    setChosen(item);
    close();
    item.run();
  };

  useLayoutEffect(() => animate(grown, 1, still ? 0 : GROW_MS, Easing.bezier(0.2, 0.9, 0.3, 1)), [grown, still]);
  useEffect(() => focus(first.current!), []);
  useEffect(() => {
    if (width !== openedIn.width || height !== openedIn.height) useMenu.setState({ open: null });
  }, [width, height, openedIn]);

  const layer = (
    <View pointerEvents={closing ? 'none' : 'auto'} accessibilityViewIsModal={!closing} onAccessibilityEscape={close} style={StyleSheet.absoluteFill}>
      <Pressable accessibilityRole="button" accessibilityLabel="Close menu" onPress={close} style={StyleSheet.absoluteFill} />
      <View
        pointerEvents="box-none"
        style={[
          styles.room,
          { top, bottom: insets.bottom + EDGE },
          atRight
            ? { left: insets.left + EDGE, right: Math.max(EDGE, width - place.right), alignItems: 'flex-end' }
            : { left: Math.max(EDGE, place.left), right: insets.right + EDGE, alignItems: 'flex-start' },
        ]}>
        <View pointerEvents="none" style={[styles.above, { height: Math.max(0, place.bottom + GAP - top) }]} />
        <Animated.View
          accessibilityRole="menu"
          style={[
            styles.card,
            { transformOrigin: atRight ? 'top right' : 'top left', opacity: Animated.multiply(grown, seen), transform: [{ scale: grown.interpolate({ inputRange: [0, 1], outputRange: [0.96, 1] }) }] },
          ]}>
          <ScrollView alwaysBounceVertical={false} style={styles.scroll} contentContainerStyle={styles.items}>
            {items.map((item, i) => (
              <Pressable
                key={item.label}
                ref={i === 0 ? first : undefined}
                accessibilityRole="menuitem"
                accessibilityLabel={item.label}
                onPress={() => choose(item)}
                style={({ pressed }) => [styles.item, (pressed || item === chosen) && styles.pressed]}>
                <item.Icon size={18} color={color.muted} />
                <Text style={styles.label}>{item.label}</Text>
              </Pressable>
            ))}
          </ScrollView>
        </Animated.View>
      </View>
    </View>
  );
  if (!ANDROID) return layer;
  return (
    <Modal transparent statusBarTranslucent navigationBarTranslucent onRequestClose={close}>
      {layer}
    </Modal>
  );
}

const styles = StyleSheet.create({
  room: { position: 'absolute' },
  above: { flexShrink: 1 },
  card: { minWidth: 232, maxWidth: '100%', maxHeight: '100%', borderRadius: 20, borderWidth: 1, borderColor: color.rim, backgroundColor: color.panel, boxShadow: glassShadow },
  scroll: { flexGrow: 0, borderRadius: 19 },
  items: { padding: 4 },
  item: { minHeight: 48, paddingVertical: 10, paddingLeft: 14, paddingRight: 18, borderRadius: 15, flexDirection: 'row', alignItems: 'center', gap: 12 },
  pressed: { backgroundColor: color.raised },
  label: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
});
