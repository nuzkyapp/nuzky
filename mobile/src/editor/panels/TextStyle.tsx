import { Image } from 'expo-image';
import { Plus } from 'lucide-react-native';
import { useMemo, useRef, useState } from 'react';
import { Alert, Pressable, StyleSheet, Text, View } from 'react-native';

import { BOX_RADIUS, weightOf } from '../../../../src/lib/presets';
import {
  ALL_WEIGHTS,
  ARRIVE_FROM,
  BOX,
  DEFAULT_FONT,
  SHADOW,
  WEIGHT_NAMES,
  across,
  arriveFromPatch,
  boxColorPatch,
  boxOpacity,
  boxOpacityPatch,
  nearestWeight,
  shadowPatch,
  sizeRange,
  wordFadePatch,
  type StylePatch,
} from '../../../../src/lib/textStyle';
import type { TextShadow } from '../../../../src/lib/types';
import { Switch } from '../controls';
import { color, font } from '../../theme';
import { useFontOwners } from '../../team/looks';
import { TeamMark } from '../../team/parts';
import { Chip, ChipRow, ColorRow, SideRow, SliderChoice, SliderRow } from '../parts';
import { addFont, useFontWeights, useFonts, useSamples, useTeamsFonts, type DrawnText, type Restyle, type TextStyle } from '../styles';
import { usePanelState } from '../state';

export const COLORS = ['#ffffff', '#000000', '#ffe14d', '#ff9f0a', '#ff453a', '#ff4fd8', '#2997ff', '#30d158'];

export type StylePart = 'font' | 'color' | 'letters' | 'box' | 'shadow';

/** The parts of a text's style, each a screenful for a thumb. */
export const STYLE_PARTS: { id: StylePart; label: string }[] = [
  { id: 'font', label: 'Font' },
  { id: 'color', label: 'Color' },
  { id: 'letters', label: 'Letters' },
  { id: 'box', label: 'Box' },
  { id: 'shadow', label: 'Shadow' },
];

export type StyleProps = Restyle & {
  /** The texts the controls change, the one they show first. */
  texts: DrawnText[];
  /** The `canvasUnit` of the picture the texts are on: sizes are its pixels. */
  unit: number;
  /** The largest size they are drawn at, times `unit`, when not the timeline's. */
  maxSize?: number;
  /** They are on a still picture, where no letter comes in. */
  still?: boolean;
};

/** Every control of a text's style, its parts chosen by the chips on top. */
export function StyleControls(props: StyleProps) {
  const [part, setPart] = usePanelState<StylePart>('textStyle.part', 'font');
  return (
    <>
      <SideRow>
        {(reveal) =>
          STYLE_PARTS.map(({ id, label }) => (
            <Chip key={id} label={label} on={id === part} onPress={() => setPart(id)} onLayout={id === part ? reveal : undefined} />
          ))
        }
      </SideRow>
      <StyleRows part={part} {...props} />
    </>
  );
}

