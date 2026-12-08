import { ChevronLeft, ChevronRight, type LucideIcon } from 'lucide-react-native';
import { Children, Fragment, type ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View, type StyleProp, type ViewStyle } from 'react-native';

import { color, font } from './theme';

export function ScreenTitle({ children }: { children: string }) {
  return <Text style={styles.screenTitle}>{children}</Text>;
}

export function BackLink({ label, onPress }: { label: string; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={`Back to ${label}`} onPress={onPress} hitSlop={10} style={styles.back}>
      <ChevronLeft size={22} color={color.accent} />
      <Text style={styles.backLabel}>{label}</Text>
    </Pressable>
  );
}

/** A titled card of rows divided by hairlines, as in Settings. */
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
};

export function Row({ Icon, label, detail, value, onPress, disabled, toggle, right }: RowProps) {
  const body = (
    <View style={[styles.row, detail ? styles.rowTall : null, disabled && styles.disabled]}>
      {Icon && <Icon size={18} color={color.muted} />}
      <View style={styles.rowText}>
        <Text style={styles.rowLabel}>{label}</Text>
        {detail && <Text style={styles.rowDetail}>{detail}</Text>}
      </View>
      {value !== undefined && <Text style={styles.rowValue}>{value}</Text>}
      {right}
      {toggle && <Toggle value={toggle.value} onChange={toggle.onChange} disabled={disabled} label={label} />}
      {onPress && !toggle && <ChevronRight size={14} color="#6e6e75" />}
    </View>
  );
  if (!onPress || toggle) return body;
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={label} disabled={disabled} onPress={onPress}>
      {body}
    </Pressable>
  );
}

/** The design's 44 × 26 switch; on is `ok`. Drawn here because the system switch is larger and sits off centre on iOS 26. */
export function Toggle({
  value,
  onChange,
  disabled,
  label,
  onColor = color.ok,
}: {
  value: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  label: string;
  onColor?: string;
}) {
  return (
    <Pressable
      accessibilityRole="switch"
      accessibilityLabel={label}
      accessibilityState={{ checked: value, disabled }}
      disabled={disabled}
      hitSlop={8}
      onPress={() => onChange(!value)}
      style={[styles.switch, value && { backgroundColor: onColor }]}>
      <View style={[styles.knob, value && styles.knobOn]} />
    </Pressable>
  );
}

export function Segmented<T extends string | number>({
  options,
  value,
  onChange,
  label,
}: {
  options: { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
  label: string;
}) {
  return (
    <View accessibilityRole="radiogroup" accessibilityLabel={label} style={styles.segmented}>
      {options.map((option) => {
        const on = option.value === value;
        return (
          <Pressable
            key={String(option.value)}
            accessibilityRole="radio"
            accessibilityState={{ selected: on }}
            onPress={() => onChange(option.value)}
            style={[styles.segment, on && styles.segmentOn]}>
            <Text style={[styles.segmentLabel, on && styles.segmentLabelOn]}>{option.label}</Text>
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
  Icon,
  disabled,
  style,
}: {
  label: string;
  onPress: () => void;
  kind?: 'prominent' | 'raised' | 'white';
  Icon?: LucideIcon;
  disabled?: boolean;
  style?: StyleProp<ViewStyle>;
}) {
  const fg = kind === 'white' ? '#000' : kind === 'raised' ? color.fg : '#fff';
  return (
    <Pressable
      accessibilityRole="button"
      disabled={disabled}
      onPress={onPress}
      style={[styles.button, styles[kind], disabled && styles.disabled, style]}>
      {Icon && <Icon size={17} color={fg} />}
      <Text numberOfLines={1} adjustsFontSizeToFit style={[styles.buttonLabel, { color: fg }]}>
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
  bytes >= 1024 ** 3 ? `${(bytes / 1024 ** 3).toFixed(1)} GB` : `${Math.round(bytes / 1024 ** 2)} MB`;

const styles = StyleSheet.create({
  screenTitle: { color: color.fg, fontFamily: font.bold, fontSize: 28, letterSpacing: -0.4 },
  back: { flexDirection: 'row', alignItems: 'center', gap: 2, alignSelf: 'flex-start', marginLeft: -6 },
  backLabel: { color: color.accent, fontFamily: font.regular, fontSize: 17 },
  group: { gap: 8 },
  groupTitle: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  rows: { backgroundColor: color.panel, borderRadius: 14, overflow: 'hidden' },
  divider: { height: StyleSheet.hairlineWidth, backgroundColor: '#ffffff17', marginLeft: 14 },
  row: { minHeight: 48, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 14 },
  rowTall: { minHeight: 58, paddingVertical: 8 },
  rowText: { flex: 1, gap: 2 },
  rowLabel: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
  rowDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  rowValue: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  disabled: { opacity: 0.4 },
  switch: { width: 44, height: 26, borderRadius: 13, padding: 2, backgroundColor: color.raised, justifyContent: 'center' },
  knob: { width: 22, height: 22, borderRadius: 11, backgroundColor: '#fff' },
  knobOn: { alignSelf: 'flex-end' },
  segmented: { flexDirection: 'row', backgroundColor: color.well, borderRadius: 10, padding: 3, gap: 2 },
  segment: { height: 30, paddingHorizontal: 12, borderRadius: 8, justifyContent: 'center', alignItems: 'center' },
  segmentOn: { backgroundColor: color.raised },
  segmentLabel: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  segmentLabelOn: { color: color.fg, fontFamily: font.semibold },
  button: {
    height: 50,
    borderRadius: 25,
    flexDirection: 'row',
    gap: 8,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: 20,
  },
  prominent: { backgroundColor: color.accentStrong },
  raised: { backgroundColor: color.raised },
  white: { backgroundColor: '#fff' },
  buttonLabel: { fontFamily: font.semibold, fontSize: 16 },
  track: { height: 4, borderRadius: 2, backgroundColor: color.raised, overflow: 'hidden', flex: 1 },
  bar: { height: 4, borderRadius: 2, backgroundColor: color.accent },
});
