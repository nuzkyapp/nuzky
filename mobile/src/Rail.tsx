import { Ellipsis, type LucideIcon } from 'lucide-react-native';
import { Platform, Pressable, StyleSheet, Text, View, type GestureResponderEvent, type StyleProp, type ViewStyle } from 'react-native';
import type { ReactNode } from 'react';

import { Glass } from './Glass';
import { RAIL, useWhole, type Whole } from './layout';
import { sayWhy } from './Messages';
import { FIXED_TEXT, color, font } from './theme';

/** The buttons and the capsule at the edge with the controls, and the room between two of them. */
const WIDE = 48;
const GAP = 8;
/** The room between the edge's buttons and the capsule under them. */
const APART = 9;
/** The height of a tool, and the capsule's own edges. */
export const TOOL = 50;
const CAPSULE_EDGES = 12;

const ANDROID = Platform.OS === 'android';

type Edge = Pick<Whole, 'layout' | 'side' | 'insets'>;

/** Where the edge's buttons start, under the system's status bar, and where the capsule ends. Beside another app the
 * status bar may be at its side. Android has its navigation under the edge. */
function endsOf({ layout, side, insets }: Edge) {
  if (ANDROID) return { top: insets.top + 8, bottom: Math.max(24, insets.bottom + 8) };
  if (layout === 'sideways') return { top: 24, bottom: 110 };
  return { top: layout === 'pages' ? 122 : side === 'left' ? 114 : 170, bottom: 24 };
}

/** How many tools the capsule has room for under `above` buttons and over `below` of them. */
export function toolsThatFit(edge: Edge & { height: number }, above: number, below = 0) {
  const { top, bottom } = endsOf(edge);
  const room = edge.height - bottom - top - above * (WIDE + GAP) - APART + GAP - below * (WIDE + GAP);
  return Math.max(1, Math.floor((room - CAPSULE_EDGES) / TOOL));
}

/** The edge with the controls: `children` under the status bar, `low` at its lower end, under the thumb. */
export function Rail({ children, low }: { children?: ReactNode; low?: ReactNode }) {
  const whole = useWhole();
  const { side, insets } = whole;
  const { top, bottom } = endsOf(whole);
  return (
    <View pointerEvents="box-none" style={[styles.rail, { [side]: ANDROID ? insets[side] : Math.max(0, insets[side] - RAIL), paddingTop: top, paddingBottom: bottom }, side === 'left' && styles.atLeft]}>
      <View pointerEvents="box-none" style={styles.group}>
        {children}
      </View>
      <View pointerEvents="box-none" style={styles.group}>
        {low}
      </View>
    </View>
  );
}

/** A round button of the edge, 48 pt; `main` is the one the screen is for. */
export function RailButton({
  Icon,
  label,
  onPress,
  kind = 'glass',
  tint = color.fg,
  selected,
  disabled,
  reason,
}: {
  Icon: LucideIcon;
  label: string;
  onPress: (event: GestureResponderEvent) => void;
  kind?: 'glass' | 'main' | 'white';
  tint?: string;
  selected?: boolean;
  disabled?: boolean;
  /** Why it cannot act now, which pressing it says. */
  reason?: string | null;
}) {
  const off = disabled || !!reason;
  const button = (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={reason ?? undefined}
      accessibilityState={{ disabled: off, selected }}
      disabled={disabled && !reason}
      onPress={(event) => (reason ? sayWhy(reason) : onPress(event))}
      style={({ pressed }) => [styles.button, kind !== 'glass' && styles[kind], kind !== 'glass' && off && styles.dimmed, pressed && !off && styles.pressed]}>
      {kind === 'main' && <View pointerEvents="none" style={styles.edge} />}
      <Icon size={21} color={kind === 'white' ? '#000' : kind === 'main' ? '#fff' : tint} fill={kind === 'white' ? '#000' : 'none'} />
    </Pressable>
  );
  if (kind !== 'glass') return button;
  return (
    <Glass radius={WIDE / 2} style={off && styles.dimmed}>
      {button}
    </Glass>
  );
}

