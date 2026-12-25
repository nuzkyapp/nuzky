import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { PanResponder, StyleSheet, View, type GestureResponderEvent } from 'react-native';
import Svg, { Path } from 'react-native-svg';
import { create } from 'zustand';

import {
  clipToFollow,
  firstBox,
  followedText,
  insideArea,
  regionOf,
  roomToFollow,
  shownArea,
  spanning,
  type Box,
} from '../../../../src/lib/framing';
import type { Pt } from '../../../../src/lib/hit';
import { transformAtPlayhead } from '../../../../src/lib/keyframes';
import { findClip } from '../../../../src/lib/project';
import { call, fail, latestJob, playhead, runJob, seek, sessionEpoch, useEngine, type Offer } from '../../engine';
import { say, sayDone } from '../../Messages';
import { color } from '../../theme';
import type { Clip, Project } from '../../types';
import { Button } from '../../ui';
import { undoOffer } from '../clipActions';
import { HeadButton, useReadout } from '../controls';
import { placeCanvas, useLayers } from '../layers';
import { Note } from '../parts';
import { openPanel, select, useEditor, useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';

/** The tool that keeps something in the frame, while whose panel is open the preview has the box to put around it. */
export const FOLLOW = 'follow';

const NO_ROOM = "The picture just fills the frame, so it can't move. Change the format or zoom in on the clip first.";
const FOLLOWING = 'Following the face now. Stop it first.';

/** The box around what to follow, in canvas pixels, and the corners of the clip's whole picture there. */
type Picking = { clipId: string; box: Box | null; frame: Pt[] | null };
const usePicking = create<Picking>(() => ({ clipId: '', box: null, frame: null }));

const videoOf = (project: Project, { content }: Clip) =>
  content.type === 'media' ? project.assets.find((a) => a.id === content.assetId && a.kind === 'video') : undefined;

export const canFollow = (project: Project, clip: Clip) => !!videoOf(project, clip);

/** Whether the picture at `tUs` can move to keep something in the frame. */
function hasRoom(project: Project, clip: Clip, tUs: number) {
  const asset = videoOf(project, clip);
  return !!asset && roomToFollow(asset, project.canvas, transformAtPlayhead(clip, tUs));
}

/** Whether the box stands in the preview: while the tool is open and the video rests. Without room to follow the
 * fingers go on moving the picture there, to zoom in on it. */
export function useFollowBox(project: Project, item: Item | null) {
  const open = useEditor((s) => s.panel === FOLLOW);
  const playing = useEngine((s) => s.transport.playing);
  const room = useReadout((tUs) => !!item && hasRoom(project, item.clip, tUs));
  return open && room && !playing;
}

/** Offers to choose what to follow in the video at the playhead, for when a reframe followed the wrong face; null where
 * no picture there can move. */
export function followOffer(): Offer | null {
  const project = useEngine.getState().snapshot?.project;
  const found = project && findClip(project, clipToFollow(project, playhead()) ?? '');
  if (!found || !hasRoom(project, found.clip, playhead())) return null;
  return {
    label: 'Choose what to follow',
    run: () => {
      select({ trackId: found.track.id, clipId: found.clip.id });
      openPanel(FOLLOW);
    },
  };
}

/** Follows what the box holds from the playhead through the clip, as one undo step; the message about it offers Undo. */
async function follow({ clipId, box, frame }: Picking) {
  if (!box || !frame) return;
  const epoch = sessionEpoch();
  const job = await runJob('follow', { clipId, atUs: Math.round(playhead()), region: regionOf(box, frame), epoch });
  if (epoch !== sessionEpoch() || !epoch || job.cancelled) return;
  if (job.error) throw new Error(job.error);
  const { revision } = job.result;
  if (revision === null) say(followedText(job.result));
  else sayDone(followedText(job.result), { sessionEpoch: epoch, revision }, undoOffer({ sessionEpoch: epoch, revision }));
  const { panel, selection } = useEditor.getState();
  if (panel === FOLLOW && selection?.clipId === clipId) openPanel(null);
}

/** Keeps a person or a thing in the frame through a video clip: the box in the preview goes around it, then Follow. */
export function FollowPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const job = useEngine(latestJob('follow'));
  const reframing = useEngine((s) => Object.values(s.jobs).some((j) => j.kind === 'reframe' && !j.done));
  const running = !!job && !job.done;
  const ready = usePicking((s) => s.clipId === clip.id && !!s.box && !!s.frame);
  const { inside, room } = useReadout((tUs) => ({
    inside: tUs >= clip.startUs && tUs < clip.startUs + clip.durationUs,
    room: hasRoom(project, clip, tUs),
  }));
  const playing = useEngine((s) => s.transport.playing);
  const opened = useEffectEvent(() => {
    const { transport } = useEngine.getState();
    if (transport.playing) call('pause').catch(() => {});
    if (transport.tUs < clip.startUs || transport.tUs >= clip.startUs + clip.durationUs) seek(clip.startUs);
  });
  useEffect(() => opened(), [clip.id]);
  const why =
    lock ??
    (reframing
      ? FOLLOWING
      : !room
        ? NO_ROOM
        : !inside
          ? 'Move the playhead back over the clip.'
          : playing
            ? 'Pause the video and put the box around what to follow.'
            : !ready
              ? "The clip isn't shown at the playhead."
              : null);
  const count = clip.keyframes.length;
  const replaces = count > 0 ? `Replaces ${count} ${count === 1 ? 'keyframe' : 'keyframes'}` : undefined;
  return (
    <ToolPanel
      title="Follow"
      detail={running ? `${job.phase || 'Following'} · ${Math.round((job.progress ?? 0) * 100)} %` : replaces}
      right={running && <HeadButton label="Stop" always onPress={() => call('cancel', { id: job.id }).catch(fail)} />}>
      {room ? (
        <Button
          label={running ? 'Following…' : 'Follow what the box holds'}
          height={44}
          disabled={running}
          reason={running ? null : why}
          onPress={() => follow(usePicking.getState()).catch(fail)}
        />
      ) : (
        <Note text={NO_ROOM} />
      )}
    </ToolPanel>
  );
}

