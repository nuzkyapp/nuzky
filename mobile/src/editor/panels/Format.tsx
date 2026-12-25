import { ScanFace } from 'lucide-react-native';
import { useRef, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { create } from 'zustand';

import { picturedClips, reframedText } from '../../../../src/lib/framing';
import { canvasSize } from '../../../../src/lib/presets';
import { FRAME_RATES, RESOLUTIONS, resolutionName } from '../../../../src/lib/exportOptions';
import { call, edit, fail, latestJob, runJob, sessionEpoch, undo, useEngine } from '../../engine';
import { allowVision } from '../../models';
import { say, sayDone } from '../../Messages';
import { useOnline } from '../../settings';
import { FIXED_TEXT, color, font, time } from '../../theme';
import type { Job, Project } from '../../types';
import { Toggle } from '../../ui';
import { Dimmed } from '../controls';
import { fileSize } from '../export/size';
import { useAnswer, type Estimate } from '../exportQuality';
import { ColorRow, LockNote, PanelFrame, PanelHead, PanelTabs, SliderRow } from '../parts';
import { endEdits, showEdits } from '../previewEdits';
import { MAIN_TRACK, projectDuration, type Item } from '../state';
import { useLock } from '../styles';
import { ToolPanel } from '../ToolPanel';
import { followOffer } from './Follow';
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
const SPACE_COLORS = ['#000000', '#ffffff', '#1c1c1e', '#ffd400', '#ff453a', '#2997ff', '#30d158'];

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

/** The videos and pictures among the clips that a layout places; layer copies keep the framing they were given. */
export const framed = (project: Project, items: Item[]) =>
  picturedClips(
    project,
    items.map((i) => i.clip.id),
  );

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
    if (epoch !== sessionEpoch()) return;
    if (revision === null) say('Nothing to change: the clips already follow the face.');
    else sayDone(reframedText(job.result), { sessionEpoch: epoch, revision }, followOffer());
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

/** The running Reframe, and why nothing else can place clips while it or Follow runs. */
function usePlacing() {
  const reframe = useEngine(latestJob('reframe'));
  const follow = useEngine(latestJob('follow'));
  const job = reframe && !reframe.done ? reframe : null;
  const why = job ? 'Following the face now. Stop it first.' : follow && !follow.done ? 'Follow runs now. Stop it first.' : null;
  return { job, why };
}

const progress = (job: Job) => `${job.phase ?? 'Following the face'} · ${Math.round((job.progress ?? 0) * 100)} %`;

/**
 * How the clips `clipIds`, or every clip that fills the frame, fill it: in a vertical one Fill, Fade and Stack, else
 * whether they follow the face. It shows how far following the face is.
 */
export function Framing({ project, clipIds }: { project: Project; clipIds: string[] | null }) {
  const { canvas } = project;
  const vertical = canvas.height > canvas.width && (clipIds !== null || original(project) !== null);
  return vertical ? <FrameTiles project={project} clipIds={clipIds} /> : <ReframeRow project={project} clipIds={clipIds} />;
}

function FrameTiles({ project, clipIds }: { project: Project; clipIds: string[] | null }) {
  const lock = useLock();
  const { cellular } = useOnline();
  const { job, why } = usePlacing();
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
            on={job ? style === 'fill' : laid?.style === style}
            why={lock ?? why}
            onPress={() => layOut(style, { width, height }, cellular, clipIds)}
          />
        ))}
      </View>
      {job && (
        <View style={styles.option}>
          <Text style={styles.reframeDetail}>{progress(job)}</Text>
          <StopReframe id={job.id} />
        </View>
      )}
    </View>
  );
}

/** Whether the clips `clipIds`, or every one, are placed to keep the speaker's face in the frame. */
export function ReframeRow({ project, clipIds }: { project: Project; clipIds: string[] | null }) {
  const lock = useLock();
  const { cellular } = useOnline();
  const { job, why } = usePlacing();
  const laid = useLaidNow(clipIds);
  const { width, height } = project.canvas;
  const off = lock ?? why;
  return (
    <View style={styles.reframe}>
      <ScanFace size={20} color={color.accent} />
      <View style={styles.reframeText}>
        <Text style={styles.reframeTitle}>Reframe</Text>
        <Text style={styles.reframeDetail}>
          {job ? progress(job) : clipIds ? 'Fills the frame and follows the face' : "Follows the speaker's face in every clip"}
        </Text>
      </View>
      {job ? (
        <StopReframe id={job.id} />
      ) : (
        <Dimmed why={off}>
          <Toggle
            label="Reframe"
            value={laid?.style === 'fill'}
            onChange={(on) => (on ? layOut('fill', { width, height }, cellular, clipIds) : unfollow().catch(fail))}
          />
        </Dimmed>
      )}
    </View>
  );
}

const StopReframe = ({ id }: { id: string }) => (
  <Pressable accessibilityRole="button" accessibilityLabel="Stop reframing" hitSlop={12} onPress={() => call('cancel', { id }).catch(fail)}>
    <Text style={styles.stop}>Stop</Text>
  </Pressable>
);

