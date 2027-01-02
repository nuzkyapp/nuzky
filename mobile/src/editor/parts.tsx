import { Check, ChevronRight, TriangleAlert, type LucideIcon } from 'lucide-react-native';
import {
  Children,
  createContext,
  isValidElement,
  useContext,
  useEffect,
  useRef,
  useState,
  type ComponentProps,
  type ComponentRef,
  type ReactNode,
} from 'react';
import {
  ActivityIndicator,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type LayoutChangeEvent,
  type StyleProp,
  type ViewStyle,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import Svg, { Path } from 'react-native-svg';

import { promptNumber } from '../ActionSheet';
import { pickColor } from '../ColorPicker';
import { toHex } from '../colors';
import { useEngine } from '../engine';
import { useRoom } from '../layout';
import { sayWhy } from '../Messages';
import { Glass } from '../Glass';
import { useKeyboardHeight } from '../phone';
import { FIXED_TEXT, choice, color, field, font, liquidGlass, timecode } from '../theme';
import { WholeRow } from '../WholeRow';
import { Slider } from './panels/Slider';
import { coverBottom, openPanel, useEditorWidth, usePanelSlot } from './state';

/** The playhead's time, which changes every frame, on its own so the screen around it does not redraw. */
export function Timecode() {
  const tUs = useEngine((s) => s.transport.tUs);
  const now = timecode(tUs);
  return (
    <>
      {now.slice(0, -3)}
      <Text style={styles.hundredths}>{now.slice(-3)}</Text>
    </>
  );
}

/** What stands over a panel beside the preview with the phone held sideways: the project's name and Export. */
export const HEAD_SIDEWAYS = 64;
/** The head of a panel in the dock's place, and the edges around it and its controls. */
const HEAD_AND_EDGES = 66;
/** The sides of a panel over the item toolbar, and of one in the dock's place. */
const EDGE = 16;
const DOCK_EDGE = 14;
/** The sides of the panel around, which its rows run out under. */
const PanelEdge = createContext(EDGE);
export const usePanelEdge = () => useContext(PanelEdge);

/** A tool's panel: floating glass on iOS 26, a solid sheet elsewhere. It takes the dock's place, or with `above` sits
 * over the selected item's toolbar. With the phone held sideways it stands beside the preview, and what is under its head
 * scrolls where that is taller than the screen, as it does in a slot, which the panel fills. */
export function PanelFrame({ children, above, gap = above ? 8 : 10 }: { children: ReactNode; gap?: number; above?: boolean }) {
  const insets = useSafeAreaInsets();
  const width = useEditorWidth();
  const window = useRoom();
  const slot = usePanelSlot();
  const [head, ...rest] = Children.toArray(children);
  if (slot)
    return (
      <PanelEdge value={DOCK_EDGE}>
        <PanelGlass>
          <View style={styles.slotHead}>{head}</View>
          <ScrollView
            alwaysBounceVertical={false}
            keyboardShouldPersistTaps="handled"
            showsVerticalScrollIndicator={false}
            style={styles.slotBody}
            contentContainerStyle={[styles.slotContent, { gap }]}>
            {rest}
          </ScrollView>
        </PanelGlass>
      </PanelEdge>
    );
  const low = !above && window.width > window.height;
  const inside = (
    <View style={[above ? styles.content : styles.dockContent, { gap }, liquidGlass && { width: width - 24 }]}>
      {low ? (
        <>
          {head}
          <ScrollView
            bounces={false}
            nestedScrollEnabled
            keyboardShouldPersistTaps="handled"
            style={[styles.low, { maxHeight: window.height - insets.bottom - HEAD_SIDEWAYS - HEAD_AND_EDGES }]}
            contentContainerStyle={[styles.lowContent, { gap }]}>
            {rest}
          </ScrollView>
        </>
      ) : (
        children
      )}
    </View>
  );
  const content = <PanelEdge value={above ? EDGE : DOCK_EDGE}>{inside}</PanelEdge>;
  if (liquidGlass) {
    if (above)
      return (
        <Glass radius={24} tint={PANEL_TINT} shadow={PANEL_SHADOW} fill style={styles.above}>
          {content}
        </Glass>
      );
    const bottom = Math.max(insets.bottom - 8, 12);
    return (
      <View style={[styles.floating, { bottom }]} onLayout={coverBottom(bottom)}>
        <Glass radius={28} tint={PANEL_TINT} shadow={PANEL_SHADOW} fill style={styles.above}>
          {content}
        </Glass>
      </View>
    );
  }
  return (
    <View style={[styles.solid, !above && { paddingBottom: insets.bottom }]} onLayout={above ? undefined : coverBottom(0)}>
      {content}
    </View>
  );
}

/** The glass of a panel that fills its slot. */
export function PanelGlass({ tint = PANEL_TINT, children }: { tint?: string; children: ReactNode }) {
  const slot = usePanelSlot();
  return (
    <Glass radius={28} tint={tint} shadow={PANEL_SHADOW} fill style={styles.above}>
      <View style={[slot, styles.slot]}>{children}</View>
    </Glass>
  );
}

/** The panel's title, its detail in muted (`mono` for a measured value), what the panel adds on the right, and the white
 * round check that closes it. */
export function PanelHead({
  title,
  detail,
  mono,
  right,
  done = true,
  onClose,
}: {
  title: string;
  detail?: string;
  mono?: boolean;
  right?: ReactNode;
  done?: boolean;
  onClose?: () => void;
}) {
  return (
    <View style={styles.head}>
      <Text
        numberOfLines={1}
        adjustsFontSizeToFit
        minimumFontScale={0.7}
        maxFontSizeMultiplier={FIXED_TEXT}
        accessibilityRole="header"
        style={styles.title}>
        {title}
      </Text>
      <Text
        numberOfLines={1}
        maxFontSizeMultiplier={FIXED_TEXT}
        style={[styles.detail, mono && styles.detailMono, !done && !right && styles.detailEnd]}>
        {detail}
      </Text>
      {right}
      {done && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Done"
          hitSlop={7}
          onPress={onClose ?? (() => openPanel(null))}
          style={styles.check}>
          <Check size={17} color="#000" strokeWidth={3} />
        </Pressable>
      )}
    </View>
  );
}