const CORNER_PT = 26;
/** A press that moves less than this places the box there instead of drawing a new one. */
const TAP_PT = 8;
const MIN_PT = 24;

type Hold = { start: Pt; box: Box; corner: number | null; within: boolean; moved: boolean };

const cornersOf = ([x, y, w, h]: Box): Pt[] => [
  [x, y],
  [x + w, y],
  [x + w, y + h],
  [x, y + h],
];

/**
 * The box over the clip's picture in the preview, with the rest dimmed: a finger inside it moves it, on a corner sizes
 * it, outside it draws a new one, and a tap puts it there. It stays on the picture.
 */
export function FollowBox({ project, clip, box: room }: { project: Project; clip: Clip; box: { width: number; height: number } }) {
  const lock = useLock();
  const running = useEngine((s) => !!latestJob('follow')(s) && !latestJob('follow')(s)!.done);
  const [layers] = useLayers(true);
  const [area, setArea] = useState<Box | null>(null);
  const box = usePicking((s) => (s.clipId === clip.id ? s.box : null));
  const place = placeCanvas(project, room);
  const { k, ox, oy, cw, ch } = place;
  const layer = layers.find((l) => l.clipId === clip.id);
  const { canvas } = project;
  useEffect(() => {
    const shown = layer ? shownArea(layer, canvas) : null;
    setArea(shown);
    usePicking.setState((s) => {
      const kept = s.clipId === clip.id ? s.box : null;
      return {
        clipId: clip.id,
        frame: layer ? (layer.frame as Pt[]) : null,
        box: shown ? insideArea(kept ?? firstBox(shown), shown, 1) : kept,
      };
    });
  }, [layer, canvas, clip.id]);
  useEffect(() => () => usePicking.setState({ clipId: '', box: null, frame: null }), []);

  const off = !!lock || running;
  const now = useRef({ box, area, k, ox, oy, off });
  now.current = { box, area, k, ox, oy, off };
  const held = useRef<Hold | null>(null);
  const setBox = (next: Box) => {
    const { area, k } = now.current;
    if (area) usePicking.setState({ box: insideArea(next, area, MIN_PT / k) });
  };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => !now.current.off && !!now.current.box,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e: GestureResponderEvent) => {
        const { box, k, ox, oy } = now.current;
        if (!box) return;
        const start: Pt = [(e.nativeEvent.locationX - ox) / k, (e.nativeEvent.locationY - oy) / k];
        const far = cornersOf(box).map((c) => Math.hypot(c[0] - start[0], c[1] - start[1]));
        const nearest = far.indexOf(Math.min(...far));
        // The middle of a small box is left to move it.
        const reach = Math.min(CORNER_PT / k, Math.max(box[2], box[3]) / 2.5);
        const within = start[0] >= box[0] && start[0] <= box[0] + box[2] && start[1] >= box[1] && start[1] <= box[1] + box[3];
        const corner = far[nearest] <= (within ? reach : CORNER_PT / k) ? nearest : null;
        held.current = { start, box, corner, within, moved: false };
      },
      onPanResponderMove: (_, g) => {
        const h = held.current;
        if (!h) return;
        h.moved ||= Math.hypot(g.dx, g.dy) >= TAP_PT;
        if (!h.moved) return;
        const { k } = now.current;
        const [dx, dy] = [g.dx / k, g.dy / k];
        const [x, y, w, hh] = h.box;
        if (h.corner !== null) {
          const corners = cornersOf(h.box);
          const [cx, cy] = corners[h.corner];
          setBox(spanning(corners[(h.corner + 2) % 4], [cx + dx, cy + dy]));
        } else if (h.within) setBox([x + dx, y + dy, w, hh]);
        else setBox(spanning(h.start, [h.start[0] + dx, h.start[1] + dy]));
      },
      onPanResponderRelease: () => {
        const h = held.current;
        held.current = null;
        if (h && !h.moved && h.corner === null && !h.within)
          setBox([h.start[0] - h.box[2] / 2, h.start[1] - h.box[3] / 2, h.box[2], h.box[3]]);
      },
      onPanResponderTerminate: () => void (held.current = null),
    }),
  ).current;

  if (!box || !area) return null;
  const [x, y, w, h] = [ox + box[0] * k, oy + box[1] * k, box[2] * k, box[3] * k];
  /** What a screen reader does with the box: moves it by a tenth of the picture and sizes it. */
  const shift = (dx: number, dy: number) => () => setBox([box[0] + (dx * area[2]) / 10, box[1] + (dy * area[3]) / 10, box[2], box[3]]);
  const grow = (by: number) => () => setBox([box[0] + (box[2] * (1 - by)) / 2, box[1] + (box[3] * (1 - by)) / 2, box[2] * by, box[3] * by]);
  const actions: Record<string, { label?: string; run: () => void }> = {
    increment: { run: grow(1.2) },
    decrement: { run: grow(1 / 1.2) },
    left: { label: 'Move left', run: shift(-1, 0) },
    right: { label: 'Move right', run: shift(1, 0) },
    up: { label: 'Move up', run: shift(0, -1) },
    down: { label: 'Move down', run: shift(0, 1) },
  };
  const share = (v: number, of: number) => Math.round((v / of) * 100);
  return (
    <View
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel="Box around what to follow"
      accessibilityValue={{
        text: `${share(box[2], area[2])} % of the picture wide, ${share(box[0] + box[2] / 2 - area[0], area[2])} % across and ${share(box[1] + box[3] / 2 - area[1], area[3])} % down`,
      }}
      accessibilityState={{ disabled: off }}
      accessibilityActions={off ? [] : Object.entries(actions).map(([name, { label }]) => ({ name, label }))}
      onAccessibilityAction={(e) => actions[e.nativeEvent.actionName]?.run()}
      style={StyleSheet.absoluteFill}
      {...responder.panHandlers}>
      <Svg pointerEvents="none" style={StyleSheet.absoluteFill}>
        <Path
          d={`M${ox} ${oy}h${cw * k}v${ch * k}h${-cw * k}Z M${x} ${y}v${h}h${w}v${-h}Z`}
          fill="#000000"
          fillOpacity={0.5}
          fillRule="evenodd"
        />
      </Svg>
      <View pointerEvents="none" style={[styles.box, { left: x, top: y, width: w, height: h }]}>
        {[styles.topLeft, styles.topRight, styles.bottomRight, styles.bottomLeft].map((corner, i) => (
          <View key={i} style={[styles.corner, corner]} />
        ))}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  box: { position: 'absolute', borderWidth: 1.5, borderColor: color.fg },
  corner: {
    position: 'absolute',
    width: 14,
    height: 14,
    borderRadius: 7,
    backgroundColor: '#fff',
    borderWidth: 1,
    borderColor: '#00000055',
  },
  topLeft: { left: -8, top: -8 },
  topRight: { right: -8, top: -8 },
  bottomRight: { right: -8, bottom: -8 },
  bottomLeft: { left: -8, bottom: -8 },
});
