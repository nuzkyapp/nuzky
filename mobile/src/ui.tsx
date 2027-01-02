import { ChevronRight, X, type LucideIcon } from 'lucide-react-native';
import { Children, Fragment, type ReactNode } from 'react';
import {
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type GestureResponderEvent,
  type StyleProp,
  type TextStyle,
  type ViewStyle,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useRouter } from 'expo-router';

import { amount } from './errors';
import { Glass } from './Glass';
import { useLayout, useRoom } from './layout';
import { sayWhy } from './Messages';
import { RailButton } from './Rail';
import { EdgeButtons, useInRail, useTitleAside } from './Screen';
import { FIXED_TEXT, LARGE_TEXT, color, font, liquidGlass } from './theme';

export function ScreenTitle({ children }: { children: string }) {
  return (
    <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.screenTitle}>
      {children}
    </Text>
  );
}

/** The large title of a tab, with its round buttons at its end. */
export function TitleRow({ title, children }: { title: string; children?: ReactNode }) {
  const aside = useTitleAside(title);
  const buttons = children && <EdgeButtons order={1}>{children}</EdgeButtons>;
  if (aside) return <View style={styles.titleAside}>{buttons}</View>;
  return (
    <View style={styles.titleRow}>
      <ScreenTitle>{title}</ScreenTitle>
      {buttons}
    </View>
  );
}

/** A screen's bar. At the side of a window with an edge for the controls `left` and `right` go there, the title stands
 * large over the right page of two, and alone on an empty left one. */
