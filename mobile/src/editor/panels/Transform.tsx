import { ChevronLeft, ChevronRight, Diamond, Move, RotateCwSquare } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { flippable } from '../../../../src/lib/flip';
import { fillScale, framingOf } from '../../../../src/lib/framing';
import { fillsFrame } from '../../../../src/lib/graphics';
import {
  EASES,
  clipOffset,
  curveIndex,
  keyframeIndexAt,
  keyframeTolerance,
  transformAtPlayhead,
  upsertKeyframe,
  withEase,
} from '../../../../src/lib/keyframes';
import { findClip, resetEdits, transformEdit, type TransformPatch } from '../../../../src/lib/project';
import type { Ease, Transform } from '../../../../src/lib/types';
import { edit, fail, playhead, seek, useEngine } from '../../engine';
import { sayWhy } from '../../Messages';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { changeClips, rotateClips, type Change } from '../clipActions';
import { Dimmed, HeadButton, Slide, useReadout } from '../controls';
import { ChipRow, PanelTabs } from '../parts';
import { useLock, type Item } from '../state';
import type { ItemTool } from '../tools';
import { ToolPanel } from '../ToolPanel';
import { FlipButtons } from './Flip';

export const transformOf = (clip: Clip): Transform | null =>
  'transform' in clip.content && !(clip.content.type === 'graphic' && fillsFrame(clip.content.scene)) ? clip.content.transform : null;

/** Changes where the picture is at the playhead: its keyframe there, or the clip's own place without keyframes. */
export const placed =
  (patch: TransformPatch): Change =>
  ({ clip }, project) =>
    transformEdit(clip, project, playhead(), patch);

/** What a change of the clip's place does to its keyframes; nothing to say of a clip without any. */
export function useKeyframeNote(project: Project, clip: Clip) {
  const at = useReadout((tUs) => keyframeIndexAt(clip, clipOffset(clip, tUs), keyframeTolerance(project.canvas.fps)));
  if (clip.keyframes.length === 0) return undefined;
  return at < 0 ? 'Adds a keyframe' : `Keyframe ${at + 1}`;
}

const percent = (v: number) => `${v}%`;

/** Where the clip is, how large, how turned and how see-through, by value. */
function TransformPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip, track, kind } = item;
  const ids = [clip.id];
  const { x, y, scale, rotation, opacity } = useReadout((tUs) => {
    const { x, y, scale, rotation, opacity } = transformAtPlayhead(clip, tUs);
    return { x, y, scale, rotation, opacity };
  });
  const note = useKeyframeNote(project, clip);
  const { content } = clip;
  const asset = content.type === 'media' ? project.assets.find((a) => a.id === content.assetId) : undefined;
  const fill = fillScale(asset, project.canvas);
  const framing = framingOf({ x, y, scale }, fill);
  const frame = (to: 'fit' | 'fill') =>
    to !== framing && changeClips(ids, placed({ scale: to === 'fit' ? 1 : fill, x: 0, y: 0 })).catch(fail);
  return (
    <ToolPanel
      title="Transform"
      detail={note ?? (kind === 'caption' ? 'This caption only' : undefined)}
      right={
        <View style={styles.head}>
          <HeadButton label="Rotate 90°" Icon={RotateCwSquare} onPress={() => rotateClips(ids).catch(fail)} />
          <HeadButton label="Reset" onPress={() => edit(resetEdits(clip, track, playhead(), project.canvas)).catch(fail)} />
        </View>
      }>
      {asset && (
        <View style={styles.framing}>
          <View style={styles.fit}>
            <Dimmed why={lock}>
              <PanelTabs<'fit' | 'fill' | 'own'>
                label="Fit or fill"
                value={framing ?? 'own'}
                onChange={(to) => to !== 'own' && frame(to)}
                tabs={[
                  { id: 'fit', label: 'Fit' },
                  { id: 'fill', label: 'Fill' },
                ]}
              />
            </Dimmed>
          </View>
          {flippable(item) && <FlipButtons items={[item]} />}
        </View>
      )}
      <Slide ids={ids} label="Scale" values={[scale]} min={10} max={400} change={(scale) => placed({ scale })} />
      <Slide ids={ids} label="Position X" values={[x]} min={-100} max={100} step={0.5} format={percent} change={(x) => placed({ x })} />
      <Slide ids={ids} label="Position Y" values={[y]} min={-100} max={100} step={0.5} format={percent} change={(y) => placed({ y })} />
      <Slide
        ids={ids}
        label="Rotation"
        values={[rotation]}
        scale={1}
        min={-180}
        max={180}
        format={(v) => `${v}°`}
        change={(rotation) => placed({ rotation })}
      />
      <Slide ids={ids} label="Opacity" values={[opacity]} min={0} max={100} change={(opacity) => placed({ opacity })} />
    </ToolPanel>
  );
}