/** The controls of one part of a text's style, for a panel that has the parts among its own tabs. */
export function StyleRows({ part, ...props }: StyleProps & { part: StylePart }) {
  const { texts, unit, still, onMove, onChange } = props;
  if (texts.length === 0) return null;
  const [{ style }] = texts;
  const { differ, all } = across(
    style,
    texts.map((t) => t.style),
  );
  const slider = (
    label: string,
    value: number,
    [min, max]: [number, number],
    mixed: boolean,
    change: (v: number) => StylePatch,
    format: (v: number) => string = percent,
    step = 1,
  ) => ({
    ...{ label, value, min, max, step, mixed, format },
    onMove: (v: number) => onMove(change(v)),
    onDone: (v: number, key: string) => onChange(change(v), key),
  });
  const colors = (
    label: string,
    get: (s: TextStyle) => string | null | undefined,
    change: (c: string) => StylePatch,
    none?: { on: boolean; patch: StylePatch },
    own = COLORS,
  ) => (
    <ColorRow
      label={label}
      colors={own}
      value={differ(get) ? null : (get(style) ?? null)}
      none={none && { on: none.on, onPick: () => onChange(none.patch) }}
      onMove={(c) => onMove(change(c))}
      onPick={(c, key) => onChange(change(c), key)}
    />
  );

  if (part === 'font') return <FontRows {...props} />;
  if (part === 'color')
    return (
      <>
        {colors(
          'Color',
          (s) => s.color,
          (c) => ({ color: c }),
        )}
        <SliderRow
          {...slider(
            'Outline',
            style.strokeWidth,
            [0, 20 * unit],
            differ((s) => s.strokeWidth),
            (v) => ({ strokeWidth: v }),
            String,
            0.5,
          )}
        />
        {all((s) => s.strokeWidth > 0) &&
          colors(
            'Outline color',
            (s) => s.strokeColor,
            (c) => ({ strokeColor: c }),
          )}
      </>
    );
  if (part === 'letters')
    return (
      <>
        <ChipRow
          label="Case"
          items={CASES}
          current={differ((s) => s.letterCase ?? 'none') ? null : (style.letterCase ?? 'none')}
          onPick={(letterCase) => onChange({ letterCase })}
        />
        <ChipRow
          label="Alignment"
          items={ALIGNS}
          current={differ((s) => s.align ?? 'center') ? null : (style.align ?? 'center')}
          onPick={(align) => onChange({ align })}
        />
        <SliderRow
          {...slider(
            'Letter spacing',
            Math.round((style.letterSpacing ?? 0) * 100),
            [-50, 200],
            differ((s) => s.letterSpacing ?? 0),
            (v) => ({ letterSpacing: v / 100 }),
          )}
        />
        <SliderRow
          {...slider(
            'Line spacing',
            Math.round((style.lineSpacing ?? 0) * 100),
            [-60, 300],
            differ((s) => s.lineSpacing ?? 0),
            (v) => ({ lineSpacing: v / 100 }),
          )}
        />
        {!still &&
          colors(
            'Letters sharpen from',
            (s) => s.arriveFrom,
            arriveFromPatch,
            { on: all((s) => !s.arriveFrom), patch: { arriveFrom: null } },
            [ARRIVE_FROM, ...COLORS],
          )}
        {!still && (
          <Switch
            label="Words fade in"
            on={texts.map((t) => !!t.style.wordFade)}
            onChange={(on) => onChange(wordFadePatch(on), 'wordFade')}
          />
        )}
      </>
    );
  if (part === 'box') {
    const box = all((s) => s.background !== null) ? (style.background ?? BOX) : null;
    return (
      <>
        {colors('Box', (s) => s.background?.slice(0, 7), boxColorPatch, {
          on: all((s) => s.background === null),
          patch: { background: null },
        })}
        {box !== null && (
          <>
            <SliderRow
              {...slider(
                'Opacity',
                Math.round(boxOpacity(box) * 100),
                [0, 100],
                differ((s) => s.background && Math.round(boxOpacity(s.background) * 100)),
                (v) => boxOpacityPatch(v / 100),
              )}
            />
            <SliderRow
              {...slider(
                'Corners',
                Math.round((style.boxRadius ?? BOX_RADIUS) * 100),
                [0, 100],
                differ((s) => s.boxRadius ?? BOX_RADIUS),
                (v) => ({ boxRadius: v / 100 }),
              )}
            />
          </>
        )}
      </>
    );
  }
  const shadow = all((s) => !!s.shadow) ? style.shadow : null;
  const shadowDiffers = (key: keyof TextShadow) => differ((s) => s.shadow?.[key]);
  return (
    <>
      {colors(
        'Shadow',
        (s) => s.shadow?.color,
        (c) => (s) => ({ shadow: { ...(s.shadow ?? SHADOW), color: c } }),
        { on: all((s) => !s.shadow), patch: { shadow: null } },
      )}
      {shadow && (
        <SliderChoice
          sliders={[
            slider('Opacity', Math.round(shadow.opacity * 100), [0, 100], shadowDiffers('opacity'), (v) =>
              shadowPatch({ opacity: v / 100 }),
            ),
            slider('Blur', Math.round(shadow.blur), [0, 100], shadowDiffers('blur'), (v) => shadowPatch({ blur: v })),
            slider(
              'Distance',
              Math.round(shadow.distance),
              [0, 100],
              shadowDiffers('distance'),
              (v) => shadowPatch({ distance: v }),
              String,
            ),
            slider(
              'Angle',
              Math.round(shadow.angle),
              [-180, 180],
              shadowDiffers('angle'),
              (v) => shadowPatch({ angle: v }),
              (v) => `${v}°`,
            ),
          ]}
        />
      )}
    </>
  );
}

