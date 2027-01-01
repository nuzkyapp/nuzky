import { useEffect, useRef, useState } from 'react';
import { PanResponder, StyleSheet, Text, View, type GestureResponderEvent } from 'react-native';
import { create } from 'zustand';

import { NO_FLIPS, flipsOf, recordedFrame } from '../../../../src/lib/flip';
import { alongQuad, type Pt } from '../../../../src/lib/hit';
import { findClip, mainClips } from '../../../../src/lib/project';
import { COMMON_GREEN, KEY_AMOUNTS, KEY_START, hasHue, isKeyed, keyOf, type ScreenKey } from '../../../../src/lib/screenKey';
import { call, fail, playhead, result, sessionEpoch, useEngine } from '../../engine';
import { color as tint, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { changeClips, showChange, type Change } from '../clipActions';
import { HeadButton, Slide, Switch } from '../controls';
import { placeCanvas, useLayers } from '../layers';
import { ColorRow, Note } from '../parts';
import { endEdits } from '../previewEdits';
import { openPanel, useEditor, useLock, type Item } from '../state';
import { passEntry, showClips } from '../steps';
import { ToolPanel } from '../ToolPanel';

const COMMON_BLUE = '#0047bb';
const TAP = 'Tap the green or blue screen in the preview';

type Picking = { clipId: string; ids: string[]; said: string };
type State = {
  /** Clips whose screen's color is being looked for. */
  finding: string[];
  /** Clips where no screen was found and no color was picked since. */
  notFound: string[];
  /** The clip that shows its screen in the preview while the color for `ids` is picked there, and what to do. */
  picking: Picking | null;
  /** The key each clip had when it was turned off, and of which file, so turning it on again brings it back. */
  last: Record<string, { assetId: string; key: ScreenKey }>;
};
const NOTHING: State = { finding: [], notFound: [], picking: null, last: {} };
const useKey = create<State>(() => NOTHING);

useEngine.subscribe(({ snapshot: now }, { snapshot: before }) => {
  if (now?.sessionEpoch !== before?.sessionEpoch) useKey.setState(NOTHING);
});

const without = (all: string[], ids: string[]) => all.filter((id) => !ids.includes(id));

let picks = 0;
const stopPicking = () => {
  picks++;
  useKey.setState({ picking: null });
};

export const usePickingScreen = () => useKey((s) => s.picking !== null);

/** Changes the key of the clips that have one, or with a color also of those that don't. */
const setKey =
  (change: Partial<Omit<ScreenKey, 'type'>>): Change =>
  ({ clip }) => {
    const now = keyOf(clip);
    const color = change.color ?? now?.color;
    if (clip.content.type !== 'media' || !color) return null;
    return { type: 'updateClip', clipId: clip.id, chromaKey: { type: 'color', ...KEY_START, ...now, ...change, color } };
  };

function setColor(ids: string[], color: string, key?: string) {
  useKey.setState((s) => ({ notFound: without(s.notFound, ids) }));
  return changeClips(ids, setKey({ color }), key);
}

function turnOff(clips: Clip[]) {
  const ids = clips.map((c) => c.id);
  useKey.setState((s) => {
    const last = { ...s.last };
    for (const clip of clips) {
      const key = keyOf(clip);
      if (key && clip.content.type === 'media' && !s.notFound.includes(clip.id)) last[clip.id] = { assetId: clip.content.assetId, key };
    }
    return { last, picking: null, finding: without(s.finding, ids), notFound: without(s.notFound, ids) };
  });
  return changeClips(ids, ({ clip }) => (keyOf(clip) ? { type: 'updateClip', clipId: clip.id, chromaKey: { type: 'none' } } : null));
}

/** Finds the screen of each clip without a key and takes it out, as one undo step; a clip that had a key before it was
 * turned off gets that one back. */
async function turnOn(clips: Clip[]) {
  const ids = clips.filter((c) => !keyOf(c)).map((c) => c.id);
  const epoch = sessionEpoch();
  const { last } = useKey.getState();
  const before = new Map(
    clips.flatMap(({ id, content }) =>
      content.type === 'media' && last[id]?.assetId === content.assetId ? [[id, last[id].key] as const] : [],
    ),
  );
  const fresh = ids.filter((id) => !before.has(id));
  useKey.setState((s) => ({ finding: [...without(s.finding, ids), ...ids] }));
  const wanted = () => epoch === sessionEpoch() && ids.every((id) => useKey.getState().finding.includes(id));
  try {
    const colors = fresh.length > 0 ? await result<(string | null)[]>('findScreens', { clipIds: fresh, epoch }) : [];
    if (!wanted()) return;
    const found = new Map(fresh.map((id, i) => [id, colors[i]]));
    await changeClips(ids, ({ clip }) =>
      clip.content.type === 'media' && !keyOf(clip)
        ? {
            type: 'updateClip',
            clipId: clip.id,
            chromaKey: before.get(clip.id) ?? { type: 'color', ...KEY_START, color: found.get(clip.id) ?? COMMON_GREEN },
          }
        : null,
    );
    if (wanted()) useKey.setState((s) => ({ notFound: [...without(s.notFound, ids), ...fresh.filter((id) => !found.get(id))] }));
  } finally {
    if (epoch === sessionEpoch()) useKey.setState((s) => ({ finding: without(s.finding, ids) }));
  }
}

/** Shows the clip under the playhead, else the first one, with its screen in the preview, to tap its color there. */
function startPicking(clips: Clip[]) {
  if (useEngine.getState().transport.playing) call('pause').catch(() => {});
  showClips(clips);
  const at = playhead();
  const clip = clips.find((c) => at >= c.startUs && at < c.startUs + c.durationUs) ?? clips[0];
  passEntry(useEngine.getState().snapshot!, [clip.id]);
  useKey.setState({ picking: { clipId: clip.id, ids: clips.map((c) => c.id), said: TAP } });
}

/** Takes the color of the clip at `at`, a point of its whole upright picture, and ends the picking; of several points
 * tapped quickly the last one counts. */
async function pick(picking: Picking, at: Pt) {
  const [mine, epoch] = [++picks, sessionEpoch()];
  const current = () => mine === picks && epoch === sessionEpoch() && useKey.getState().picking?.clipId === picking.clipId;
  const say = (said: string) => current() && useKey.setState({ picking: { ...picking, said } });
  if (at.some((v) => v < 0 || v > 1)) return say('Tap inside the clip');
  const color = await result<string>('pickScreen', { clipId: picking.clipId, tUs: Math.round(playhead()), at, epoch });
  if (!current()) return;
  if (!hasHue(color)) return say('That is gray. Tap the green or blue screen');
  stopPicking();
  await setColor(picking.ids, color);
}

/** Takes a green or blue screen out of videos and pictures, so what is under them shows. While its color is picked only
 * the head stays, which leaves the preview room to tap in. */
export function ChromaKeyPanel({ project, items }: { project: Project; items: Item[] }) {
  const lock = useLock();
  const { finding, notFound, picking } = useKey();
  const clips = items.map((i) => i.clip);
  const ids = clips.map((c) => c.id);
  const batch = ids.join();
  const keys = clips.map(keyOf);
  const [first] = keys.filter((k) => k !== null);
  const looking = ids.some((id) => finding.includes(id));
  const lost = clips.filter((c) => notFound.includes(c.id));
  const gray = clips.filter((c, i) => keys[i] && !hasHue(keys[i].color));
  const lacking = lost.length > 0 ? lost : gray;
  const main = mainClips(project);
  const bare = clips.some(
    (c) => isKeyed(c) && c.content.type === 'media' && (c.content.background?.type ?? 'none') === 'none' && main.some((m) => m.id === c.id),
  );
  const same = keys.every((k) => k?.color === first?.color);
  useEffect(() => stopPicking, [batch]);
  return (
    <ToolPanel
      title="Chroma key"
      detail={looking ? "Finding the screen's color…" : undefined}
      right={
        picking ? (
          <HeadButton label="Cancel" always onPress={stopPicking} />
        ) : (
          first && !looking && <HeadButton label="Pick color" onPress={() => startPicking(clips)} />
        )
      }>
      {picking ? (
        <Text accessibilityLiveRegion="polite" style={styles.said}>
          {picking.said}
        </Text>
      ) : (
        <Switch
          label="Remove the green or blue screen"
          on={keys.map((k) => k !== null || looking)}
          onChange={(on) => (on ? turnOn(clips) : turnOff(clips)).catch(fail)}
        />
      )}
      {first && !looking && !picking && (
        <>
          <ColorRow
            label="Screen color"
            colors={[COMMON_GREEN, COMMON_BLUE]}
            value={same ? first.color : null}
            disabled={!!lock}
            onMove={(color) => showChange(ids, setKey({ color }))}
            onPick={(color, key) => setColor(ids, color, key).catch(fail).finally(endEdits)}
          />
          {KEY_AMOUNTS.map(({ key, label }) => (
            <Slide
              key={key}
              ids={ids}
              label={label}
              values={keys.flatMap((k) => (k ? [k[key]] : []))}
              min={0}
              max={100}
              change={(v) => (item, project) => (keyOf(item.clip) ? setKey({ [key]: v })(item, project) : null)}
            />
          ))}
          {lacking.length > 0 && (
            <Note
              text={lost.length > 0 ? 'No green or blue screen was found.' : "Gray, black and white can't be removed."}
              action={lock ? undefined : 'Pick color'}
              onAction={() => startPicking(lacking)}
            />
          )}
          {bare && lacking.length === 0 && (
            <Note
              text="Nothing is behind this clip."
              action="Background"
              onAction={() => openPanel(useEditor.getState().picked ? 'pickBackground' : 'background')}
            />
          )}
        </>
      )}
    </ToolPanel>
  );
}

const RING = 44;
const STEP = 0.05;

/** A little in from the top left corner of the clip, a likelier place for the screen than its middle, in fractions of the frame. */
const cornerOf = (frame: Pt[] | undefined, cw: number, ch: number): Pt => {
  if (!frame) return [0.1, 0.1];
  const [from, right, , down] = frame;
  const inside = (axis: 0 | 1) => from[axis] + 0.12 * (right[axis] - from[axis]) + 0.2 * (down[axis] - from[axis]);
  return [Math.min(1, Math.max(0, inside(0) / cw)), Math.min(1, Math.max(0, inside(1) / ch))];
};

/**
 * Over the preview while the screen's color is picked: the clip shows its screen, a ring follows the finger, and where the
 * finger lifts the color is taken. A screen reader moves the ring and takes the color with its actions.
 */
export function ScreenPicker({ project, box }: { project: Project; box: { width: number; height: number } }) {
  const lock = useLock();
  const picking = useKey((s) => s.picking);
  const playing = useEngine((s) => s.transport.playing);
  const [layers] = useLayers(true);
  const [moved, setRing] = useState<Pt | null>(null);
  const clipId = picking?.clipId;
  const { cw, ch, k, ox, oy } = placeCanvas(project, box);
  const frame = layers.find((l) => l.clipId === clipId)?.frame as Pt[] | undefined;

  useEffect(() => {
    if (!clipId) return;
    call('unkeyed', { clipId }).catch(fail);
    return () => void call('unkeyed', { clipId: null }).catch(() => {});
  }, [clipId]);
  const rested = useRef(!playing);
  useEffect(() => {
    if ((playing && rested.current) || lock) stopPicking();
    rested.current ||= !playing;
  }, [playing, lock]);

  const within = (v: number) => Math.min(1, Math.max(0, v));
  const ring = moved ?? cornerOf(frame, cw, ch);
  const take = ([x, y]: Pt) => {
    if (!picking) return;
    if (!frame) return useKey.setState({ picking: { ...picking, said: "The clip isn't shown at the playhead" } });
    const clip = findClip(project, picking.clipId)?.clip;
    pick(picking, alongQuad(recordedFrame(frame, clip ? flipsOf(clip) : NO_FLIPS), [x * cw, y * ch])).catch(fail);
  };
  const at = (e: GestureResponderEvent): Pt => [(e.nativeEvent.locationX - ox) / (cw * k), (e.nativeEvent.locationY - oy) / (ch * k)];
  const follow = ([x, y]: Pt) => setRing([within(x), within(y)]);
  const now = useRef({ at, take, follow });
  now.current = { at, take, follow };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => now.current.follow(now.current.at(e)),
      onPanResponderMove: (e) => now.current.follow(now.current.at(e)),
      onPanResponderRelease: (e) => {
        const point = now.current.at(e);
        now.current.follow(point);
        now.current.take(point);
      },
    }),
  ).current;

  const move = (dx: number, dy: number) => () => setRing([within(ring[0] + dx * STEP), within(ring[1] + dy * STEP)]);
  const actions: Record<string, { label: string; run: () => void }> = {
    activate: { label: 'Take the color', run: () => take(ring) },
    left: { label: 'Move left', run: move(-1, 0) },
    right: { label: 'Move right', run: move(1, 0) },
    up: { label: 'Move up', run: move(0, -1) },
    down: { label: 'Move down', run: move(0, 1) },
  };
  return (
    <View
      accessible
      accessibilityRole="button"
      accessibilityLabel="Ring over the screen's color"
      accessibilityValue={{ text: `${Math.round(ring[0] * 100)} % across and ${Math.round(ring[1] * 100)} % down` }}
      accessibilityActions={Object.entries(actions).map(([name, { label }]) => ({ name, label }))}
      onAccessibilityAction={(e) => actions[e.nativeEvent.actionName]?.run()}
      style={StyleSheet.absoluteFill}
      {...responder.panHandlers}>
      <View pointerEvents="none" style={[styles.ring, { left: ox + ring[0] * cw * k - RING / 2, top: oy + ring[1] * ch * k - RING / 2 }]}>
        <View style={styles.inner} />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  said: { color: tint.muted, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  ring: { position: 'absolute', width: RING, height: RING, borderRadius: RING / 2, borderWidth: 1, borderColor: '#000000a0' },
  inner: { flex: 1, borderRadius: RING / 2, borderWidth: 2.5, borderColor: '#fff' },
});
