import { ChevronLeft, ChevronRight, X, type LucideIcon } from 'lucide-react-native';
import { Children, Fragment, type ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View, useWindowDimensions, type StyleProp, type TextStyle, type ViewStyle } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useRouter } from 'expo-router';

import { Glass } from './Glass';
import { sayWhy } from './Messages';
import { FIXED_TEXT, LARGE_TEXT, color, font, liquidGlass } from './theme';

export function ScreenTitle({ children, large }: { children: string; large?: boolean }) {
  return (
    <Text maxFontSizeMultiplier={LARGE_TEXT} style={[styles.screenTitle, large && styles.screenTitleLarge]}>
      {children}
    </Text>
  );
}

export function BackLink({ label, onPress }: { label: string; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={`Back to ${label}`} onPress={onPress} hitSlop={10} style={styles.back}>
      <ChevronLeft size={22} color={color.accent} />
      <Text style={styles.backLabel}>{label}</Text>
    </Pressable>
  );
}

export function NavBar({
  left,
  title,
  subtitle,
  right,
  style,
}: {
  left?: ReactNode;
  title?: string;
  subtitle?: string;
  right?: ReactNode;
  style?: StyleProp<ViewStyle>;
}) {
  return (
    <View style={[styles.navBar, style]}>
      <View style={styles.navSide}>{left}</View>
      <View style={styles.navTitles}>
        {title && (
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} accessibilityRole="header" style={styles.navTitle}>
            {title}
          </Text>
        )}
        {subtitle && (
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.navSubtitle}>
            {subtitle}
          </Text>
        )}
      </View>
      <View style={[styles.navSide, styles.navRight]}>{right}</View>
    </View>
  );
}

export function GlassButton({
  Icon,
  label,
  onPress,
  size = 44,
  iconSize = 22,
  iconColor = color.fg,
  disabled,
  reason,
  style,
}: {
  Icon: LucideIcon;
  label: string;
  onPress: () => void;
  size?: number;
  iconSize?: number;
  iconColor?: string;
  disabled?: boolean;
  reason?: string | null;
  style?: StyleProp<ViewStyle>;
}) {
  const off = disabled || !!reason;
  return (
    <Glass radius={size / 2} style={[off && styles.dimmed, style]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={label}
        accessibilityHint={reason ?? undefined}
        accessibilityState={{ disabled: off }}
        disabled={disabled && !reason}
        hitSlop={size < 44 ? (44 - size) / 2 : undefined}
        onPress={() => (reason ? sayWhy(reason) : onPress())}
        style={{ width: size, height: size, alignItems: 'center', justifyContent: 'center' }}>
        <Icon size={iconSize} color={iconColor} />
      </Pressable>
    </Glass>
  );
}

export function SheetHeader({
  title,
  onClose,
  closeLabel = 'Close',
  grabber = true,
}: {
  title: string;
  onClose: () => void;
  closeLabel?: string;
  grabber?: boolean;
}) {
  return (
    <View style={styles.sheetHeader}>
      <View style={styles.grabberRow}>
        <View style={[styles.grabber, !grabber && styles.hidden]} />
      </View>
      <View style={styles.sheetTitleRow}>
        <Text numberOfLines={1} accessibilityRole="header" style={styles.sheetTitle}>
          {title}
        </Text>
        <Pressable accessibilityRole="button" accessibilityLabel={closeLabel} hitSlop={7} onPress={onClose} style={styles.close}>
          <X size={16} color={color.muted} />
        </Pressable>
      </View>
    </View>
  );
}

/** A sheet as tall as `children`, with its title and Close, on the panel's colour down to the screen's edge. */
export function FitSheet({ title, children }: { title: string; children: ReactNode }) {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  return (
    <View style={{ paddingBottom: liquidGlass ? 0 : insets.bottom + 16 }}>
      <View style={[styles.sheetBackdrop, { bottom: -insets.bottom }]} />
      <SheetHeader title={title} grabber={false} onClose={() => router.back()} />
      {children}
    </View>
  );
}

export function Group({
  title,
  children,
  style,
  dividers = true,
}: {
  title?: string;
  children: ReactNode;
  style?: StyleProp<ViewStyle>;
  dividers?: boolean;
}) {
  const rows = Children.toArray(children).filter(Boolean);
  return (
    <View style={[styles.group, style]}>
      {title && <Text style={styles.groupTitle}>{title}</Text>}
      <View style={styles.rows}>
        {rows.map((row, i) => (
          <Fragment key={i}>
            {i > 0 && dividers && <View style={styles.divider} />}
            {row}
          </Fragment>
        ))}
      </View>
    </View>
  );
}

type RowProps = {
  Icon?: LucideIcon;
  label: string;
  detail?: string;
  value?: string;
  onPress?: () => void;
  disabled?: boolean;
  toggle?: { value: boolean; onChange: (value: boolean) => void };
  right?: ReactNode;
  style?: StyleProp<ViewStyle>;
};

/** A setting with its value beside it, or under it where the system's text is too large for both on a line. */
export function Row({ Icon, label, detail, value, onPress, disabled, toggle, right, style }: RowProps) {
  const stacked = useWindowDimensions().fontScale >= LARGE_TEXT;
  const plain = !onPress && !toggle && !right;
  const end = (
    <>
      {value !== undefined && (
        <Text numberOfLines={stacked ? undefined : 1} style={[styles.rowValue, stacked && styles.rowValueUnder]}>
          {value}
        </Text>
      )}
      {right}
    </>
  );
  const body = (
    <View accessible={plain} style={[styles.row, detail || stacked ? styles.rowTall : null, disabled && styles.dimmed, style]}>
      {Icon && <Icon size={18} color={color.muted} />}
      <View style={[styles.rowText, stacked && styles.rowStacked]}>
        <Text style={styles.rowLabel}>{label}</Text>
        {detail && <Text style={styles.rowDetail}>{detail}</Text>}
        {stacked && end}
      </View>
      {!stacked && end}
      {toggle && <Toggle value={toggle.value} onChange={toggle.onChange} disabled={disabled} label={label} />}
      {onPress && !toggle && <ChevronRight size={14} color={color.subtle} />}
    </View>
  );
  if (!onPress || toggle) return body;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityValue={value ? { text: value } : undefined}
      accessibilityHint={detail}
      accessibilityState={{ disabled }}
      disabled={disabled}
      onPress={onPress}>
      {body}
    </Pressable>
  );
}