/** Segments that share the width on a white 5 % track 32 tall, the chosen one white 15 % with a lighter top edge. In
 * a narrow panel their names are smaller, so each stays whole. */
export function PanelTabs<T extends string>({
  tabs,
  value,
  onChange,
  label,
  style,
}: {
  tabs: { id: T; label: string }[];
  value: T;
  onChange: (id: T) => void;
  label: string;
  style?: StyleProp<ViewStyle>;
}) {
  const [width, setWidth] = useState(0);
  const { fontScale } = useRoom();
  const scale = LETTER * Math.min(fontScale, FIXED_TEXT);
  const letters = tabs.map((tab) => tab.label.length * scale);
  const room = width - 2 * TAB_GAP - (tabs.length - 1) * TAB_GAP - tabs.length * 2 * TAB_PAD;
  const named = tabs.length > 3 || (width > 0 && Math.max(...letters) * TAB_TEXT > room / tabs.length);
  const all = letters.reduce((sum, w) => sum + w, 0);
  const fontSize = named && width > 0 ? Math.max(TAB_LEAST, Math.min(TAB_TEXT, room / all)) : TAB_TEXT;
  return (
    <View
      accessibilityRole="tablist"
      accessibilityLabel={label}
      onLayout={(e) => setWidth(e.nativeEvent.layout.width)}
      style={[styles.tabs, style]}>
      {tabs.map((tab) => {
        const on = tab.id === value;
        return (
          <Pressable
            key={tab.id}
            accessibilityRole="tab"
            accessibilityState={{ selected: on }}
            hitSlop={{ top: 4, bottom: 4 }}
            onPress={() => onChange(tab.id)}
            style={[styles.tab, named ? styles.tabNamed : styles.tabEven, on && styles.tabOn]}>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.tabLabel, { fontSize }, on && styles.tabLabelOn]}>
              {tab.label}
            </Text>
          </Pressable>
        );
      })}
    </View>
  );
}

