import { ChevronRight, ScanFace } from 'lucide-react-native';
import { useRef } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { create } from 'zustand';

import { showActionSheet } from '../../ActionSheet';
import { call, edit, latestJob, message, runJob, undo, useEngine } from '../../engine';
import { allowVision } from '../../models';
import { say } from '../../Messages';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Project } from '../../types';
import { Toggle } from '../../ui';
import { LockNote, PanelFrame, PanelHead } from '../parts';
import { MAIN_TRACK, type Item } from '../state';
import { useLock } from '../styles';
import { ToolPanel } from '../ToolPanel';
import { LayoutTile } from './LayoutTile';

type Size = { width: number; height: number };

const FORMATS: { label: string; ratio: Size | null }[] = [
  { label: '9:16', ratio: { width: 9, height: 16 } },
  { label: '16:9', ratio: { width: 16, height: 9 } },
  { label: '1:1', ratio: { width: 1, height: 1 } },
  { label: '4:5', ratio: { width: 4, height: 5 } },
  { label: 'Original', ratio: null },
];

/** The blur the desktop's Background starts with. */
const BLUR = 0.5;

const sameRatio = (a: Size, b: Size) => a.width * b.height === a.height * b.width;

/** A canvas of `ratio` whose shorter side is `short`, in even pixels as the engine keeps it. */
function sized(ratio: Size, short: number): Size {
  const even = (v: number) => 2 * Math.round((v * short) / Math.min(ratio.width, ratio.height) / 2);
  return { width: even(ratio.width), height: even(ratio.height) };
}

/** The shape of the first picture on the main track, as it is shown. */
function original(project: Project): Size | null {
  const clip = project.tracks.find((t) => t.id === MAIN_TRACK)?.clips.find((c) => c.content.type === 'media');
  const assetId = clip?.content.type === 'media' ? clip.content.assetId : null;
  const asset = project.assets.find((a) => a.id === assetId && a.kind !== 'audio');
  return asset && asset.width > 0 && asset.height > 0 ? { width: asset.width, height: asset.height } : null;
}

export const formatLabel = (canvas: Size) =>
  FORMATS.find((f) => f.ratio && sameRatio(f.ratio, canvas))?.label ?? `${canvas.width}×${canvas.height}`;

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/** How a wide picture fills a vertical frame: cut to keep the speaker's face in it, whole over a blurred copy, or twice, one above the other. */
type Style = 'fill' | 'fade' | 'stack';

const STYLES: { style: Style; label: string; cells: [number, number, number, number][] }[] = [
  { style: 'fill', label: 'Fill', cells: [[0, 0, 1, 1]] },
  {
    style: 'fade',
    label: 'Fade',
    cells: [
      [0, 0.34, 1, 0.66],
      [0, 0, 1, 1],
    ],
  },
  {
    style: 'stack',
    label: 'Stack',
    cells: [
      [0, 0, 1, 0.5],
      [0, 0.5, 1, 1],
    ],
  },
];

/** What the last layout made, while it is the newest step: its undo step, the canvas before it (null when the clips already
 * had it), and the clips it was for, or null for all. */
type Laid = { epoch: string; revision: number; from: Size | null; style: Style; clipIds: string[] | null };

const useLaid = create<{ laid: Laid | null }>(() => ({ laid: null }));

/** The layout that is on: the last one made, until anything else changes the project. */
function useLaidNow(clipIds: string[] | null) {
  const laid = useLaid((s) => s.laid);
  const snapshot = useEngine((s) => s.snapshot);
  const on = !!laid && laid.epoch === snapshot?.sessionEpoch && laid.revision === snapshot.revision;
  return on && laid.clipIds?.join() === clipIds?.join() ? laid : null;
}

/** The videos and pictures among the clips that a layout places in a vertical frame; layer copies keep the framing they were given. */
export const framed = ({ canvas, assets }: Project, items: Item[]) =>
  canvas.height <= canvas.width
    ? []
    : items.flatMap(({ clip, track }) => {
        const { content } = clip;
        const pictured = track.kind === 'video' && content.type === 'media' && !clip.layer;
        return pictured && assets.some((a) => a.id === content.assetId && a.kind !== 'audio') ? [clip.id] : [];
      });

