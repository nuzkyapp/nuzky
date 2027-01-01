import {
  ArrowDownToLine,
  Crop,
  Crosshair,
  Eye,
  LayoutTemplate,
  MoveUpRight,
  Pipette,
  ScanFace,
  Shapes,
  SquarePlay,
  SquareRoundCorner,
  VenetianMask,
  Vibrate,
} from 'lucide-react-native';
import { StyleSheet, View } from 'react-native';

import { cutoutOf } from '../../../../src/lib/cutout';
import { fillScale } from '../../../../src/lib/framing';
import { masksOf, motionOf, ownTransform } from '../../../../src/lib/keyframes';
import { pipBox } from '../../../../src/lib/presets';
import { keyOf } from '../../../../src/lib/screenKey';
import { stabilizeOf } from '../../../../src/lib/stabilize';
import { isPip, placedIn, rotated, splitsFor } from '../../../../src/lib/splitScreen';
import { edit, fail } from '../../engine';
import type { Clip, Project } from '../../types';
import { useInView } from '../controls';
import { MASK } from '../MaskPen';
import { BACKGROUND } from '../ObjectBrush';
import { MAIN_TRACK, select, useLock } from '../state';
import type { Item, ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';
import { AnimationPanel } from './Animation';
import { BackgroundPanel, EyeContactPanel, backgroundOf, looksAtLens } from './Background';
import { ChromaKeyPanel } from './ChromaKey';
import { CornersPanel, hasShape } from './Corners';
import { CROP, CropPanel } from './Crop';
import { FOLLOW, FollowPanel, canFollow } from './Follow';
import { ReframeRow, framed } from './Format';
import { LayoutTile, type Cell } from './LayoutTile';
import { MyLayouts, SwapButton } from './Layouts';
import { MaskPanel } from './Mask';
import { MotionPanel } from './Motion';
import { SHAPE, ShapePanel } from './Shape';
import { StabilizePanel } from './Stabilize';

const media = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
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
  return { x: 0, y: 0, scale: fillScale(asset, project.canvas), rotation: 0, opacity: content.transform.opacity };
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
  if (layout === 'fill') return { x: 0, y: 0, scale: fillScale(asset, project.canvas) };
  if (layout === 'pictureInPicture') {
    const { left, top, width, height } = pipBox(project.canvas, w, h);
    return { x: (left + width / 2) / cw - 0.5, y: (top + height / 2) / ch - 0.5, scale: width / w };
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
  useInView(item.clip);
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
      {framed(project, [item]).length > 0 && <ReframeRow project={project} clipIds={[item.clip.id]} />}
      {under && <MyLayouts project={project} clips={[item.clip, under]} />}
    </ToolPanel>
  );
}

async function toMain({ clip }: Item) {
  await edit([{ type: 'moveClip', clipId: clip.id, trackId: MAIN_TRACK, startUs: clip.startUs }]);
  select({ trackId: MAIN_TRACK, clipId: clip.id });
}

const isMedia = ({ clip }: Item) => !!media(clip);
const isShape = ({ clip }: Item) => clip.content.type === 'shape';

/** What changes the place, the shape and the look of a picture, on the main track or over it. */
export const PICTURE_TOOLS: ItemTool[] = [
  { id: SHAPE, label: 'Shape', Icon: Shapes, kinds: ['overlay'], when: isShape, Panel: ShapePanel },
  { id: 'layout', label: 'Layout', Icon: LayoutTemplate, kinds: ['overlay'], when: isMedia, Panel: LayoutPanel },
  { id: CROP, label: 'Crop', Icon: Crop, kinds: ['video', 'overlay'], when: (item) => isMedia(item) || isShape(item), Panel: CropPanel },
  {
    id: BACKGROUND,
    label: 'Background',
    Icon: ScanFace,
    kinds: ['video', 'overlay'],
    when: isMedia,
    useOn: ({ clip }) => backgroundOf(clip).type !== 'none' || !!cutoutOf(clip),
    Panel: ({ project, item }) => <BackgroundPanel project={project} items={[item]} />,
  },
  {
    id: 'chromaKey',
    label: 'Chroma key',
    Icon: Pipette,
    kinds: ['video', 'overlay'],
    when: isMedia,
    useOn: ({ clip }) => keyOf(clip) !== null,
    Panel: ({ project, item }) => <ChromaKeyPanel project={project} items={[item]} />,
  },
  {
    id: 'stabilize',
    label: 'Stabilize',
    Icon: Vibrate,
    kinds: ['video', 'overlay'],
    when: ({ clip }, project) => canFollow(project, clip),
    useOn: ({ clip }) => stabilizeOf(clip).type !== 'none',
    Panel: ({ project, item }) => <StabilizePanel project={project} items={[item]} />,
  },
  {
    id: 'animation',
    label: 'Animation',
    Icon: SquarePlay,
    kinds: ['video', 'overlay'],
    when: (item) => isMedia(item) || isShape(item),
    useOn: ({ clip }) => !!clip.animIn || !!clip.animOut || !!clip.animLoop,
    Panel: AnimationPanel,
  },
  {
    id: 'motion',
    label: 'Motion',
    Icon: MoveUpRight,
    kinds: ['video', 'overlay'],
    when: isMedia,
    useOn: ({ clip }, project) => !!motionOf(clip, project.canvas),
    Panel: MotionPanel,
  },
  {
    id: FOLLOW,
    label: 'Follow',
    Icon: Crosshair,
    kinds: ['video', 'overlay'],
    when: ({ clip }, project) => canFollow(project, clip),
    Panel: FollowPanel,
  },
  {
    id: 'corners',
    label: 'Shape',
    Icon: SquareRoundCorner,
    kinds: ['video', 'overlay'],
    when: isMedia,
    useOn: ({ clip }) => hasShape(clip),
    Panel: CornersPanel,
  },
  {
    id: MASK,
    label: 'Mask',
    Icon: VenetianMask,
    kinds: ['video', 'overlay'],
    when: isMedia,
    useOn: ({ clip }) => [ownTransform(clip), ...clip.keyframes.map((k) => k.transform)].some((t) => masksOf(t).length > 0),
    Panel: MaskPanel,
  },
  {
    id: 'eyes',
    label: 'Eye contact',
    Icon: Eye,
    kinds: ['video', 'overlay'],
    when: ({ clip }, project) => canFollow(project, clip),
    useOn: ({ clip }) => looksAtLens(clip),
    Panel: ({ project, item }) => <EyeContactPanel project={project} items={[item]} />,
  },
];

export const OVERLAY_ACTIONS: ItemTool[] = [
  { id: 'toMain', label: 'To main', Icon: ArrowDownToLine, kinds: ['overlay'], when: ({ clip }) => !!media(clip), run: toMain },
];

const styles = StyleSheet.create({
  layouts: { flexDirection: 'row', gap: 8 },
});