/** A choice in a row of chips, 36 tall, tinted `accent` with an edge when chosen. */
export function Chip({
  label,
  on,
  disabled,
  onPress,
  onLayout,
  style,
}: {
  label: string;
  on: boolean;
  disabled?: boolean;
  onPress: () => void;
  onLayout?: (e: LayoutChangeEvent) => void;
  style?: StyleProp<ViewStyle>;
}) {
  return (
    <Pressable
      accessibilityRole="radio"
      accessibilityState={{ selected: on, disabled }}
      disabled={disabled}
      hitSlop={{ top: 4, bottom: 4 }}
      onPress={onPress}
      onLayout={onLayout}
      style={[styles.chip, choice.chip, on && choice.on, disabled && styles.off, style]}>
      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.chipLabel, choice.label, on && choice.labelOn]}>
        {label}
      </Text>
    </Pressable>
  );
}

/**
 * A sideways row of whole items (`WholeRow`) as wide as the panel, with `label` at its left and its items at the right
 * when they fit. It opens where the child is that has `reveal` as its `onLayout`.
 */
export function SideRow({
  label,
  inset: own,
  gap,
  onView,
  children,
}: {
  label?: string;
  inset?: number;
  gap?: number;
  onView?: (first: number, last: number) => void;
  children: (reveal: () => void) => ReactNode;
}) {
  const edge = usePanelEdge();
  const inset = own ?? edge;
  const row = (
    <WholeRow
      gap={gap}
      inset={inset}
      insetLeft={label ? 0 : inset}
      align={label ? 'flex-end' : 'flex-start'}
      chosen={isRevealed}
      onView={onView}
      style={[styles.sideItems, label ? { flex: 1, marginRight: -inset } : { marginHorizontal: -inset }]}>
      {children(reveal)}
    </WholeRow>
  );
  if (!label) return row;
  return (
    <View style={styles.sideRow}>
      <Text numberOfLines={2} maxFontSizeMultiplier={FIXED_TEXT} style={styles.sideLabel}>
        {label}
      </Text>
      {row}
    </View>
  );
}

const reveal = () => {};
const isRevealed = (item: ReactNode) => isValidElement<{ onLayout?: unknown }>(item) && item.props.onLayout === reveal;

/** Chips to choose one of `items` from, in a labelled row that shows the chosen one. */
export function ChipRow<T>({
  label,
  items,
  current,
  disabled,
  onPick,
}: {
  label: string;
  items: readonly { id: T; label: string }[];
  current: T | null;
  disabled?: boolean;
  onPick: (id: T) => void;
}) {
  return (
    <SideRow label={label}>
      {(reveal) =>
        items.map((item) => (
          <Chip
            key={item.label}
            label={item.label}
            on={item.id === current}
            disabled={disabled}
            onPress={() => onPick(item.id)}
            onLayout={item.id === current ? reveal : undefined}
          />
        ))
      }
    </SideRow>
  );
}

/** A row of `Action`s as wide as a full panel. */
export const Actions = ({ children }: { children: ReactNode }) => (
  <WholeRow inset={FULL_EDGE} style={styles.actionRow}>
    {children}
  </WholeRow>
);

/** Something a full panel does at once, with what it comes to as `detail`; `why` it cannot now is said when pressed. */
export function Action({
  label,
  detail,
  Icon,
  trailing,
  main,
  why,
  busy,
  expanded,
  onPress,
}: {
  label: string;
  detail?: string;
  Icon: LucideIcon;
  /** The icon follows the label, as on what opens choices. */
  trailing?: boolean;
  /** The one the panel is for. */
  main?: boolean;
  why?: string | null;
  busy?: boolean;
  expanded?: boolean;
  onPress: () => void;
}) {
  const icon = busy ? (
    <ActivityIndicator size="small" color={color.fg} />
  ) : (
    <Icon size={14} color={main ? '#fff' : trailing ? color.muted : color.accent} />
  );
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={detail ? `${label}, ${detail}` : label}
      accessibilityHint={why ?? undefined}
      accessibilityState={{ disabled: !!why || busy, busy, expanded }}
      disabled={busy && !why}
      hitSlop={{ top: 6, bottom: 6 }}
      onPress={() => (why ? sayWhy(why) : onPress())}
      style={[styles.action, main && styles.actionMain, !!why && styles.off]}>
      {!trailing && icon}
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.actionLabel}>
        {label}
      </Text>
      {!!detail && (
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.actionDetail}>
          {detail}
        </Text>
      )}
      {trailing && icon}
    </Pressable>
  );
}

