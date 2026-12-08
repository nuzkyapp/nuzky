import { ArrowDownToLine, Blend, Crop, Move, ScanFace } from 'lucide-react-native';
import { useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { edit, latestJob, message, useEngine } from '../../engine';
import { getPersonModel } from '../../models';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { PanelTabs, SliderRow } from '../parts';
import { MAIN_TRACK, select, useLock } from '../state';
import type { Item, ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';
import { CropPanel } from './Crop';

type Media = Extract<Clip['content'], { type: 'media' }>;
type Transform = Media['transform'];
type AnimationKind = NonNullable<Clip['animIn']>['kind'];

const media = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/** Square, rounded as a picture in picture, and round: the corner radius as a share of half the shorter side. */
const SHAPES = [
  { radius: 0, label: 'Square', glyph: 2 },
  { radius: 0.15, label: 'Rounded', glyph: 7 },
  { radius: 1, label: 'Round', glyph: 14 },
];

function LookPanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const content = media(item.clip);
  if (!content) return null;
  const { transform } = content;
  const radius = content.shape?.radius ?? 0;
  const setShape = (r: number) =>
    edit([
      {
        type: 'updateClip',
        clipId: item.clip.id,
        shape: { borderWidth: 0, borderColor: '#ffffff', shadow: 0, ...content.shape, radius: r },
      },
    ]).catch(fail);
  return (
    <ToolPanel title="Look" done={false}>
      <SliderRow
        label="Opacity"
        value={Math.round(transform.opacity * 100)}
        min={0}
        max={100}
        disabled={!!lock}
        format={(v) => `${v} %`}
        onDone={(v) => edit([{ type: 'updateClip', clipId: item.clip.id, transform: { ...transform, opacity: v / 100 } }]).catch(fail)}
      />
      <View style={styles.row}>
        <Text style={styles.label}>Shape</Text>
        {SHAPES.map((shape) => {
          const on = Math.abs(radius - shape.radius) < 0.01;
          return (
            <Pressable
              key={shape.label}
              accessibilityRole="radio"
              accessibilityLabel={shape.label}
              accessibilityState={{ selected: on, disabled: !!lock }}
              disabled={!!lock}
              onPress={() => setShape(shape.radius)}
              style={[styles.shape, on && styles.shapeOn, lock && styles.disabled]}>
              <View style={[styles.glyph, { borderRadius: shape.glyph, borderColor: on ? color.accent : color.fg }]} />
            </Pressable>
          );
        })}
      </View>
    </ToolPanel>
  );
}

const ANIMATIONS: { kind: AnimationKind | null; label: string }[] = [
  { kind: null, label: 'None' },
  { kind: 'fade', label: 'Fade' },
  { kind: 'zoomIn', label: 'Zoom in' },
  { kind: 'zoomOut', label: 'Zoom out' },
  { kind: 'slideUp', label: 'Slide up' },
  { kind: 'slideDown', label: 'Slide down' },
  { kind: 'slideLeft', label: 'Slide left' },
  { kind: 'slideRight', label: 'Slide right' },
  { kind: 'pop', label: 'Pop' },
];

function AnimationPanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const [slot, setSlot] = useState<'in' | 'out'>('in');
  const current = slot === 'in' ? item.clip.animIn : item.clip.animOut;
  const durationUs = Math.min(current?.durationUs ?? 500_000, Math.max(100_000, Math.floor(item.clip.durationUs / 2)));
  const pick = (kind: AnimationKind | null) =>
    edit([{ type: 'setAnimation', clipId: item.clip.id, slot, animation: kind ? { kind, durationUs } : null }]).catch(fail);
  return (
    <ToolPanel title="Animation" done={false}>
      <PanelTabs
        label="When"
        value={slot}
        onChange={setSlot}
        tabs={[
          { id: 'in', label: 'In' },
          { id: 'out', label: 'Out' },
        ]}
      />
      <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.chips}>
        {ANIMATIONS.map(({ kind, label }) => {
          const on = (current?.kind ?? null) === kind;
          return (
            <Pressable
              key={label}
              accessibilityRole="radio"
              accessibilityState={{ selected: on, disabled: !!lock }}
              disabled={!!lock}
              onPress={() => pick(kind)}
              style={[styles.chip, on && styles.chipOn, lock && styles.disabled]}>
              <Text style={[styles.chipLabel, on && styles.chipLabelOn]}>{label}</Text>
            </Pressable>
          );
        })}
      </ScrollView>
    </ToolPanel>
  );
}

