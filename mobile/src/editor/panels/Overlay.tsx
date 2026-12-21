import { ArrowDownToLine, Blend, Crop, LayoutTemplate, Move, ScanFace } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { isPip, placedIn, rotated, splitsFor } from '../../../../src/lib/splitScreen';
import { edit, latestJob, message, useEngine } from '../../engine';
import { getPersonModel } from '../../models';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { ChipRow, PanelTabs, SliderRow } from '../parts';
import { MAIN_TRACK, select, useLock } from '../state';
import type { Item, ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';
import { CropPanel } from './Crop';
import { LayoutTile, type Cell } from './LayoutTile';
import { MyLayouts, SwapButton } from './Layouts';

type Media = Extract<Clip['content'], { type: 'media' }>;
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
    <ToolPanel title="Opacity">
      <SliderRow
        label="Opacity"
        value={Math.round(transform.opacity * 100)}
        min={0}
        max={100}
        disabled={!!lock}
        format={(v) => `${v} %`}
        onDone={(v, key) =>
          edit([{ type: 'updateClip', clipId: item.clip.id, transform: { ...transform, opacity: v / 100 } }], key).catch(fail)
        }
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
  const pick = (slot: 'in' | 'out', kind: AnimationKind | null) => {
    const current = slot === 'in' ? item.clip.animIn : item.clip.animOut;
    const durationUs = Math.min(current?.durationUs ?? 500_000, Math.max(100_000, Math.floor(item.clip.durationUs / 2)));
    edit([{ type: 'setAnimation', clipId: item.clip.id, slot, animation: kind ? { kind, durationUs } : null }]).catch(fail);
  };
  return (
    <ToolPanel title="Animation">
      {(['in', 'out'] as const).map((slot) => (
        <ChipRow
          key={slot}
          label={slot === 'in' ? 'In' : 'Out'}
          items={ANIMATIONS.map((a) => ({ id: a.kind, label: a.label }))}
          current={(slot === 'in' ? item.clip.animIn?.kind : item.clip.animOut?.kind) ?? null}
          disabled={!!lock}
          onPick={(kind) => pick(slot, kind)}
        />
      ))}
    </ToolPanel>
  );
}

export type Background = NonNullable<Media['background']>;

export const backgroundOf = (clip: Clip): Background => media(clip)?.background ?? { type: 'none' };