/** What is wrong, in a line of a panel, with what can be done about it. */
export function Note({ text, action, onAction }: { text: string; action?: string; onAction?: () => void }) {
  return (
    <View accessibilityRole="alert" style={styles.note}>
      <TriangleAlert size={16} color={color.warn} />
      <Text style={styles.noteText}>{text}</Text>
      {action && (
        <Pressable accessibilityRole="button" hitSlop={14} onPress={onAction}>
          <Text style={styles.noteAction}>{action}</Text>
        </Pressable>
      )}
    </View>
  );
}

/** A row that names what it opens and what is chosen there. */
export function Option({ label, value, onPress }: { label: string; value: string; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={`${label}, ${value}`} onPress={onPress} style={styles.option}>
      <Text style={styles.optionLabel}>{label}</Text>
      <View style={[styles.value, styles.optionValue]}>
        <Text numberOfLines={1} style={[styles.valueLabel, styles.optionValue]}>
          {value}
        </Text>
        <ChevronRight size={14} color={color.muted} />
      </View>
    </Pressable>
  );
}

/** A suggestion about a sentence: its words show the sentence in the video, its tick says whether to use it. */
export function TickRow({
  text,
  detail,
  on,
  onToggle,
  onPress,
}: {
  text: string;
  detail: string;
  on: boolean;
  onToggle: () => void;
  onPress: () => void;
}) {
  return (
    <View style={styles.tickRow}>
      <Pressable
        accessibilityRole="checkbox"
        accessibilityLabel={text}
        accessibilityState={{ checked: on }}
        hitSlop={10}
        onPress={onToggle}
        style={[styles.tick, on && styles.tickOn]}>
        {on && <Check size={14} color="#fff" strokeWidth={3} />}
      </Pressable>
      <Pressable accessibilityRole="button" accessibilityHint="Shows this sentence" onPress={onPress} style={styles.sentence}>
        <Text numberOfLines={2} style={[styles.tickText, !on && styles.tickTextOff]}>
          {text}
        </Text>
        <Text style={styles.tickDetail}>{detail}</Text>
      </Pressable>
    </View>
  );
}

/** Why the panel's controls are off, in one line. */
export function LockNote({ reason }: { reason: string | null }) {
  return reason ? <Text style={styles.lock}>{reason}</Text> : null;
}

let drags = 0;
/** How soon after one swipe of a screen reader the next one still belongs to the same edit. */
const STEPS_MS = 4000;

/**
 * A labelled slider that shows each value as it moves (`onMove`) and keeps the last one when let go (`onDone`), with
 * a key of its own per drag, so a drag is one edit. Values are multiples of `step`. Tapping the value types it.
 */