const percent = (v: number) => `${v}%`;

const CASES = [
  { id: 'none', label: 'As typed' },
  { id: 'upper', label: 'CAPITALS' },
  { id: 'lower', label: 'lowercase' },
  { id: 'title', label: 'Each Word' },
] as const;

const ALIGNS = [
  { id: 'left', label: 'Left' },
  { id: 'center', label: 'Center' },
  { id: 'right', label: 'Right' },
] as const;

/** The font, the weights it has, and how big the text is drawn: its font size times its scale. */
function FontRows({ texts, unit, maxSize, onMove, onChange }: StyleProps) {
  const [{ style, scale }] = texts;
  const { differ } = across(
    style,
    texts.map((t) => t.style),
  );
  const fonts = differ((s) => s.fontFamily);
  const own = useFontWeights(style.fontFamily);
  // Each text draws the weight nearest the pick that its own font has.
  const weights = fonts ? ALL_WEIGHTS : own;
  const drawn = (t: DrawnText) => Math.round(t.style.fontSize * t.scale);
  const size = sizeRange(
    scale,
    texts.map((t) => t.scale),
    unit,
    maxSize,
  );
  return (
    <>
      <Fonts style={style} mixed={fonts} onPick={(fontFamily) => onChange({ fontFamily })} />
      <ChipRow
        label="Weight"
        items={weights.map((w) => ({ id: w, label: WEIGHT_NAMES[w] ?? String(w) }))}
        current={differ(weightOf) ? null : nearestWeight(weights, weightOf(style))}
        onPick={(fontWeight) => onChange({ fontWeight, bold: fontWeight >= 600 })}
      />
      <SliderRow
        label="Size"
        value={drawn(texts[0])}
        min={Math.ceil(size.min)}
        max={Math.floor(size.max)}
        mixed={texts.some((t) => drawn(t) !== drawn(texts[0]))}
        onMove={(v) => onMove(size.patch(v))}
        onDone={(v, key) => onChange(size.patch(v), key)}
      />
    </>
  );
}

const shortName = (family: string) => family.split(' ')[0];