/** The glass capsule of the edge, one tool under another. */
export function RailCapsule({ tint, children }: { tint?: string; children: ReactNode }) {
  return (
    <Glass radius={WIDE / 2} tint={tint} fill style={styles.capsule}>
      <View style={styles.tools}>{children}</View>
    </Glass>
  );
}

/** A tool in a capsule or the dock, or with `tile` in the panel More: `accent` while it is open, with a dot while what it switches is
 * on, dimmed with the reason when it cannot act. */
export function ToolFace({
  Icon,
  label,
  open,
  dot,
  why,
  danger,
  role = 'button',
  tile,
  style,
  onPress,
}: {
  Icon: LucideIcon;
  label: string;
  open?: boolean;
  dot?: boolean;
  why?: string | null;
  danger?: boolean;
  role?: 'button' | 'tab';
  tile?: boolean;
  style?: StyleProp<ViewStyle>;
  onPress: () => void;
}) {
  const tint = danger ? color.danger : open ? color.accent : color.fg;
  const icon = (
    <View>
      <Icon size={20} color={tint} />
      {dot && <View style={styles.dot} />}
    </View>
  );
  return (
    <Pressable
      accessibilityRole={role}
      accessibilityLabel={label}
      accessibilityHint={why ?? undefined}
      accessibilityState={{ selected: !!open, disabled: !!why, checked: dot }}
      onPress={onPress}
      style={[tile ? styles.tile : styles.tool, !tile && open && styles.open, !!why && styles.off, style]}>
      {tile ? <View style={[styles.round, open && styles.open]}>{icon}</View> : icon}
      <Text
        numberOfLines={tile ? 2 : 1}
        adjustsFontSizeToFit={!tile}
        minimumFontScale={0.75}
        maxFontSizeMultiplier={FIXED_TEXT}
        style={[styles.label, tile && styles.tileLabel, open && styles.labelOpen, danger && { color: color.danger }]}>
        {label}
      </Text>
    </Pressable>
  );
}

/** What does not fit into the capsule is behind it. */
export const MoreTool = ({ open, style, onPress }: { open: boolean; style?: StyleProp<ViewStyle>; onPress: () => void }) => (
  <ToolFace Icon={Ellipsis} label="More" open={open} style={style} onPress={onPress} />
);

const styles = StyleSheet.create({
  rail: { position: 'absolute', top: 0, bottom: 0, width: RAIL, paddingLeft: 12, justifyContent: 'space-between' },
  atLeft: { paddingLeft: 24 },
  group: { width: WIDE, gap: GAP },
  button: { width: WIDE, height: WIDE, borderRadius: WIDE / 2, alignItems: 'center', justifyContent: 'center' },
  main: { backgroundColor: color.accentStrong },
  white: { backgroundColor: '#fff' },
  edge: { ...StyleSheet.absoluteFill, borderRadius: WIDE / 2, borderTopWidth: 1, borderColor: '#ffffff33' },
  dimmed: { opacity: 0.4 },
  pressed: { filter: [{ brightness: 0.9 }] },
  capsule: { width: WIDE },
  tools: { width: WIDE, paddingVertical: CAPSULE_EDGES / 2, alignItems: 'center' },
  tool: { width: 44, height: TOOL, borderRadius: 20, gap: 4, alignItems: 'center', justifyContent: 'center' },
  open: { backgroundColor: color.accentTint },
  off: { opacity: 0.35 },
  label: { width: '100%', textAlign: 'center', color: color.fg, fontFamily: font.medium, fontSize: 9.5 },
  labelOpen: { fontFamily: font.semibold },
  tile: { width: '25%', alignItems: 'center', gap: 6 },
  tileLabel: { fontSize: 11 },
  round: { width: 48, height: 48, borderRadius: 24, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  dot: { position: 'absolute', top: -2, right: -5, width: 7, height: 7, borderRadius: 3.5, backgroundColor: color.accent },
});