export function SliderRow({
  label,
  value,
  min,
  max,
  step = 1,
  mixed,
  disabled,
  tint,
  onMove,
  onDone,
  format = String,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  /** Several clips differ in it: it says so until it is moved. */
  mixed?: boolean;
  disabled?: boolean;
  /** A CSS gradient of what it changes, drawn as its track. */
  tint?: string;
  format?: (value: number) => string;
  onMove?: (value: number) => void;
  onDone: (value: number, key: string) => void;
}) {
  const [drag, setDrag] = useState<number | null>(null);
  const key = useRef('');
  const steps = useRef({ key: '', at: 0 });
  const shown = drag ?? value;
  const said = mixed && drag === null ? 'Mixed' : format(shown);
  const near = (v: number) => Number((Math.round(Math.min(max, Math.max(min, v)) / step) * step).toFixed(6));
  const at = (share: number) => near(min + share * (max - min));
  const type = () => promptNumber(label, said, { min, max, format }, (typed) => onDone(near(typed), `slider:${label}:${++drags}`));
  return (
    <View style={[styles.sliderRow, disabled && styles.off]}>
      <Text numberOfLines={2} maxFontSizeMultiplier={FIXED_TEXT} style={styles.sliderLabel}>
        {label}
      </Text>
      <View style={styles.slider}>
        <Slider
          label={label}
          knob={22}
          disabled={disabled}
          text={said}
          tint={tint}
          origin={min < 0 && max > 0 ? -min / (max - min) : 0}
          step={Math.max(step / (max - min), 0.02)}
          value={(shown - min) / (max - min)}
          onChange={(share) => {
            if (drag === null) key.current = `slider:${label}:${++drags}`;
            setDrag(at(share));
            onMove?.(at(share));
          }}
          onDone={(share) => {
            setDrag(null);
            onDone(at(share), key.current);
          }}
          onStep={(share) => {
            const { key, at: last } = steps.current;
            const now = Date.now();
            steps.current = { key: now - last < STEPS_MS ? key : `slider:${label}:${++drags}`, at: now };
            onDone(at(share), steps.current.key);
          }}
        />
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${label}, ${said}`}
        accessibilityHint="Types a value"
        disabled={disabled}
        hitSlop={10}
        onPress={type}
        style={styles.sliderValue}>
        <Text numberOfLines={1} adjustsFontSizeToFit minimumFontScale={0.8} maxFontSizeMultiplier={FIXED_TEXT} style={styles.sliderValueText}>
          {said}
        </Text>
      </Pressable>
    </View>
  );
}

/** The hues of the colour wheel, each a slice that reaches a little under the next one, so no line shows between them. */
const SLICES = Array.from({ length: 24 }, (_, i) => {
  const at = (step: number) => {
    const angle = (step / 24) * 2 * Math.PI;
    return `${(13 + 13 * Math.sin(angle)).toFixed(2)} ${(13 - 13 * Math.cos(angle)).toFixed(2)}`;
  };
  return { d: `M13 13L${at(i)}A13 13 0 0 1 ${at(i + 1.2)}Z`, fill: toHex({ h: i * 15, s: 0.85, v: 1 }) };
});

const Wheel = () => (
  <Svg width={26} height={26}>
    {SLICES.map((slice) => (
      <Path key={slice.fill} {...slice} />
    ))}
  </Svg>
);

/**
 * A labelled row of colours, the chosen one inside a white ring, that ends with any other colour. `onPick` gets the
 * same `key` for every colour of one visit to the picker, so the visit is one edit; `onMove` shows a colour before it.
 * With `none` the row starts with None, for what can be without a colour.
 */
export function ColorRow({
  label,
  colors,
  value,
  none,
  disabled,
  onMove,
  onPick,
}: {
  label: string;
  colors: readonly string[];
  value: string | null;
  none?: { on: boolean; onPick: () => void };
  disabled?: boolean;
  onMove?: (color: string) => void;
  onPick: (color: string, key?: string) => void;
}) {
  const now = value?.toLowerCase() ?? null;
  const own = now !== null && !colors.some((c) => c.toLowerCase() === now);
  return (
    <SideRow label={label}>
      {(reveal) => (
        <>
          {none && <Chip label="None" on={none.on} disabled={disabled} onPress={none.onPick} />}
          {colors.map((c) => {
            const on = c.toLowerCase() === now;
            return (
              <Pressable
                key={c}
                accessibilityRole="radio"
                accessibilityLabel={`${label} ${c}`}
                accessibilityState={{ selected: on, disabled }}
                disabled={disabled}
                hitSlop={5}
                onPress={() => onPick(c)}
                onLayout={on ? reveal : undefined}
                style={[styles.color, on && styles.colorOn, disabled && styles.off]}>
                <View style={[styles.colorFill, on && styles.colorFillOn, { backgroundColor: c }]} />
              </Pressable>
            );
          })}
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`${label}, another color`}
            accessibilityState={{ selected: own, disabled }}
            disabled={disabled}
            hitSlop={5}
            onPress={() => pickColor({ title: label, value: now ?? '#ffffff', onMove, onDone: onPick })}
            onLayout={own ? reveal : undefined}
            style={[styles.color, own && styles.colorOn, disabled && styles.off]}>
            {own ? <View style={[styles.colorFill, styles.colorFillOn, { backgroundColor: now! }]} /> : <Wheel />}
          </Pressable>
        </>
      )}
    </SideRow>
  );
}

/** Several sliders in the room of one: the chips pick which of them shows. */
export function SliderChoice({ sliders }: { sliders: ComponentProps<typeof SliderRow>[] }) {
  const [label, setLabel] = useState(sliders[0].label);
  const shown = sliders.find((s) => s.label === label) ?? sliders[0];
  return (
    <>
      <SideRow>
        {(reveal) =>
          sliders.map((s) => (
            <Chip
              key={s.label}
              label={s.label}
              on={s === shown}
              onPress={() => setLabel(s.label)}
              onLayout={s === shown ? reveal : undefined}
            />
          ))
        }
      </SideRow>
      <SliderRow key={shown.label} {...shown} />
    </>
  );
}

/** What a panel shows under its tabs. It scrolls on a screen where `rest`, the height of the preview and of the panel's
 * other parts, leaves too little room for it. */
export function PanelBody({ rest, children }: { rest: number; children: ReactNode }) {
  const { height } = useRoom();
  const edge = usePanelEdge();
  if (usePanelSlot()) return <View style={styles.panelBodyContent}>{children}</View>;
  return (
    <ScrollView
      bounces={false}
      keyboardShouldPersistTaps="handled"
      showsVerticalScrollIndicator={false}
      style={[styles.panelBody, { marginHorizontal: -edge, maxHeight: Math.max(BODY_MIN, height - rest) }]}
      contentContainerStyle={[styles.panelBodyContent, { paddingHorizontal: edge }]}>
      {children}
    </ScrollView>
  );
}

/**
 * Room under a panel for the keyboard: as tall as the part of the keyboard that would cover the panel, so the panel
 * sits right on it.
 */
export function KeyboardRoom() {
  const { height } = useRoom();
  const slot = usePanelSlot();
  const shown = useKeyboardHeight();
  const keyboard = slot ? 0 : shown;
  const ref = useRef<ComponentRef<typeof View>>(null);
  const [below, setBelow] = useState<number | null>(null);
  useEffect(() => {
    if (keyboard === 0) setBelow(null);
    else ref.current?.measureInWindow((_x, y) => setBelow((was) => was ?? height - y));
  }, [keyboard, height]);
  return <View ref={ref} style={{ height: below === null ? 0 : Math.max(0, keyboard - below) }} />;
}

/** Three rows of a panel. */
const BODY_MIN = 116;
/** The sides of a full panel, which takes the timeline's place too. */
const FULL_EDGE = 20;
const LABEL = 88;
const TAB_TEXT = 13;
const TAB_LEAST = 9;
const TAB_GAP = 2;
const TAB_PAD = 3;
/** The width of a letter of a tab's name, in its font's size. */
const LETTER = 0.56;

/** Dark enough that the timeline lanes under a panel do not show through it. */
const PANEL_TINT = '#222226d9';
const PANEL_SHADOW = '0px 10px 28px #000000a0';

const styles = StyleSheet.create({
  hundredths: { color: color.muted },
  floating: { position: 'absolute', left: 12, right: 12 },
  above: { width: '100%' },
  slot: { borderRadius: 28, overflow: 'hidden' },
  slotHead: { paddingTop: 12, paddingHorizontal: DOCK_EDGE, paddingBottom: 8 },
  slotBody: { flex: 1 },
  slotContent: { paddingTop: 2, paddingHorizontal: DOCK_EDGE, paddingBottom: 14 },
  low: { flexGrow: 0, marginHorizontal: -DOCK_EDGE },
  lowContent: { paddingHorizontal: DOCK_EDGE },
  solid: { backgroundColor: color.panel, borderTopColor: color.hairline, borderTopWidth: 1 },
  content: { paddingVertical: 12, paddingHorizontal: EDGE },
  dockContent: { paddingTop: 12, paddingHorizontal: DOCK_EDGE, paddingBottom: 14 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 30 },
  title: { flexShrink: 1, color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  detail: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 12 },
  detailMono: { fontFamily: font.mono },
  detailEnd: { textAlign: 'right' },
  panelBody: { flexGrow: 0 },
  panelBodyContent: { gap: 10 },
  check: { width: 30, height: 30, borderRadius: 15, backgroundColor: '#ffffff', alignItems: 'center', justifyContent: 'center' },
  tabs: { minHeight: 32, flexDirection: 'row', backgroundColor: '#ffffff0d', borderRadius: 9, padding: TAB_GAP, gap: TAB_GAP },
  tab: {
    paddingHorizontal: TAB_PAD,
    borderRadius: 7,
    borderTopWidth: 1,
    borderColor: 'transparent',
    alignItems: 'center',
    justifyContent: 'center',
  },
  /** Among many or in a narrow panel, each as wide as its name needs, so a long one stays whole. */
  tabNamed: { flexGrow: 1, flexShrink: 1 },
  tabEven: { flex: 1 },
  tabOn: { backgroundColor: '#ffffff26', borderColor: '#ffffff1a' },
  tabLabel: { color: color.muted, fontFamily: font.medium, fontSize: TAB_TEXT },
  tabLabelOn: { color: color.fg, fontFamily: font.semibold },
  chip: { minHeight: 36, paddingHorizontal: 14, borderRadius: 18, justifyContent: 'center' },
  chipLabel: { fontFamily: font.medium, fontSize: 12 },
  sideRow: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingLeft: 2 },
  sideLabel: { minWidth: LABEL, color: color.muted, fontFamily: font.regular, fontSize: 14 },
  sideItems: { paddingVertical: 4 },
  lock: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  off: { opacity: 0.4 },
  color: { width: 30, height: 30, marginHorizontal: 1, borderRadius: 15, alignItems: 'center', justifyContent: 'center' },
  colorOn: { borderWidth: 2, borderColor: '#fff' },
  colorFill: { width: 26, height: 26, borderRadius: 13, borderWidth: 1, borderColor: color.rim },
  colorFillOn: { width: 20, height: 20, borderRadius: 10, borderWidth: 0 },
  actionRow: { marginHorizontal: -FULL_EDGE, paddingVertical: 4 },
  action: {
    height: 32,
    borderRadius: 16,
    paddingHorizontal: 12,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: color.raised,
  },
  actionMain: { backgroundColor: color.accentStrong },
  actionLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  actionDetail: { flexShrink: 1, color: color.fg, opacity: 0.8, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  note: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 28 },
  noteText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  noteAction: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  option: { height: 44, paddingHorizontal: 2, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 10 },
  optionValue: { flexShrink: 1 },
  optionLabel: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
  value: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  valueLabel: { color: color.muted, fontFamily: font.regular, fontSize: 14 },
  tickRow: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingVertical: 6 },
  tick: {
    width: 24,
    height: 24,
    borderRadius: 12,
    borderWidth: 1.5,
    borderColor: color.muted,
    alignItems: 'center',
    justifyContent: 'center',
  },
  tickOn: { backgroundColor: color.accentStrong, borderColor: color.accentStrong },
  sentence: { flex: 1, gap: 2 },
  tickText: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
  tickTextOff: { color: color.muted },
  tickDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  sliderRow: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 28, paddingLeft: 2 },
  sliderLabel: { width: LABEL, color: color.muted, fontFamily: font.regular, fontSize: 14 },
  slider: { flex: 1 },
  sliderValue: {
    ...field.box,
    width: 58,
    minHeight: 28,
    borderRadius: 8,
    justifyContent: 'center',
    paddingHorizontal: 6,
  },
  sliderValueText: { textAlign: 'right', color: color.fg, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
});