export function Toggle({
  value,
  onChange,
  disabled,
  label,
  large,
}: {
  value: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  label: string;
  large?: boolean;
}) {
  return (
    <Pressable
      accessibilityRole="switch"
      accessibilityLabel={label}
      accessibilityState={{ checked: value, disabled }}
      disabled={disabled}
      hitSlop={8}
      onPress={() => onChange(!value)}
      style={[styles.switch, large && styles.switchLarge, value && styles.switchOn]}>
      <View style={[styles.knob, large && styles.knobLarge, value && styles.knobOn]} />
    </Pressable>
  );
}

export function Segmented<T extends string | number>({
  options,
  value,
  onChange,
  label,
  fill,
  disabled,
  style,
  segmentStyle,
  onStyle,
  labelStyle,
}: {
  options: { value: T; label: string; icon?: (on: boolean) => ReactNode }[];
  value: T;
  onChange: (value: T) => void;
  label: string;
  fill?: boolean;
  disabled?: boolean;
  style?: StyleProp<ViewStyle>;
  segmentStyle?: StyleProp<ViewStyle>;
  onStyle?: StyleProp<ViewStyle>;
  labelStyle?: StyleProp<TextStyle>;
}) {
  return (
    <View accessibilityRole="radiogroup" accessibilityLabel={label} style={[styles.segmented, disabled && styles.dimmed, style]}>
      {options.map((option) => {
        const on = option.value === value;
        return (
          <Pressable
            key={String(option.value)}
            accessibilityRole="radio"
            accessibilityLabel={option.label}
            accessibilityState={{ selected: on, disabled }}
            disabled={disabled}
            onPress={() => onChange(option.value)}
            style={[styles.segment, fill && styles.segmentFill, segmentStyle, on && [styles.segmentOn, onStyle]]}>
            {option.icon?.(on)}
            <Text
              numberOfLines={1}
              maxFontSizeMultiplier={FIXED_TEXT}
              style={[styles.segmentLabel, labelStyle, on && styles.segmentLabelOn]}>
              {option.label}
            </Text>
          </Pressable>
        );
      })}
    </View>
  );
}

export function Button({
  label,
  onPress,
  kind = 'prominent',
  danger,
  Icon,
  disabled,
  reason,
  height = 52,
  style,
}: {
  label: string;
  onPress: () => void;
  kind?: 'prominent' | 'raised';
  /** The label of a raised button that deletes. */
  danger?: boolean;
  Icon?: LucideIcon;
  disabled?: boolean;
  reason?: string | null;
  height?: number;
  style?: StyleProp<ViewStyle>;
}) {
  const off = disabled || !!reason;
  const quiet = off && kind === 'prominent';
  const fg = quiet ? '#f2f2f580' : danger ? color.danger : kind === 'raised' ? color.fg : '#fff';
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={reason ?? undefined}
      accessibilityState={{ disabled: off }}
      disabled={disabled && !reason}
      onPress={() => (reason ? sayWhy(reason) : onPress())}
      style={({ pressed }) => [
        styles.button,
        { minHeight: height, borderRadius: height / 2 },
        styles[kind],
        kind === 'prominent' && !quiet && styles.glow,
        quiet && styles.quiet,
        off && !quiet && styles.dimmed,
        style,
        pressed && !off && styles.pressed,
      ]}>
      {kind === 'prominent' && !quiet && <View pointerEvents="none" style={[styles.highlight, { borderRadius: height / 2 }]} />}
      {Icon && <Icon size={18} color={fg} />}
      <Text numberOfLines={1} adjustsFontSizeToFit maxFontSizeMultiplier={LARGE_TEXT} style={[styles.buttonLabel, { color: fg }]}>
        {label}
      </Text>
    </Pressable>
  );
}