/** The blur and the colour the desktop's Background starts with. */
export const BEHIND: Record<'blur' | 'color', Background> = {
  blur: { type: 'blur', strength: 0.5 },
  color: { type: 'color', color: '#1c1c1e' },
};
export const BEHIND_COLORS = ['#1c1c1e', '#000000', '#ffffff', '#ffd400', '#ff453a', '#2997ff', '#30d158'];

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
            {BEHIND_COLORS.map((c) => (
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

type Layout = 'fill' | 'pictureInPicture' | 'sideBySide' | 'topAndBottom';

/** The cells of each layout as the engine's split screens lay them out: left, top, right and bottom in 0..1. */
const LAYOUTS: { id: Layout; label: string; cells: Cell[] }[] = [
  { id: 'fill', label: 'Full', cells: [[0, 0, 1, 1]] },
  { id: 'pictureInPicture', label: 'Corner', cells: [[0.55, 0.06, 0.94, 0.34]] },
  ...splitsFor(2).flatMap(({ layout, label, cells }) =>
    layout === 'sideBySide' || layout === 'topAndBottom' ? [{ id: layout, label, cells }] : [],
  ),
];

/** The halves the overlay and the clip under it share, with the clip of each part, or null when they do not. */
function halvesOf(project: Project, item: Item) {
  const [under] = clipsUnder(project, item);
  if (!under) return null;
  for (const split of splitsFor(2)) {
    const placed = !isPip(split) && placedIn(project, split, [item.clip, under]);
    if (placed) return { split, placed };
  }
  return null;
}

/** The transform of a picture that covers the whole frame. */
function covering(project: Project, clip: Clip) {
  const content = media(clip)!;
  const asset = project.assets.find((a) => a.id === content.assetId);
  const { width: cw, height: ch } = project.canvas;
  const [sx, sy] = asset?.width && asset.height ? [cw / asset.width, ch / asset.height] : [1, 1];
  const scale = Math.round((Math.max(sx, sy) / Math.min(sx, sy)) * 1000) / 1000;
  return { x: 0, y: 0, scale, rotation: 0, opacity: content.transform.opacity };
}

/** The video and image clips on the nearest video track below the overlay that play while it does. */
function clipsUnder(project: Project, { track, clip }: Item) {
  const end = clip.startUs + clip.durationUs;
  const pictures = (c: Clip) => {
    const content = media(c);
    const asset = content && project.assets.find((a) => a.id === content.assetId);
    return !!asset && asset.kind !== 'audio' && c.startUs < end && c.startUs + c.durationUs > clip.startUs;
  };
  const below = project.tracks.slice(0, project.tracks.indexOf(track)).reverse();
  for (const t of below) {
    const found = t.kind === 'video' ? t.clips.filter(pictures) : [];
    if (found.length) return found;
  }
  return [];
}

/** The overlay over the whole frame, or in the corner over the video, which keeps the video under it as it was, so a
 * camera move on the talking head stays, or beside the video in half of the frame each. A video that was in one half goes
 * back over the whole frame when the overlay leaves the other. */
function layoutEdits(project: Project, item: Item, layout: Layout): object[] {
  const [first] = clipsUnder(project, item);
  if (layout === 'sideBySide' || layout === 'topAndBottom') return [{ type: 'splitScreen', clipIds: [item.clip.id, first.id], layout }];
  const back = halvesOf(project, item) ? [{ type: 'updateClip', clipId: first.id, transform: covering(project, first) }] : [];
  if (layout === 'fill') {
    const keys = item.clip.keyframes.length > 0 ? [{ type: 'setKeyframes', clipId: item.clip.id, keyframes: [] }] : [];
    return [{ type: 'updateClip', clipId: item.clip.id, transform: covering(project, item.clip) }, ...keys, ...back];
  }
  const kept = media(first)!;
  return [
    { type: 'splitScreen', clipIds: [item.clip.id, first.id], layout },
    ...(back.length > 0
      ? back
      : [{ type: 'updateClip', clipId: first.id, transform: kept.transform, ...(kept.shape ? { shape: kept.shape } : {}) }]),
    ...(first.keyframes.length > 0 ? [{ type: 'setKeyframes', clipId: first.id, keyframes: first.keyframes }] : []),
  ];
}

type Placed = { x: number; y: number; scale: number };

/** Where each layout puts the overlay, as the engine's `split_screen` and `picture_in_picture` place it. */
function placedBy(project: Project, item: Item, layout: Layout): Placed | null {
  const content = media(item.clip);
  const asset = content && project.assets.find((a) => a.id === content.assetId);
  if (!asset?.width || !asset.height) return null;
  const { width: cw, height: ch } = project.canvas;
  const fit = Math.min(cw / asset.width, ch / asset.height);
  const [w, h] = [asset.width * fit, asset.height * fit];
  if (layout === 'fill') {
    const [sx, sy] = [cw / asset.width, ch / asset.height];
    return { x: 0, y: 0, scale: Math.round((Math.max(sx, sy) / Math.min(sx, sy)) * 1000) / 1000 };
  }
  if (layout === 'pictureInPicture') {
    const scale = (0.45 * Math.min(cw, ch)) / Math.max(w, h);
    const margin = 0.04 * Math.min(cw, ch);
    const [right, top] = ch >= cw * 1.7 ? [cw - (cw * 180) / 1080, (ch * 250) / 1920] : [cw - margin, margin];
    return { x: (right - (w * scale) / 2) / cw - 0.5, y: (top + (h * scale) / 2) / ch - 0.5, scale };
  }
  return null;
}

/** The layout the overlay is in now, or null when it was placed by hand. */
function layoutOf(project: Project, item: Item): Layout | null {
  const halves = halvesOf(project, item);
  if (halves) return halves.split.layout as Layout;
  const t = media(item.clip)?.transform;
  if (!t || Math.abs(t.rotation) > 0.01 || item.clip.keyframes.length > 0) return null;
  const near = (p: Placed | null) =>
    !!p && Math.abs(p.x - t.x) < 0.005 && Math.abs(p.y - t.y) < 0.005 && Math.abs(p.scale - t.scale) < 0.005;
  return LAYOUTS.find(({ id }) => near(placedBy(project, item, id)))?.id ?? null;
}

function LayoutPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const [under] = clipsUnder(project, item);
  const current = layoutOf(project, item);
  const halves = halvesOf(project, item);
  const swap = () =>
    halves && edit([{ type: 'splitScreen', clipIds: rotated(halves.placed).map((c) => c.id), layout: halves.split.layout }]).catch(fail);
  return (
    <ToolPanel title="Layout" detail={current ? undefined : 'Custom'} right={halves && <SwapButton why={null} onPress={swap} />}>
      <View style={styles.layouts}>
        {LAYOUTS.map(({ id, label, cells }) => (
          <LayoutTile
            key={id}
            project={project}
            label={label}
            cells={cells}
            on={id === current}
            why={lock ?? (!under && id !== 'fill' ? 'No video plays under this overlay' : null)}
            onPress={() => edit(layoutEdits(project, item, id)).catch(fail)}
          />
        ))}
      </View>
      {under && <MyLayouts project={project} clips={[item.clip, under]} />}
    </ToolPanel>
  );
}

async function toMain({ clip }: Item) {
  await edit([{ type: 'moveClip', clipId: clip.id, trackId: MAIN_TRACK, startUs: clip.startUs }]);
  select({ trackId: MAIN_TRACK, clipId: clip.id });
}

export const OVERLAY_TOOLS: ItemTool[] = [
  { id: 'layout', label: 'Layout', Icon: LayoutTemplate, kinds: ['overlay'], when: ({ clip }) => !!media(clip), Panel: LayoutPanel },
  { id: 'look', label: 'Opacity', Icon: Blend, kinds: ['overlay'], when: ({ clip }) => !!media(clip), Panel: LookPanel },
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

const styles = StyleSheet.create({
  row: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  label: { width: 88, marginLeft: 2, color: color.fg, fontFamily: font.regular, fontSize: 14 },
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
  layouts: { flexDirection: 'row', gap: 8 },
});