/** Adds a keyframe at the playhead with the picture as it is there, or removes the one there. */
function toggleKeyframe(clipId: string) {
  const project = useEngine.getState().snapshot?.project;
  const clip = project && findClip(project, clipId)?.clip;
  if (!project || !clip) return;
  const tol = keyframeTolerance(project.canvas.fps);
  const tUs = playhead();
  const offset = clipOffset(clip, tUs);
  const i = keyframeIndexAt(clip, offset, tol);
  const add = () => [{ type: 'setKeyframes', clipId, keyframes: upsertKeyframe(clip, offset, transformAtPlayhead(clip, tUs), tol) }];
  const rest = clip.keyframes.filter((_, j) => j !== i);
  const remove = { type: 'setKeyframes', clipId, keyframes: rest };
  // The last keyframe's values stay as the clip's fixed transform.
  edit(i < 0 ? add() : rest.length > 0 ? [remove] : [{ type: 'updateClip', clipId, transform: clip.keyframes[i].transform }, remove]).catch(
    fail,
  );
}

function KeyframesPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const tol = keyframeTolerance(project.canvas.fps);
  const { at, prev, next, inside, curve, scale } = useReadout((tUs) => {
    const t = tUs - clip.startUs;
    const inside = t >= 0 && t <= clip.durationUs;
    return {
      at: keyframeIndexAt(clip, t, tol),
      prev: clip.keyframes.findLastIndex((k) => k.tUs < t - tol),
      next: clip.keyframes.findIndex((k) => k.tUs > t + tol),
      inside,
      curve: curveIndex(clip, t, tol),
      scale: Math.round(transformAtPlayhead(clip, tUs).scale * 100) / 100,
    };
  });
  const count = clip.keyframes.length;
  const step = (to: number, which: string) =>
    to < 0 ? sayWhy(`No keyframe ${which} the playhead`) : seek(clip.startUs + clip.keyframes[to].tUs);
  const why = lock ?? (inside ? undefined : 'Move the playhead over this clip');
  const from = curve >= 0 ? clip.keyframes[curve] : null;
  const setCurve = (ease: Ease) => {
    if (!from || ease === from.ease) return;
    const change: Change = ({ clip }) => {
      const keyframes = withEase(clip, from.tUs, ease);
      return keyframes && { type: 'setKeyframes', clipId: clip.id, keyframes };
    };
    changeClips([clip.id], change).catch(fail);
  };
  return (
    <ToolPanel
      title="Keyframes"
      detail={`${count === 0 ? 'No keyframes' : `${count} ${count === 1 ? 'keyframe' : 'keyframes'}`} · ${scale}×`}>
      <View style={styles.keys}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Previous keyframe"
          accessibilityState={{ disabled: prev < 0 }}
          onPress={() => step(prev, 'before')}
          style={[styles.step, prev < 0 && styles.off]}>
          <ChevronLeft size={20} color={color.fg} />
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityHint={why}
          accessibilityState={{ disabled: !!why }}
          onPress={() => (why ? sayWhy(why) : toggleKeyframe(clip.id))}
          style={[styles.toggle, at >= 0 && styles.toggleOn, !!why && styles.off]}>
          <Diamond size={16} color={at >= 0 ? color.accent : color.fg} fill={at >= 0 ? color.accent : 'none'} />
          <Text style={[styles.toggleLabel, at >= 0 && { color: color.accent }]}>{at >= 0 ? 'Remove keyframe' : 'Add keyframe'}</Text>
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Next keyframe"
          accessibilityState={{ disabled: next < 0 }}
          onPress={() => step(next, 'after')}
          style={[styles.step, next < 0 && styles.off]}>
          <ChevronRight size={20} color={color.fg} />
        </Pressable>
      </View>
      {count > 1 && (
        <Dimmed why={lock}>
          <ChipRow
            label={`Move ${curve + 1} → ${curve + 2}`}
            items={typeof from?.ease === 'object' ? [...EASES, { id: from.ease, label: 'Custom' }] : EASES}
            current={from?.ease ?? null}
            onPick={setCurve}
          />
        </Dimmed>
      )}
    </ToolPanel>
  );
}

export const TRANSFORM_TOOLS: ItemTool[] = [
  {
    id: 'transform',
    label: 'Transform',
    Icon: Move,
    kinds: ['video', 'overlay', 'text', 'caption'],
    when: ({ clip }) => !!transformOf(clip),
    Panel: TransformPanel,
  },
  {
    id: 'keyframes',
    label: 'Keyframes',
    Icon: Diamond,
    kinds: ['video', 'overlay', 'text', 'caption'],
    when: ({ clip }) => !!transformOf(clip),
    useOn: ({ clip }) => clip.keyframes.length > 0,
    Panel: KeyframesPanel,
  },
];

const styles = StyleSheet.create({
  head: { flexDirection: 'row', gap: 8 },
  framing: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  fit: { flex: 1 },
  keys: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  step: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  toggle: {
    flex: 1,
    height: 44,
    borderRadius: 22,
    backgroundColor: color.raised,
    borderWidth: 1.5,
    borderColor: 'transparent',
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 8,
  },
  toggleOn: { backgroundColor: color.accentTint, borderColor: color.accent },
  toggleLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  off: { opacity: 0.35 },
});
