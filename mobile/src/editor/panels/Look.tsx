import { Image } from 'expo-image';
import {
  Aperture,
  Blend,
  CircleDashed,
  Contrast,
  Droplet,
  Moon,
  Palette,
  Sun,
  SunDim,
  Thermometer,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useEffectEvent, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { call, edit, message, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import type { Adjust } from '../../../../src/lib/types';
import { LockNote, PanelFrame, PanelHead, PanelTabs, SideRow, SliderRow } from '../parts';
import { MAIN_TRACK, mainClips, useEditor } from '../state';
import { peek, useLock } from '../styles';

const NO_ADJUST: Adjust = {
  exposure: 0,
  tint: 0,
  highlights: 0,
  shadows: 0,
  fade: 0,
  brightness: 0,
  contrast: 0,
  saturation: 0,
  temperature: 0,
  vignette: 0,
};

/** The desktop's filters (src/lib/presets.ts): each is a set of adjustments the engine grades with. */
const FILTERS: { id: string; label: string; adjust: Adjust }[] = [
  { id: 'none', label: 'None', adjust: NO_ADJUST },
  { id: 'vivid', label: 'Vivid', adjust: { ...NO_ADJUST, brightness: 0.03, contrast: 0.15, saturation: 0.35 } },
  { id: 'warm', label: 'Warm', adjust: { ...NO_ADJUST, saturation: 0.1, temperature: 0.35 } },
  { id: 'cool', label: 'Cool', adjust: { ...NO_ADJUST, brightness: 0.02, temperature: -0.35 } },
  { id: 'mono', label: 'Mono', adjust: { ...NO_ADJUST, contrast: 0.2, saturation: -1 } },
  { id: 'fade', label: 'Fade', adjust: { ...NO_ADJUST, fade: 0.6, contrast: -0.1, saturation: -0.2 } },
  {
    id: 'moody',
    label: 'Moody',
    adjust: { ...NO_ADJUST, shadows: -0.5, brightness: -0.05, contrast: 0.3, saturation: -0.2, temperature: -0.1, vignette: 0.45 },
  },
  { id: 'punch', label: 'Punch', adjust: { ...NO_ADJUST, contrast: 0.5, saturation: 0.1, vignette: 0.25 } },
];

export const ADJUSTS: { key: keyof Adjust; label: string; min: number; Icon: LucideIcon }[] = [
  { key: 'brightness', label: 'Brightness', min: -100, Icon: Sun },
  { key: 'contrast', label: 'Contrast', min: -100, Icon: Contrast },
  { key: 'saturation', label: 'Saturation', min: -100, Icon: Droplet },
  { key: 'temperature', label: 'Temperature', min: -100, Icon: Thermometer },
  { key: 'vignette', label: 'Vignette', min: 0, Icon: CircleDashed },
  { key: 'exposure', label: 'Exposure', min: -100, Icon: Aperture },
  { key: 'highlights', label: 'Highlights', min: -100, Icon: SunDim },
  { key: 'shadows', label: 'Shadows', min: -100, Icon: Moon },
  { key: 'tint', label: 'Tint', min: -100, Icon: Palette },
  { key: 'fade', label: 'Fade', min: 0, Icon: Blend },
];

const KEYS = Object.keys(NO_ADJUST) as (keyof Adjust)[];
const scaled = (a: Adjust, k: number) => Object.fromEntries(KEYS.map((key) => [key, a[key] * k])) as Adjust;
const same = (a: Adjust, b: Adjust) => KEYS.every((k) => Math.abs(a[k] - b[k]) < 0.005);

/** The filter `adjust` is and at what strength, 0 to 1, if it is one. */
function filterOf(adjust: Adjust): { id: string; k: number } | null {
  for (const f of FILTERS) {
    const key = KEYS.find((k) => f.adjust[k] !== 0);
    if (!key) {
      if (same(adjust, NO_ADJUST)) return { id: f.id, k: 1 };
      continue;
    }
    const k = adjust[key] / f.adjust[key];
    if (k > 0.004 && k <= 1.001 && same(adjust, scaled(f.adjust, k))) return { id: f.id, k };
  }
  return null;
}

/** The main track's picture clip at `tUs`, or the nearest before it. */
function clipAt(project: Project, tUs: number): Clip | null {
  const clips = project.tracks.find((t) => t.id === MAIN_TRACK)?.clips.filter((c) => c.content.type === 'media') ?? [];
  return (
    clips.find((c) => c.startUs <= tUs && tUs < c.startUs + c.durationUs) ??
    clips.filter((c) => c.startUs <= tUs).at(-1) ??
    clips[0] ??
    null
  );
}

/** `project` with `clipId` graded by `adjust`. */
function withAdjust(project: Project, clipId: string, adjust: Adjust): Project {
  return {
    ...project,
    tracks: project.tracks.map((t) => ({
      ...t,
      clips: t.clips.map((c) => (c.id === clipId && c.content.type === 'media' ? { ...c, content: { ...c.content, adjust } } : c)),
    })),
  };
}

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

export function LookTool({ project }: { project: Project }) {
  const clipId = useEngine((s) => clipAt(project, s.transport.tUs)?.id ?? null);
  const lock = useLock();
  const [tab, setTab] = useState<'filters' | 'adjust'>('filters');
  const [key, setKey] = useState<keyof Adjust>('brightness');
  const clip = mainClips(project).find((c) => c.id === clipId) ?? null;
  const content = clip?.content.type === 'media' ? clip.content : null;
  const asset = content ? project.assets.find((a) => a.id === content.assetId) : undefined;
  useEffect(() => () => void peek(), []);
  useEffect(() => {
    useEditor.setState({ marked: clipId });
    return () => useEditor.setState({ marked: null });
  }, [clipId]);

  if (!clip || !content) {
    return (
      <PanelFrame>
        <PanelHead title="Look" />
        <Text style={styles.note}>Add a video first.</Text>
      </PanelFrame>
    );
  }
  const adjust = content.adjust;
  const apply = (next: Adjust, key?: string) => edit([{ type: 'updateClip', clipId: clip.id, adjust: next }], key).catch(fail);
  const others = mainClips(project).filter((c) => c.content.type === 'media' && !same(c.content.adjust, adjust));
  const applyToAll = () => edit(others.map((c) => ({ type: 'updateClip', clipId: c.id, adjust }))).catch(fail);
  const show = (next: Adjust) => peek(withAdjust(project, clip.id, next));
  const filter = filterOf(adjust);
  const chosen = FILTERS.find((f) => f.id === filter?.id);
  const open = (k: keyof Adjust) => {
    setKey(k);
    setTab('adjust');
  };
  const row = ADJUSTS.find((a) => a.key === key)!;

  return (
    <PanelFrame>
      <PanelHead
        title="Look"
        detail={asset?.path.split('/').pop()}
        right={
          others.length > 0 && (
            <Pressable
              accessibilityRole="button"
              accessibilityHint={`Gives the ${others.length} other main-track clips this clip's look`}
              disabled={!!lock}
              onPress={applyToAll}
              style={[styles.all, lock && styles.off]}>
              <Text style={styles.allLabel}>Apply to all</Text>
            </Pressable>
          )
        }
      />
      <PanelTabs
        tabs={[
          { id: 'filters', label: 'Filters' },
          { id: 'adjust', label: 'Adjust' },
        ]}
        value={tab}
        onChange={setTab}
        label="Look"
      />
      <LockNote reason={lock} />
      <View pointerEvents={lock ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        {tab === 'filters' ? (
          <>
            <FilterRow
              project={project}
              clip={clip}
              tUs={useEngine.getState().transport.tUs}
              chosen={filter?.id ?? CUSTOM}
              custom={filter ? null : adjust}
              onPick={(f) => f.id !== CUSTOM && apply(f.adjust)}
            />
            {chosen && chosen.id !== 'none' && (
              <SliderRow
                label="Intensity"
                value={Math.round((filter?.k ?? 1) * 100)}
                min={1}
                max={100}
                onMove={(v) => show(scaled(chosen.adjust, v / 100))}
                onDone={(v, key) => apply(scaled(chosen.adjust, v / 100), key)}
              />
            )}
            <Chips current={null} onPick={open} />
          </>
        ) : (
          <>
            <Chips current={key} onPick={setKey} />
            <SliderRow
              label={row.label}
              value={Math.round(adjust[key] * 100)}
              min={row.min}
              max={100}
              onMove={(v) => show({ ...adjust, [key]: v / 100 })}
              onDone={(v, drag) => apply({ ...adjust, [key]: v / 100 }, drag)}
            />
          </>
        )}
      </View>
    </PanelFrame>
  );
}

export function Chips({ current, onPick }: { current: keyof Adjust | null; onPick: (key: keyof Adjust) => void }) {
  return (
    <SideRow>
      {(reveal) =>
        ADJUSTS.map(({ key, label, Icon }) => {
          const on = key === current;
          return (
            <Pressable
              key={key}
              accessibilityRole="button"
              accessibilityState={{ selected: on }}
              hitSlop={{ top: 4, bottom: 4 }}
              onPress={() => onPick(key)}
              onLayout={on ? reveal : undefined}
              style={[styles.chip, on && styles.chipOn]}>
              <Icon size={14} color={on ? color.accent : color.muted} />
              <Text style={[styles.chipLabel, on && { color: color.accent }]}>{label}</Text>
            </Pressable>
          );
        })
      }
    </SideRow>
  );
}

const TILE = { width: 58, height: 76 };
const CUSTOM = 'custom';

/**
 * Each filter on the clip's own frame, drawn by the engine from a changed copy of the project, after the clip's own
 * grade first when it is no filter.
 */
function FilterRow({
  project,
  clip,
  tUs,
  chosen,
  custom,
  onPick,
}: {
  project: Project;
  clip: Clip;
  tUs: number;
  chosen: string;
  custom: Adjust | null;
  onPick: (f: (typeof FILTERS)[number]) => void;
}) {
  const tiles = custom ? [{ id: CUSTOM, label: 'Custom', adjust: custom }, ...FILTERS] : FILTERS;
  const customKey = custom ? JSON.stringify(custom) : '';
  const [drawn, setDrawn] = useState<Record<string, string>>({});
  const at = tUs >= clip.startUs && tUs < clip.startUs + clip.durationUs ? tUs : clip.startUs + clip.durationUs / 3;
  const scrubbing = useEngine((s) => s.transport.playing || s.scrubbing);
  const moment = Math.round(at / 500_000);
  const draw = useEffectEvent(async (live: () => boolean) => {
    const pictures: Project = { ...project, tracks: project.tracks.filter((t) => t.kind === 'video') };
    const k = Math.max((TILE.width * 3) / project.canvas.width, (TILE.height * 3) / project.canvas.height);
    const size = { width: Math.round(project.canvas.width * k) & ~1, height: Math.round(project.canvas.height * k) & ~1 };
    for (const f of tiles) {
      const path = await call<string>('frame', { ...size, tUs: Math.round(at), project: withAdjust(pictures, clip.id, f.adjust) });
      if (!live()) return;
      setDrawn((t) => ({ ...t, [f.id]: `file://${path}` }));
    }
  });
  useEffect(() => {
    if (scrubbing) return;
    let live = true;
    draw(() => live).catch(() => {});
    return () => {
      live = false;
    };
  }, [clip.id, moment, scrubbing, customKey]);
  return (
    <SideRow>
      {(reveal) =>
        tiles.map((f) => {
          const on = f.id === chosen;
          return (
            <Pressable
              key={f.id}
              accessibilityRole="button"
              accessibilityLabel={f.label}
              accessibilityState={{ selected: on }}
              onPress={() => onPick(f)}
              onLayout={on ? reveal : undefined}
              style={styles.filter}>
              <View style={[styles.thumb, on && styles.thumbOn]}>
                {drawn[f.id] && <Image source={{ uri: drawn[f.id] }} contentFit="cover" style={StyleSheet.absoluteFill} />}
              </View>
              <Text style={[styles.filterLabel, on && { color: color.fg }]}>{f.label}</Text>
            </Pressable>
          );
        })
      }
    </SideRow>
  );
}

const styles = StyleSheet.create({
  body: { gap: 14 },
  off: { opacity: 0.4 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  filter: { alignItems: 'center', gap: 6 },
  thumb: { ...TILE, borderRadius: 8, overflow: 'hidden', backgroundColor: color.raised, borderWidth: 2, borderColor: 'transparent' },
  thumbOn: { borderColor: color.accent },
  filterLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  chip: {
    height: 36,
    paddingHorizontal: 12,
    gap: 6,
    borderRadius: 18,
    backgroundColor: color.raised,
    flexDirection: 'row',
    alignItems: 'center',
  },
  chipOn: { backgroundColor: '#2997ff26' },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  all: { height: 30, paddingHorizontal: 12, borderRadius: 15, backgroundColor: color.raised, justifyContent: 'center' },
  allLabel: { color: color.accent, fontFamily: font.medium, fontSize: 12 },
});