/**
 * Changes the canvas to `size` and lays the clips `clipIds`, or every one that fills the frame, out on it in `style`, as
 * one undo step.
 */
async function layOut(style: Style, size: Size, cellular: boolean, clipIds: string[] | null = null) {
  const snapshot = useEngine.getState().snapshot;
  if (!snapshot) return;
  const { sessionEpoch: epoch, project } = snapshot;
  const { width, height } = project.canvas;
  const made = (revision: number, changed: boolean) =>
    useLaid.setState({ laid: { epoch, revision, from: changed ? { width, height } : null, style, clipIds } });
  try {
    if (style !== 'fill') {
      const after = await edit([{ type: 'setLayout', ...size, clipIds, layout: style }]);
      if (after.revision === snapshot.revision) say('The clips already have this layout.');
      return made(after.revision, after.revision !== snapshot.revision);
    }
    if (!(await allowVision('reframe', cellular))) return;
    const job = await runJob('reframe', { ...size, clipIds, epoch });
    if (job.error) return job.cancelled || fail(job.error);
    const revision: number | null = job.result.revision;
    made(revision ?? useEngine.getState().snapshot?.revision ?? 0, revision !== null);
  } catch (e) {
    fail(e);
  }
}

/** Takes the reframe back, which is the newest step; the format it chose stays. */
async function unfollow() {
  const { laid } = useLaid.getState();
  const snapshot = useEngine.getState().snapshot;
  useLaid.setState({ laid: null });
  if (!laid?.from || !snapshot) return;
  const { width, height } = snapshot.project.canvas;
  await undo();
  if (laid.from.width !== width || laid.from.height !== height) await edit([{ type: 'setCanvas', width, height }]);
}

/** Fill, Fade and Stack for the clips `clipIds`, or for every clip that fills the frame; Fill shows how far following the face is. */
export function FrameTiles({ project, clipIds }: { project: Project; clipIds: string[] | null }) {
  const lock = useLock();
  const { cellular } = useOnline();
  const job = useEngine(latestJob('reframe'));
  const following = !!job && !job.done;
  const laid = useLaidNow(clipIds);
  const { width, height } = project.canvas;
  return (
    <View style={styles.frames}>
      <View style={styles.row}>
        {STYLES.map(({ style, label, cells }) => (
          <LayoutTile
            key={style}
            project={project}
            label={label}
            cells={cells}
            on={following ? style === 'fill' : laid?.style === style}
            why={lock ?? (following ? 'Following the face now. Stop it first.' : null)}
            onPress={() => layOut(style, { width, height }, cellular, clipIds)}
          />
        ))}
      </View>
      {following && (
        <View style={styles.option}>
          <Text style={styles.reframeDetail}>
            {job.phase ?? 'Following the face'} · {Math.round((job.progress ?? 0) * 100)} %
          </Text>
          <StopReframe id={job.id} />
        </View>
      )}
    </View>
  );
}

const StopReframe = ({ id }: { id: string }) => (
  <Pressable accessibilityRole="button" accessibilityLabel="Stop reframing" hitSlop={12} onPress={() => call('cancel', { id }).catch(fail)}>
    <Text style={styles.stop}>Stop</Text>
  </Pressable>
);

/** How the selected main-track clip fills a vertical frame. */
export function FramePanel({ project, item }: { project: Project; item: Item }) {
  return (
    <ToolPanel title="Layout">
      <FrameTiles project={project} clipIds={[item.clip.id]} />
    </ToolPanel>
  );
}