type Background = NonNullable<Media['background']>;

const backgroundOf = (clip: Clip): Background => media(clip)?.background ?? { type: 'none' };

/** The blur and the colour the desktop's Background starts with. */
const BEHIND: Record<'blur' | 'color', Background> = { blur: { type: 'blur', strength: 0.5 }, color: { type: 'color', color: '#1c1c1e' } };
const COLORS = ['#1c1c1e', '#000000', '#ffffff', '#ffd400', '#ff453a', '#2997ff', '#30d158'];

/** Cuts the person out of the overlay and blurs or colours what was behind them. The person is found once per file. */
function CutOutPanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { cellular } = useOnline();
  const getting = useEngine(latestJob('vision-models'));
  const finding = useEngine(latestJob('matte'));
  const background = backgroundOf(item.clip);
  const set = async (next: Background, key?: string) => {
    try {
      if (next.type !== 'none' && !(await getPersonModel(cellular))) return;
      await edit([{ type: 'updateClip', clipId: item.clip.id, background: next }], key);
    } catch (e) {
      fail(e);
    }
  };
  const job = [getting, finding].find((j) => j && !j.done);
  const failed = background.type !== 'none' && finding?.done && finding.error && !finding.cancelled;
  const detail = job
    ? `${job.phase ?? 'Finding the person'} · ${Math.round((job.progress ?? 0) * 100)} %`
    : failed
      ? 'The person was not found'
      : undefined;
  return (
    <ToolPanel
      title="Cut out"
      detail={detail}
      done={false}
      right={
        job === finding && job ? (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Stop finding the person"
            hitSlop={8}
            onPress={() => set({ type: 'none' })}>
            <Text style={styles.stop}>Stop</Text>
          </Pressable>
        ) : undefined
      }>
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.cutOut, lock && styles.disabled]}>
        <PanelTabs
          label="Behind the person"
          value={background.type === 'image' ? 'none' : background.type}
          onChange={(type) => type !== background.type && set(type === 'none' ? { type } : BEHIND[type])}
          tabs={[
            { id: 'none', label: 'Off' },
            { id: 'blur', label: 'Blur' },
            { id: 'color', label: 'Color' },
          ]}
        />
        {background.type === 'blur' && (
          <SliderRow
            label="Strength"
            value={Math.round(background.strength * 100)}
            min={5}
            max={100}
            format={(v) => `${v} %`}
            onDone={(v, key) => set({ type: 'blur', strength: v / 100 }, key)}
          />
        )}
        {background.type === 'color' && (
          <View style={styles.row}>
            {COLORS.map((c) => (
              <Pressable
                key={c}
                accessibilityRole="radio"
                accessibilityLabel={`Color ${c}`}
                accessibilityState={{ selected: background.color === c }}
                onPress={() => set({ type: 'color', color: c })}
                style={[styles.swatch, background.color === c && styles.swatchOn]}>
                <View style={[styles.swatchFill, { backgroundColor: c }]} />
              </Pressable>
            ))}
          </View>
        )}
      </View>
    </ToolPanel>
  );
}

async function toMain({ clip }: Item) {
  await edit([{ type: 'moveClip', clipId: clip.id, trackId: MAIN_TRACK, startUs: clip.startUs }]);
  select({ trackId: MAIN_TRACK, clipId: clip.id });
}

export const OVERLAY_TOOLS: ItemTool[] = [
  { id: 'look', label: 'Look', Icon: Blend, kinds: ['overlay'], when: ({ clip }) => !!media(clip), Panel: LookPanel },
  { id: 'overlayCrop', label: 'Crop', Icon: Crop, kinds: ['overlay'], when: ({ clip }) => !!media(clip), Panel: CropPanel },
  { id: 'animation', label: 'Animation', Icon: Move, kinds: ['overlay'], when: ({ clip }) => !!media(clip), Panel: AnimationPanel },
  {
    id: 'cutOut',
    label: 'Cut out',
    Icon: ScanFace,
    kinds: ['overlay'],
    when: ({ clip }) => !!media(clip),
    useOn: ({ clip }) => backgroundOf(clip).type !== 'none',
    Panel: CutOutPanel,
  },
];