/** The fonts the engine draws in, that of the text first, and Add font. */
function Fonts({ style, mixed, onPick }: { style: TextStyle; mixed?: boolean; onPick: (family: string) => void }) {
  const all = useFonts();
  const ofTeams = useTeamsFonts(all);
  const opened = useRef(style.fontFamily ?? DEFAULT_FONT).current;
  const { team, shared, own, others } = useFontOwners();
  const [ownShown, setOwnShown] = useState(false);
  const mine = useMemo(() => (team && all ? own.filter((f) => f !== opened && all.includes(f)) : []), [team, all, own, opened]);
  const folded = mine.length > 0 && !ownShown;
  const fonts = useMemo(() => {
    const rank = (f: string) => (f === opened ? 0 : shared.includes(f) ? 1 : mine.includes(f) ? 2 : 3);
    const offered = (f: string) => f === opened || shared.includes(f) || !ofTeams.includes(f);
    return all && all.filter((f) => offered(f) && (!folded || !mine.includes(f))).sort((a, b) => rank(a) - rank(b));
  }, [all, opened, shared, mine, folded, ofTeams]);
  /** Where one's own stand while they are folded: after the text's own font and the team's. */
  const ownAt = folded && fonts ? fonts.findIndex((f) => f !== opened && !shared.includes(f)) : -1;
  const samples = useSamples(
    fonts && fonts.map((family) => ['Aa', { fontFamily: family, fontSize: 60, color: '#f2f2f5', bold: true } as TextStyle]),
    60,
  );
  const current = style.fontFamily ?? DEFAULT_FONT;
  const missing = all && !all.includes(current) ? current : null;
  const ownTile = (
    <Pressable key="own" accessibilityRole="button" accessibilityLabel={`Show your ${mine.length} fonts`} onPress={() => setOwnShown(true)} style={styles.font}>
      <View style={[styles.fontSample, styles.center]}>
        <Text style={styles.ownCount}>{mine.length}</Text>
      </View>
      <Text numberOfLines={1} style={styles.fontName}>
        Your fonts
      </Text>
    </Pressable>
  );
  const other = team && !mixed && others.includes(current);
  const add = async () => {
    const why = await addFont();
    if (why) Alert.alert("Couldn't add the font", why);
  };
  return (
    <View style={styles.fonts}>
      {missing && (
        <Text style={styles.missing}>
          {missing} isn't on this phone, so it shows in Inter. Add the font file to draw it as on your computer.
        </Text>
      )}
      {other && (
        <Text style={styles.other}>
          This phone keeps its own version of {current}, so texts may look a little different than at others in {team.name}.
        </Text>
      )}
      <SideRow>
        {(reveal) => (
          <>
            {fonts?.map((family, i) => {
              const on = !mixed && family === current;
              const tile = (
                <Pressable
                  key={family}
                  accessibilityRole="radio"
                  accessibilityLabel={`Font ${family}`}
                  accessibilityState={{ selected: on }}
                  onPress={() => onPick(family)}
                  onLayout={on ? reveal : undefined}
                  style={[styles.font, on && styles.fontOn]}>
                  {samples[i] ? (
                    <Image source={{ uri: samples[i] }} cachePolicy="none" contentFit="contain" style={styles.fontSample} />
                  ) : (
                    <View style={styles.fontSample} />
                  )}
                  <Text numberOfLines={1} style={styles.fontName}>
                    {shortName(family)}
                  </Text>
                  {team && shared.includes(family) && (
                    <View style={styles.from}>
                      <TeamMark name={team.name} size={13} />
                    </View>
                  )}
                </Pressable>
              );
              return i === ownAt ? [ownTile, tile] : tile;
            })}
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Add a font"
              onPress={add}
              style={[styles.font, missing && styles.fontOn]}>
              <View style={[styles.fontSample, styles.center]}>
                <Plus size={18} color={color.fg} />
              </View>
              <Text numberOfLines={1} style={styles.fontName}>
                Add font
              </Text>
            </Pressable>
          </>
        )}
      </SideRow>
    </View>
  );
}

const styles = StyleSheet.create({
  fonts: { gap: 8 },
  missing: { color: color.warn, fontFamily: font.regular, fontSize: 12, lineHeight: 16 },
  other: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 16 },
  from: { position: 'absolute', top: 4, left: 4 },
  ownCount: { color: color.muted, fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'] },
  font: {
    height: 56,
    minWidth: 64,
    paddingHorizontal: 14,
    borderRadius: 10,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 2,
  },
  fontOn: { borderColor: color.accent },
  fontSample: { width: 44, height: 24 },
  fontName: { color: color.muted, fontFamily: font.regular, fontSize: 10, maxWidth: 80 },
  center: { alignItems: 'center', justifyContent: 'center' },
});
