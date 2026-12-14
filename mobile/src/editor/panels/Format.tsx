import { ChevronRight, ScanFace } from 'lucide-react-native';
import { useRef } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { create } from 'zustand';

import { showActionSheet } from '../../ActionSheet';
import { call, edit, latestJob, message, runJob, undo, useEngine } from '../../engine';
import { allowVision } from '../../models';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Project } from '../../types';
import { Toggle } from '../../ui';
import { LockNote, PanelFrame, PanelHead } from '../parts';
import { MAIN_TRACK } from '../state';
import { useLock } from '../styles';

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

/** The undo step the last reframe made, and the canvas before it; `from` is null when the clips already followed. */
const useReframe = create<{ made: { epoch: string; revision: number; from: Size | null } | null }>(() => ({ made: null }));

/** Changes the canvas to `size` with every clip placed to keep the speaker's face in it, as one undo step. */
async function follow(size: Size, cellular: boolean) {
  const snapshot = useEngine.getState().snapshot;
  if (!snapshot) return;
  const { sessionEpoch: epoch, project } = snapshot;
  try {
    if (!(await allowVision('reframe', cellular))) return;
    const job = await runJob('reframe', { ...size, epoch });
    if (job.error) return job.cancelled || fail(job.error);
    const { width, height } = project.canvas;
    const revision: number | null = job.result.revision;
    useReframe.setState({
      made: {
        epoch,
        revision: revision ?? useEngine.getState().snapshot?.revision ?? 0,
        from: revision === null ? null : { width, height },
      },
    });
  } catch (e) {
    fail(e);
  }
}

/** Takes the reframe back, which is the newest step; the format it chose stays. */
async function unfollow() {
  const { made } = useReframe.getState();
  const snapshot = useEngine.getState().snapshot;
  useReframe.setState({ made: null });
  if (!made?.from || !snapshot) return;
  const { width, height } = snapshot.project.canvas;
  await undo();
  if (made.from.width !== width || made.from.height !== height) await edit([{ type: 'setCanvas', width, height }]);
}

/** The canvas format, and what fills the space a picture of another shape leaves. */
export function FormatTool({ project }: { project: Project }) {
  const lock = useLock();
  const { cellular } = useOnline();
  const made = useReframe((s) => s.made);
  const snapshot = useEngine((s) => s.snapshot);
  const job = useEngine(latestJob('reframe'));
  const following = !!job && !job.done;
  const reframe = following || (!!made && made.epoch === snapshot?.sessionEpoch && made.revision === snapshot.revision);
  const { canvas } = project;
  const was = useRef(formatLabel(canvas)).current;
  const short = Math.min(canvas.width, canvas.height);
  const source = original(project);
  const chosen = FORMATS.find((f) => f.ratio && sameRatio(f.ratio, canvas)) ?? (source && sameRatio(source, canvas) ? FORMATS[4] : null);
  const blur = canvas.backgroundBlur > 0;

  const choose = (ratio: Size | null) => {
    const size = ratio ? sized(ratio, short) : source && sized(source, Math.min(short, Math.min(source.width, source.height)));
    if (!size || (size.width === canvas.width && size.height === canvas.height)) return;
    if (reframe) follow(size, cellular);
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
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Stop reframing"
              hitSlop={8}
              onPress={() => call('cancel', { id: job.id }).catch(fail)}>
              <Text style={styles.stop}>Stop</Text>
            </Pressable>
          ) : (
            <Toggle label="Reframe" value={reframe} onChange={(on) => (on ? follow(canvas, cellular) : unfollow().catch(fail))} />
          )}
        </View>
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