export function NavBar({
  left,
  title,
  subtitle,
  right,
  action,
  style,
}: {
  left?: ReactNode;
  title?: string;
  subtitle?: string;
  /** Round buttons. */
  right?: ReactNode;
  /** A button with words, which stays in the bar. */
  action?: ReactNode;
  style?: StyleProp<ViewStyle>;
}) {
  const aside = useTitleAside(title, subtitle);
  const large = useLayout() === 'pages';
  return (
    <View style={[styles.navBar, style, aside && !action && styles.navAside]}>
      <View style={[styles.navSide, large && styles.navNone]}>{left && <EdgeButtons>{left}</EdgeButtons>}</View>
      <View style={[styles.navTitles, large && styles.navLarge]}>
        {title && !aside && (
          <Text
            numberOfLines={1}
            maxFontSizeMultiplier={FIXED_TEXT}
            accessibilityRole="header"
            style={[styles.navTitle, large && styles.navTitleLarge]}>
            {title}
          </Text>
        )}
        {subtitle && !aside && (
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.navSubtitle}>
            {subtitle}
          </Text>
        )}
      </View>
      <View style={[styles.navSide, styles.navRight, large && styles.navNone]}>
        {right && <EdgeButtons order={1}>{right}</EdgeButtons>}
        {action}
      </View>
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
  onPress: (event: GestureResponderEvent) => void;
  size?: number;
  iconSize?: number;
  iconColor?: string;
  disabled?: boolean;
  reason?: string | null;
  style?: StyleProp<ViewStyle>;
}) {
  const off = disabled || !!reason;
  const inRail = useInRail();
  if (inRail) return <RailButton Icon={Icon} label={label} onPress={onPress} tint={iconColor} disabled={disabled} reason={reason} />;
  return (
    <Glass radius={size / 2} style={[off && styles.dimmed, style]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={label}
        accessibilityHint={reason ?? undefined}
        accessibilityState={{ disabled: off }}
        disabled={disabled && !reason}
        hitSlop={size < 44 ? (44 - size) / 2 : undefined}
        onPress={(event) => (reason ? sayWhy(reason) : onPress(event))}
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
        <Text numberOfLines={1} adjustsFontSizeToFit minimumFontScale={0.8} accessibilityRole="header" style={styles.sheetTitle}>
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
export function FitSheet({ title, closeLabel, children }: { title: string; closeLabel?: string; children: ReactNode }) {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  return (
    <View style={{ paddingBottom: liquidGlass ? 0 : insets.bottom + 16 }}>
      <View style={[styles.sheetBackdrop, { bottom: -insets.bottom }]} />
      <SheetHeader title={title} grabber={false} closeLabel={closeLabel} onClose={() => router.back()} />
      {children}
    </View>
  );
}

/** What scrolls in a `FitSheet` once it is taller than `upTo` of the window, as with the system's largest text. */
export function SheetScroll({ upTo, style, children }: { upTo: number; style?: StyleProp<ViewStyle>; children: ReactNode }) {
  const { height } = useRoom();
  // react-native-screens lays a ScrollView it finds right in the sheet over the header.
  return (
    <View collapsable={false}>
      <ScrollView alwaysBounceVertical={false} style={{ maxHeight: height * upTo }} contentContainerStyle={style}>
        {children}
      </ScrollView>
    </View>
  );
}

export function Group({ title, children, style }: { title?: string; children: ReactNode; style?: StyleProp<ViewStyle> }) {
  const rows = Children.toArray(children).filter(Boolean);
  return (
    <View style={[styles.group, style]}>
      {title && <Text style={styles.groupTitle}>{title}</Text>}
      <View style={styles.rows}>
        {rows.map((row, i) => (
          <Fragment key={i}>
            {i > 0 && <View style={styles.divider} />}
            {row}
          </Fragment>
        ))}
      </View>
    </View>
  );
}

type RowProps = {
  Icon?: LucideIcon;
  /** Stands in place of `Icon`. */
  left?: ReactNode;
  label: string;
  detail?: string;
  value?: string;
  onPress?: () => void;
  /** Pressing it does something here instead of opening another screen. */
  acts?: boolean;
  /** It deletes or leaves something. */
  danger?: boolean;
  disabled?: boolean;
  /** Why it cannot be pressed now, which pressing it says. */
  reason?: string | null;
  toggle?: { value: boolean; onChange: (value: boolean) => void };
  right?: ReactNode;
  style?: StyleProp<ViewStyle>;
};

const SHORT_LABEL = 12;

/** A setting with its value beside it, or under it where the system's text is too large for both on a line. */
export function Row({ Icon, left, label, detail, value, onPress, acts, danger, disabled, reason, toggle, right, style }: RowProps) {
  const stacked = useRoom().fontScale >= LARGE_TEXT;
  const plain = !onPress && !toggle && !right;
  /** A short label of one word never breaks; beside it a long value is cut instead. */
  const word = !stacked && !detail && label.length <= SHORT_LABEL && !label.includes(' ');
  const end = (
    <>
      {value !== undefined && (
        <Text numberOfLines={stacked ? undefined : 1} style={[styles.rowValue, word && styles.rowValueCut, stacked && styles.rowValueUnder]}>
          {value}
        </Text>
      )}
      {right}
    </>
  );
  const body = (
    <View accessible={plain} style={[styles.row, detail || stacked ? styles.rowTall : null, (disabled || !!reason) && styles.dimmed, style]}>
      {left || (Icon && <Icon size={18} color={danger ? color.danger : color.muted} />)}
      <View style={[word ? styles.rowWord : styles.rowText, stacked && styles.rowStacked]}>
        <Text style={[styles.rowLabel, danger && { color: color.danger }]}>{label}</Text>
        {detail && <Text style={styles.rowDetail}>{detail}</Text>}
        {stacked && end}
      </View>
      {!stacked && end}
      {toggle && <Toggle value={toggle.value} onChange={toggle.onChange} disabled={disabled} label={label} />}
      {onPress && !toggle && !acts && <ChevronRight size={14} color={color.subtle} />}
    </View>
  );
  if (!onPress || toggle) return body;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityValue={value ? { text: value } : undefined}
      accessibilityHint={reason ?? detail}
      accessibilityState={{ disabled: disabled || !!reason }}
      disabled={disabled}
      onPress={() => (reason ? sayWhy(reason) : onPress())}>
      {body}
    </Pressable>
  );
}

export function Toggle({
  value,
  reason,
  onChange,
  disabled,
  label,
}: {
  value: boolean;
  /** Why it is off now, which pressing it says. */
  reason?: string | null;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  label: string;
}) {
  return (
    <Pressable
      accessibilityRole="switch"
      accessibilityLabel={label}
      accessibilityHint={reason ?? undefined}
      accessibilityState={{ checked: value, disabled: disabled || !!reason }}
      disabled={disabled}
      hitSlop={8}
      onPress={() => (reason ? sayWhy(reason) : onChange(!value))}
      style={[styles.switch, value && styles.switchOn]}>
      <View style={[styles.knob, value && styles.knobOn]} />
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
            style={[styles.segment, fill && styles.segmentFill, segmentStyle, on && styles.segmentOn]}>
            {option.icon?.(on)}
            <Text
              numberOfLines={1}
              adjustsFontSizeToFit
              minimumFontScale={0.7}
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
  const fg = danger ? color.danger : kind === 'raised' ? color.fg : '#fff';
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
        danger && styles.danger,
        off && styles.dimmed,
        style,
        pressed && !off && styles.pressed,
      ]}>
      {kind === 'prominent' && <View pointerEvents="none" style={[styles.highlight, { borderRadius: height / 2 }]} />}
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

export { amount as megabytes };

const styles = StyleSheet.create({
  screenTitle: { flexShrink: 1, color: color.fg, fontFamily: font.bold, fontSize: 34, letterSpacing: -0.8 },
  titleRow: { minHeight: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  titleAside: { height: 4 },
  navBar: { minHeight: 52, paddingHorizontal: 16, flexDirection: 'row', alignItems: 'center', gap: 8 },
  navSide: { minWidth: 44, flexDirection: 'row', alignItems: 'center' },
  navAside: { minHeight: 20 },
  navNone: { minWidth: 0 },
  /** 6 from the side, less the gap after the empty place of `left`. */
  navLarge: { alignItems: 'flex-start', marginLeft: -2 },
  navTitleLarge: { fontFamily: font.bold, fontSize: 26, letterSpacing: -0.5 },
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
  rowWord: { flexGrow: 1 },
  rowStacked: { alignItems: 'flex-start', gap: 6 },
  rowLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  rowDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  rowValue: { maxWidth: '70%', color: color.muted, fontFamily: font.regular, fontSize: 15 },
  rowValueCut: { flexShrink: 1 },
  rowValueUnder: { maxWidth: '100%' },
  dimmed: { opacity: 0.4 },
  switch: { width: 44, height: 26, borderRadius: 13, padding: 2, backgroundColor: '#ffffff29', justifyContent: 'center' },
  switchOn: { backgroundColor: color.accentStrong },
  knob: { width: 22, height: 22, borderRadius: 11, backgroundColor: '#fff', boxShadow: '0px 1px 2px #00000047' },
  knobOn: { alignSelf: 'flex-end' },
  segmented: { flexShrink: 1, flexDirection: 'row', backgroundColor: '#ffffff0d', borderRadius: 12, padding: 3, gap: 2 },
  segment: {
    flexShrink: 1,
    minHeight: 30,
    paddingHorizontal: 12,
    borderRadius: 9,
    borderTopWidth: 1,
    borderColor: 'transparent',
    flexDirection: 'row',
    gap: 6,
    justifyContent: 'center',
    alignItems: 'center',
  },
  segmentFill: { flex: 1, paddingHorizontal: 4 },
  segmentOn: { backgroundColor: '#ffffff26', borderColor: '#ffffff1a' },
  segmentLabel: { flexShrink: 1, color: color.muted, fontFamily: font.medium, fontSize: 13 },
  segmentLabelOn: { color: color.fg, fontFamily: font.semibold },
  button: {
    flexDirection: 'row',
    gap: 8,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: 20,
  },
  prominent: { backgroundColor: color.accentStrong, boxShadow: '0px 1px 3px #00000073' },
  danger: { backgroundColor: '#ff453a26', borderWidth: 1, borderColor: '#ff453a66' },
  raised: { backgroundColor: color.raised },
  pressed: { filter: [{ brightness: 0.9 }] },
  highlight: { ...StyleSheet.absoluteFill, borderTopWidth: 1, borderColor: '#ffffff33' },
  buttonLabel: { fontFamily: font.semibold, fontSize: 16 },
  track: { height: 4, borderRadius: 2, backgroundColor: '#ffffff1a', overflow: 'hidden', flex: 1 },
  bar: { height: 4, borderRadius: 2, backgroundColor: color.accent },
});