/** The canvas format, and what fills the space a picture of another shape leaves. */
export function FormatTool({ project }: { project: Project }) {
  const lock = useLock();
  const { cellular } = useOnline();
  const job = useEngine(latestJob('reframe'));
  const following = !!job && !job.done;
  const laid = useLaidNow(null);
  const { canvas } = project;
  const was = useRef(formatLabel(canvas)).current;
  const short = Math.min(canvas.width, canvas.height);
  const source = original(project);
  const chosen = FORMATS.find((f) => f.ratio && sameRatio(f.ratio, canvas)) ?? (source && sameRatio(source, canvas) ? FORMATS[4] : null);
  const blur = canvas.backgroundBlur > 0;

  const choose = (ratio: Size | null) => {
    const size = ratio ? sized(ratio, short) : source && sized(source, Math.min(short, Math.min(source.width, source.height)));
    if (!size || (size.width === canvas.width && size.height === canvas.height)) return;
    if (laid && (laid.style === 'fill' || size.height > size.width)) layOut(laid.style, size, cellular);
    else edit([{ type: 'setCanvas', ...size }]).catch(fail);
  };

  const emptySpace = () =>
    showActionSheet(
      { title: 'Empty space', options: ['Blur', 'Black', 'Cancel'], cancelButtonIndex: 2, userInterfaceStyle: 'dark' },
      (index) => {
        if (index === 2 || (index === 0) === blur) return;
        const change = index === 0 ? { backgroundBlur: BLUR } : { backgroundBlur: 0, background: '#000000' };
        edit([{ type: 'setCanvas', width: canvas.width, height: canvas.height, ...change }]).catch(fail);
      },
    );

  return (
    <PanelFrame>
      <PanelHead title="Format" detail={was === formatLabel(canvas) ? undefined : `Was ${was}`} />
      <LockNote reason={lock} />
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        <View pointerEvents={following ? 'none' : 'auto'} style={[styles.row, following && styles.off]}>
          {FORMATS.map((f) => {
            const on = f === chosen;
            const shape = f.ratio ?? source ?? { width: 3, height: 2 };
            const k = 32 / Math.max(shape.width, shape.height);
            return (
              <Pressable
                key={f.label}
                accessibilityRole="radio"
                accessibilityLabel={f.label}
                accessibilityState={{ selected: on, disabled: !f.ratio && !source }}
                disabled={!f.ratio && !source}
                onPress={() => choose(f.ratio)}
                style={styles.format}>
                <View style={[styles.tile, on && styles.tileOn]}>
                  <View
                    style={[
                      styles.glyph,
                      { width: shape.width * k, height: shape.height * k, borderColor: on ? color.accent : color.fg },
                      !f.ratio && styles.dashed,
                    ]}
                  />
                </View>
                <Text style={[styles.label, on && { color: color.fg }]}>{f.label}</Text>
              </Pressable>
            );
          })}
        </View>
        {canvas.height > canvas.width && source ? (
          <FrameTiles project={project} clipIds={null} />
        ) : (
          <View style={styles.reframe}>
            <ScanFace size={20} color={color.accent} />
            <View style={styles.reframeText}>
              <Text style={styles.reframeTitle}>Reframe</Text>
              <Text style={styles.reframeDetail}>
                {following
                  ? `${job.phase ?? 'Following the face'} · ${Math.round((job.progress ?? 0) * 100)} %`
                  : "Follows the speaker's face in every clip"}
              </Text>
            </View>
            {following ? (
              <StopReframe id={job.id} />
            ) : (
              <Toggle
                label="Reframe"
                value={laid?.style === 'fill'}
                onChange={(on) => (on ? layOut('fill', { width: canvas.width, height: canvas.height }, cellular) : unfollow().catch(fail))}
              />
            )}
          </View>
        )}
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Empty space"
          disabled={following}
          onPress={emptySpace}
          style={styles.option}>
          <Text style={styles.optionLabel}>Empty space</Text>
          <View style={styles.value}>
            <Text style={styles.valueLabel}>{blur ? 'Blur' : 'Black'}</Text>
            <ChevronRight size={14} color={color.muted} />
          </View>
        </Pressable>
      </View>
    </PanelFrame>
  );
}

const styles = StyleSheet.create({
  body: { gap: 12 },
  off: { opacity: 0.4 },
  row: { flexDirection: 'row', gap: 8 },
  format: { flex: 1, flexBasis: 0, alignItems: 'center', gap: 6 },
  tile: {
    alignSelf: 'stretch',
    height: 60,
    borderRadius: 10,
    borderWidth: 1.5,
    borderColor: 'transparent',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  tileOn: { backgroundColor: '#2997ff26', borderColor: color.accent },
  glyph: { borderWidth: 1.5, borderRadius: 3 },
  dashed: { borderStyle: 'dashed' },
  label: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  frames: { gap: 10 },
  reframe: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 12, borderRadius: 12, backgroundColor: color.well },
  reframeText: { flex: 1, gap: 2 },
  reframeTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  reframeDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  stop: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  option: { height: 36, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  optionLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
  value: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  valueLabel: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
});