export function Progress({ value }: { value: number }) {
  return (
    <View style={styles.track}>
      <View style={[styles.bar, { width: `${Math.max(0, Math.min(1, value)) * 100}%` }]} />
    </View>
  );
}

export const megabytes = (bytes: number) =>
  bytes >= 1024 ** 3 ? `${(bytes / 1024 ** 3).toFixed(1)}\u00a0GB` : `${Math.round(bytes / 1024 ** 2)}\u00a0MB`;

const styles = StyleSheet.create({
  screenTitle: { flexShrink: 1, color: color.fg, fontFamily: font.bold, fontSize: 28, letterSpacing: -0.4 },
  screenTitleLarge: { fontSize: 34, letterSpacing: -0.8 },
  back: { flexDirection: 'row', alignItems: 'center', gap: 2, alignSelf: 'flex-start', marginLeft: -6 },
  backLabel: { color: color.accent, fontFamily: font.regular, fontSize: 17 },
  navBar: { minHeight: 52, paddingHorizontal: 16, flexDirection: 'row', alignItems: 'center', gap: 8 },
  navSide: { minWidth: 44, flexDirection: 'row', alignItems: 'center' },
  navRight: { justifyContent: 'flex-end' },
  navTitles: { flex: 1, alignItems: 'center', gap: 1 },
  navTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  navSubtitle: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
  sheetBackdrop: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.panel },
  sheetHeader: { paddingTop: 8, paddingRight: 16, paddingBottom: 12, paddingLeft: 20, gap: 10 },
  grabberRow: { alignItems: 'center' },
  grabber: { width: 36, height: 5, borderRadius: 3, backgroundColor: '#ffffff40' },
  hidden: { opacity: 0 },
  sheetTitleRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  sheetTitle: { flex: 1, color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  close: { width: 30, height: 30, borderRadius: 15, backgroundColor: '#ffffff1f', alignItems: 'center', justifyContent: 'center' },
  group: { gap: 8 },
  groupTitle: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  rows: { backgroundColor: color.panel, borderRadius: 20, paddingVertical: 4, overflow: 'hidden' },
  divider: { height: 1, backgroundColor: color.hairline },
  row: { minHeight: 52, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16 },
  rowTall: { minHeight: 60, paddingVertical: 8 },
  rowText: { flex: 1, gap: 2 },
  rowStacked: { alignItems: 'flex-start', gap: 6 },
  rowLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  rowDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  rowValue: { maxWidth: '70%', color: color.muted, fontFamily: font.regular, fontSize: 15 },
  rowValueUnder: { maxWidth: '100%' },
  dimmed: { opacity: 0.4 },
  switch: { width: 44, height: 26, borderRadius: 13, padding: 2, backgroundColor: color.raised, justifyContent: 'center' },
  switchLarge: { width: 51, height: 31, borderRadius: 16 },
  switchOn: { backgroundColor: color.ok },
  knob: { width: 22, height: 22, borderRadius: 11, backgroundColor: '#fff' },
  knobLarge: { width: 27, height: 27, borderRadius: 14 },
  knobOn: { alignSelf: 'flex-end' },
  segmented: { flexDirection: 'row', backgroundColor: color.well, borderRadius: 12, padding: 3, gap: 2 },
  segment: {
    minHeight: 30,
    paddingHorizontal: 12,
    borderRadius: 9,
    borderWidth: 1,
    borderColor: 'transparent',
    flexDirection: 'row',
    gap: 6,
    justifyContent: 'center',
    alignItems: 'center',
  },
  segmentFill: { flex: 1, paddingHorizontal: 4 },
  segmentOn: { backgroundColor: color.raised, borderColor: '#ffffff1f' },
  segmentLabel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  segmentLabelOn: { color: color.fg, fontFamily: font.semibold },
  button: {
    flexDirection: 'row',
    gap: 8,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: 20,
  },
  prominent: { backgroundColor: color.accentStrong },
  glow: { boxShadow: '0px 6px 18px #0071e340' },
  raised: { backgroundColor: color.raised },
  quiet: { backgroundColor: '#ffffff14' },
  pressed: { filter: [{ brightness: 0.9 }] },
  highlight: { ...StyleSheet.absoluteFill, borderTopWidth: 1, borderColor: '#ffffff30' },
  buttonLabel: { fontFamily: font.semibold, fontSize: 16 },
  track: { height: 4, borderRadius: 2, backgroundColor: color.raised, overflow: 'hidden', flex: 1 },
  bar: { height: 4, borderRadius: 2, backgroundColor: color.accent },
});
