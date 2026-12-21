import { useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { edit, message, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { Slider } from './Slider';

type Crop = { left: number; top: number; right: number; bottom: number };
type Edge = keyof Crop;

const NONE: Crop = { left: 0, top: 0, right: 0, bottom: 0 };
const EDGES: { key: Edge; label: string; opposite: Edge }[] = [
  { key: 'left', label: 'Left', opposite: 'right' },
  { key: 'right', label: 'Right', opposite: 'left' },
  { key: 'top', label: 'Top', opposite: 'bottom' },
  { key: 'bottom', label: 'Bottom', opposite: 'top' },
];
const MAX = 0.95;

/** The crop as one edit: on the clip's own framing, or on every keyframe of a clip that moves. */
function cropEdit(clip: Clip, crop: Crop | null): object {
  if (clip.keyframes.length > 0) {
    return { type: 'setKeyframes', clipId: clip.id, keyframes: clip.keyframes.map((k) => ({ ...k, transform: { ...k.transform, crop } })) };
  }
  const transform = clip.content.type === 'media' ? clip.content.transform : null;
  return { type: 'updateClip', clipId: clip.id, transform: { ...transform, crop } };
}

export function CropPanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const own = item.clip.content.type === 'media' ? item.clip.content.transform.crop : null;
  const saved = item.clip.keyframes[0]?.transform.crop ?? own ?? NONE;
  const [crop, setCrop] = useState<Crop>(saved);
  const { left, top, right, bottom } = saved;
  useEffect(() => setCrop({ left, top, right, bottom }), [left, top, right, bottom, item.clip.id]);
  const cropped = EDGES.some((e) => saved[e.key] > 0);
  const apply = (next: Crop | null, undoKey?: string) =>
    edit([cropEdit(item.clip, next)], undoKey).catch((e) => useEngine.setState({ error: message(e) }));
  const withEdge = (edge: Edge, opposite: Edge, v: number) => ({
    ...crop,
    [edge]: Math.round(Math.max(0, Math.min(MAX - crop[opposite], v * MAX)) * 200) / 200,
  });

  return (
    <ToolPanel
      title="Crop"

      right={
        <Pressable
          accessibilityRole="button"
          disabled={!cropped || !!lock}
          onPress={() => apply(null)}
          style={[styles.reset, (!cropped || lock) && styles.off]}>
          <Text style={styles.resetLabel}>Reset</Text>
        </Pressable>
      }>
      {EDGES.map(({ key, label, opposite }) => (
        <View key={key} style={styles.row}>
          <Text style={styles.label}>{label}</Text>
          <View style={styles.slider}>
            <Slider
              label={`Crop ${label.toLowerCase()}`}
              knob={22}
              value={crop[key] / MAX}
              text={`${Math.round(crop[key] * 100)} %`}
              disabled={!!lock}
              onChange={(v) => setCrop(withEdge(key, opposite, v))}
              onDone={(v) => {
                const next = withEdge(key, opposite, v);
                if (next[key] !== saved[key]) apply(next);
              }}
              onStep={(v) => apply(withEdge(key, opposite, v), `crop:${key}:${item.clip.id}`)}
            />
          </View>
          <Text style={styles.value}>{Math.round(crop[key] * 100)}%</Text>
        </View>
      ))}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  label: { width: 80, color: color.fg, fontFamily: font.regular, fontSize: 13 },
  slider: { flex: 1 },
  value: { width: 48, textAlign: 'right', color: color.muted, fontFamily: font.regular, fontSize: 12 },
  reset: { height: 28, paddingHorizontal: 12, borderRadius: 14, backgroundColor: color.raised, justifyContent: 'center' },
  resetLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  off: { opacity: 0.4 },
});