/** How the selected main-track clip fills the frame. */
export function FramePanel({ project, item }: { project: Project; item: Item }) {
  return (
    <ToolPanel title="Layout">
      <Framing project={project} clipIds={[item.clip.id]} />
    </ToolPanel>
  );
}

/** The project's resolution and frame rate, which the preview plays and every export starts from, each choice one undo step. */
function Quality({ project }: { project: Project }) {
  const { canvas } = project;
  const short = Math.min(canvas.width, canvas.height);
  const durationUs = projectDuration(project);
  const asked = { options: { resolution: short, fps: canvas.fps, quality: 'recommended' }, epoch: sessionEpoch() };
  const estimate = useAnswer<Estimate>('exportEstimate', asked).answer;
  const choose = (side: number, fps: number) => {
    const now = useEngine.getState().snapshot?.project.canvas;
    if (!now || (side === Math.min(now.width, now.height) && fps === now.fps)) return;
    edit([{ type: 'setCanvas', ...canvasSize(now, side), fps }]).catch(fail);
  };
  const row = (label: string, value: number, items: { id: number; label: string }[], onPick: (id: number) => void) => (
    <View style={styles.spaceHead}>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.spaceLabel}>
        {label}
      </Text>
      <PanelTabs
        label={label}
        value={String(value)}
        onChange={(id) => onPick(Number(id))}
        tabs={items.map((item) => ({ id: String(item.id), label: item.label }))}
        style={styles.spaceTabs}
      />
    </View>
  );
  const facts = [
    `${canvas.width}×${canvas.height}`,
    ...(durationUs > 0 && estimate
      ? [time(durationUs), `about ${fileSize((estimate.bytesPerSecond.recommended * durationUs) / 1e6)}`]
      : []),
  ];
  return (
    <View style={styles.body}>
      {row(
        'Resolution',
        short,
        RESOLUTIONS.map(({ id }) => ({ id, label: resolutionName(id) })),
        (side) => choose(side, canvas.fps),
      )}
      {row(
        'Frame rate',
        canvas.fps,
        FRAME_RATES.map((fps) => ({ id: fps, label: String(fps) })),
        (fps) => choose(short, fps),
      )}
      <Text style={styles.facts}>{facts.join(' · ')}</Text>
    </View>
  );
}

/** The canvas format and what fills the space a picture of another shape leaves, and the project's quality. */
export function FormatTool({ project }: { project: Project }) {
  const [tab, setTab] = useState<'shape' | 'quality'>('shape');
  const lock = useLock();
  const { cellular } = useOnline();
  const { why } = usePlacing();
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

  const setCanvas = (patch: { background?: string; backgroundBlur?: number }) => {
    const { width, height } = useEngine.getState().snapshot?.project.canvas ?? canvas;
    return { type: 'setCanvas', width, height, ...patch };
  };
  const fillSpace = (patch: Parameters<typeof setCanvas>[0], key?: string) =>
    edit([setCanvas(patch)], key)
      .catch(fail)
      .finally(endEdits);

  const head = (
    <>
      <PanelHead title="Format" detail={was === formatLabel(canvas) ? undefined : `Was ${was}`} />
      <PanelTabs
        label="Format"
        value={tab}
        onChange={setTab}
        tabs={[
          { id: 'shape', label: 'Shape' },
          { id: 'quality', label: 'Quality' },
        ]}
      />
      <LockNote reason={lock} />
    </>
  );
  if (tab === 'quality')
    return (
      <PanelFrame>
        {head}
        <Dimmed why={lock ?? why}>
          <Quality project={project} />
        </Dimmed>
      </PanelFrame>
    );
  return (
    <PanelFrame>
      {head}
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        <Dimmed why={why}>
          <View style={styles.row}>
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
        </Dimmed>
        <Framing project={project} clipIds={null} />
        <Dimmed why={why}>
          <View style={styles.space}>
            <View style={styles.spaceHead}>
              <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.spaceLabel}>
                Empty space
              </Text>
              <PanelTabs
                label="Empty space"
                value={blur ? 'blur' : 'color'}
                onChange={(to) => (to === 'blur') !== blur && fillSpace({ backgroundBlur: to === 'blur' ? BLUR : 0 })}
                tabs={[
                  { id: 'blur', label: 'Blur' },
                  { id: 'color', label: 'Color' },
                ]}
                style={styles.spaceTabs}
              />
            </View>
            {blur ? (
              <SliderRow
                label="Strength"
                value={Math.round(canvas.backgroundBlur * 100)}
                min={5}
                max={100}
                format={(v) => `${v} %`}
                onMove={(v) => showEdits([setCanvas({ backgroundBlur: v / 100 })])}
                onDone={(v, key) => fillSpace({ backgroundBlur: v / 100 }, key)}
              />
            ) : (
              <ColorRow
                label="Color"
                colors={SPACE_COLORS}
                value={canvas.background}
                onMove={(background) => showEdits([setCanvas({ background })])}
                onPick={(background, key) => fillSpace({ background }, key)}
              />
            )}
          </View>
        </Dimmed>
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
  space: { gap: 10 },
  spaceHead: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingLeft: 2 },
  spaceLabel: { width: 88, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  spaceTabs: { flex: 1 },
  facts: { paddingLeft: 2, color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
});