export const OVERLAY_ACTIONS: ItemTool[] = [
  { id: 'toMain', label: 'To main', Icon: ArrowDownToLine, kinds: ['overlay'], when: ({ clip }) => !!media(clip), run: toMain },
];

/** Where an overlay sits in the preview, in the preview's own points, for its selection box. */
export function overlayRect(project: Project, clip: Clip, box: { width: number; height: number }) {
  const content = media(clip);
  const asset = content && project.assets.find((a) => a.id === content.assetId);
  if (!content || !asset || !asset.width || !asset.height) return null;
  const { width: cw, height: ch } = project.canvas;
  const k = Math.min(box.width / cw, box.height / ch);
  const t: Transform = content.transform;
  const fit = Math.min(cw / asset.width, ch / asset.height) * t.scale;
  const crop = t.crop ?? { left: 0, top: 0, right: 0, bottom: 0 };
  const w = asset.width * fit * (1 - crop.left - crop.right);
  const h = asset.height * fit * (1 - crop.top - crop.bottom);
  const cx = cw / 2 + t.x * cw + ((crop.left - crop.right) / 2) * asset.width * fit;
  const cy = ch / 2 + t.y * ch + ((crop.top - crop.bottom) / 2) * asset.height * fit;
  const left = (box.width - cw * k) / 2 + (cx - w / 2) * k;
  const top = (box.height - ch * k) / 2 + (cy - h / 2) * k;
  return { left, top, width: w * k, height: h * k, rotation: t.rotation };
}

/** The selected overlay's frame in the preview: a white outline with a handle at each corner. */
export function OverlayBox({ rect }: { rect: NonNullable<ReturnType<typeof overlayRect>> }) {
  const corners = [
    { left: -5, top: -5 },
    { right: -5, top: -5 },
    { left: -5, bottom: -5 },
    { right: -5, bottom: -5 },
  ];
  return (
    <View
      pointerEvents="none"
      style={[
        styles.box,
        { left: rect.left, top: rect.top, width: rect.width, height: rect.height, transform: [{ rotate: `${rect.rotation}deg` }] },
      ]}>
      {corners.map((corner, i) => (
        <View key={i} style={[styles.handle, corner]} />
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  label: { width: 72, color: color.fg, fontFamily: font.regular, fontSize: 13 },
  shape: {
    flex: 1,
    height: 40,
    borderRadius: 10,
    backgroundColor: color.raised,
    borderWidth: 1.5,
    borderColor: 'transparent',
    alignItems: 'center',
    justifyContent: 'center',
  },
  shapeOn: { backgroundColor: '#2997ff26', borderColor: color.accent },
  glyph: { width: 20, height: 20, borderWidth: 1.5 },
  disabled: { opacity: 0.35 },
  cutOut: { gap: 12 },
  stop: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  swatch: { width: 36, height: 36, borderRadius: 18, borderWidth: 2, borderColor: 'transparent', padding: 3 },
  swatchOn: { borderColor: color.accent },
  swatchFill: { flex: 1, borderRadius: 14, borderWidth: StyleSheet.hairlineWidth, borderColor: '#ffffff40' },
  chips: { gap: 8 },
  chip: { height: 30, borderRadius: 15, paddingHorizontal: 12, justifyContent: 'center', borderWidth: 1, borderColor: '#ffffff24' },
  chipOn: { backgroundColor: color.fg, borderColor: color.fg },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  chipLabelOn: { color: '#000' },
  box: { position: 'absolute', borderWidth: 1.5, borderColor: color.fg },
  handle: {
    position: 'absolute',
    width: 10,
    height: 10,
    borderRadius: 5,
    backgroundColor: '#fff',
    borderWidth: 1,
    borderColor: '#00000055',
  },
});
