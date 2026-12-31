import { Check } from 'lucide-react-native';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Animated, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import type { PauseGhost } from '../../../src/lib/types';
import { mainClips } from '../editor/state';
import { Waveform } from '../editor/panels/Waveform';
import { Filmstrip, assetOf } from '../editor/timeline/ClipView';
import { loadStrip, useStrips } from '../editor/timeline/strips';
import { seek } from '../engine';
import { seconds, togglePause } from '../intro';
import { useReducedMotion } from '../phone';
import { FIXED_TEXT, color, font, time } from '../theme';
import type { Clip, Project } from '../types';
import { Dashed, pauseLabel } from './GhostLayer';
import { Arrive, EASE } from './motion';

const LINE = 46;
const GAP = 5;
const FILM = 0.6;
const BETWEEN = 3;
/** The narrowest pause, so its length can be read and a finger finds it. */
const NARROW = 52;
/** Two parts of a file this near one another were never cut apart. */
const JOINED_US = 1000;
const ZIP_MS = 260;
const ZIP_NEXT_MS = 70;
const ZIP_LONGEST_MS = 900;

type Piece = { clip: Clip; fromUs: number; toUs: number };
type Line = { startUs: number; endUs: number; pieces: Piece[]; pause: PauseGhost | null; cut: boolean };

/** The video folded like text: a line ends where the person stops talking, or where a pause was cut already. */
export function linesOf(project: Project, ghosts: PauseGhost[]): Line[] {
  const lines: Line[] = [];
  const clips = [...mainClips(project)].sort((a, b) => a.startUs - b.startUs);
  let line: Line | null = null;
  const end = (atUs: number, pause: PauseGhost | null, cut: boolean) => {
    lines.push({ ...(line ?? { startUs: atUs, pieces: [] }), endUs: atUs, pause, cut });
    line = null;
  };
  clips.forEach((clip, i) => {
    const clipEnd = clip.startUs + clip.durationUs;
    let from = clip.startUs;
    const add = (toUs: number) => {
      if (toUs <= from) return;
      line ??= { startUs: from, endUs: toUs, pieces: [], pause: null, cut: false };
      line.pieces.push({ clip, fromUs: from, toUs });
    };
    for (const ghost of ghosts) {
      if (ghost.startUs >= clipEnd || ghost.endUs <= from) continue;
      if (ghost.startUs >= clip.startUs) {
        add(ghost.startUs);
        end(ghost.startUs, ghost, false);
      }
      from = Math.min(clipEnd, ghost.endUs);
    }
    add(clipEnd);
    const next = clips[i + 1];
    if (next && line && !goesOn(clip, next)) end(clipEnd, null, true);
  });
  const rest = line as Line | null;
  if (rest) lines.push({ ...rest, endUs: rest.pieces.at(-1)!.toUs });
  return lines;
}

function goesOn({ content: a, durationUs }: Clip, { content: b }: Clip) {
  if (a.type !== 'media' || b.type !== 'media' || a.assetId !== b.assetId) return false;
  return Math.abs(a.sourceInUs + durationUs * a.speed - b.sourceInUs) <= JOINED_US;
}

/** One scale for all lines, in points per second, so that the longest with its pause fills the width. */
function scaleOf(lines: Line[], width: number) {
  const fits = lines.map(({ startUs, endUs, pause }) => {
    const said = Math.max(0.1, (endUs - startUs) / 1e6);
    const silent = pause ? (pause.endUs - pause.startUs) / 1e6 : 0;
    const whole = width / (said + silent);
    return pause && silent * whole < NARROW ? (width - NARROW) / said : whole;
  });
  return Math.min(...fits, 200);
}

/** The lines with their pauses; the kept ones are solid. `cutting` closes the marked pauses from the first to the last. */
export function VoiceLines({
  project,
  ghosts,
  kept,
  width,
  cutting,
}: {
  project: Project;
  ghosts: PauseGhost[];
  kept: string[];
  width: number;
  cutting: boolean;
}) {
  const frozen = useRef<{ lines: Line[]; project: Project } | null>(null);
  const now = useMemo(() => linesOf(project, ghosts), [project, ghosts]);
  if (!cutting || !frozen.current) frozen.current = { lines: now, project };
  const { lines, project: drawn } = frozen.current;
  const zoom = scaleOf(lines, width);
  let closing = 0;
  return (
    <ScrollView showsVerticalScrollIndicator={false} contentContainerStyle={styles.lines}>
      {lines.map((line, i) => {
        const stays = !!line.pause && kept.includes(line.pause.key);
        const said = ((line.endUs - line.startUs) / 1e6) * zoom;
        return (
          <Arrive key={line.startUs} order={Math.min(i, 12)} style={styles.line}>
            {said > 0 && <Said line={line} project={drawn} width={said} zoom={zoom} />}
            {line.cut && (
              <View accessible accessibilityLabel="Pause, cut" style={styles.done}>
                <Check size={14} color={color.ok} strokeWidth={2.5} />
                <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.doneLabel}>
                  Cut
                </Text>
              </View>
            )}
            {line.pause && (
              <Tail
                ghost={line.pause}
                stays={stays}
                width={Math.max(NARROW, ((line.pause.endUs - line.pause.startUs) / 1e6) * zoom) - BETWEEN}
                order={cutting && !stays ? closing++ : null}
              />
            )}
          </Arrive>
        );
      })}
    </ScrollView>
  );
}

function Said({ line, project, width, zoom }: { line: Line; project: Project; width: number; zoom: number }) {
  const film = Math.round(LINE * FILM);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`What you say from ${time(line.startUs)} to ${time(line.endUs)}`}
      accessibilityHint="Moves the playhead there"
      onPress={(e) => seek(Math.round(line.startUs + (e.nativeEvent.locationX / zoom) * 1e6))}
      style={[styles.said, { width }]}>
      {line.pieces.map((piece) => (
        <Part
          key={piece.fromUs}
          piece={piece}
          project={project}
          film={film}
          zoom={zoom}
          left={((piece.fromUs - line.startUs) / 1e6) * zoom}
        />
      ))}
    </Pressable>
  );
}

function Part({
  piece: { clip, fromUs, toUs },
  project,
  film,
  zoom,
  left,
}: {
  piece: Piece;
  project: Project;
  film: number;
  zoom: number;
  left: number;
}) {
  const asset = assetOf(project, clip);
  const strip = useStrips((s) => (asset ? s[asset.path] : undefined));
  const unasked = !!asset && strip === undefined;
  useEffect(() => {
    if (unasked) loadStrip(asset);
  }, [unasked, asset]);
  const at = (us: number) => ((us - clip.startUs) / 1e6) * zoom;
  const [from, to] = [at(fromUs), at(toUs)];
  const pitch = Math.max(20, Math.round(film * Math.max(1.15, project.canvas.width / project.canvas.height)));
  return (
    <View pointerEvents="none" style={[styles.part, { left, width: to - from }]}>
      {strip && (
        <Filmstrip
          strip={strip}
          clip={clip}
          height={film}
          pitch={pitch}
          width={(clip.durationUs / 1e6) * zoom}
          from={from}
          to={to}
          zoom={zoom}
        />
      )}
      <View style={[styles.sound, { top: film }]}>
        <Waveform project={project} clip={clip} from={from} to={to} height={LINE - film} zoom={zoom} bars={color.muted} />
      </View>
    </View>
  );
}

function Tail({ ghost, stays, width, order }: { ghost: PauseGhost; stays: boolean; width: number; order: number | null }) {
  const still = useReducedMotion();
  const [open] = useState(() => new Animated.Value(1));
  useEffect(() => {
    if (order === null) return open.setValue(1);
    Animated.timing(open, {
      toValue: 0,
      duration: ZIP_MS,
      delay: still ? 0 : Math.min(ZIP_LONGEST_MS - ZIP_MS, order * ZIP_NEXT_MS),
      easing: EASE,
      useNativeDriver: true,
    }).start();
  }, [order, open, still]);
  return (
    <Animated.View style={{ marginLeft: BETWEEN, opacity: open, transformOrigin: 'left', transform: still ? [] : [{ scaleX: open }] }}>
      <Pressable
        accessibilityRole="checkbox"
        accessibilityLabel={pauseLabel(ghost, stays ? 'stays in the video' : undefined)}
        accessibilityState={{ checked: !stays }}
        accessibilityHint={stays ? 'Marks it to be cut' : 'Keeps it in the video'}
        disabled={order !== null}
        hitSlop={{ top: 2, bottom: 2, right: 12 }}
        onPress={() => togglePause(ghost.key)}
        style={[styles.pause, { width }, stays && styles.stays]}>
        {!stays && <Dashed width={width} height={LINE} radius={7} thick={1.75} />}
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.pauseLabel, stays && styles.staysLabel]}>
          {stays ? 'Kept' : `−${seconds(ghost.endUs - ghost.startUs)}`}
        </Text>
      </Pressable>
    </Animated.View>
  );
}

/** How long `count` pauses take to close one after another. */
export const zipMs = (count: number) => (count > 0 ? Math.min(ZIP_LONGEST_MS, ZIP_MS + count * ZIP_NEXT_MS) + 60 : 0);

const styles = StyleSheet.create({
  lines: { gap: GAP, paddingVertical: 12, paddingHorizontal: 16 },
  line: { height: LINE, flexDirection: 'row' },
  said: { height: LINE, borderRadius: 7, overflow: 'hidden', backgroundColor: '#101013' },
  part: { position: 'absolute', top: 0, bottom: 0, overflow: 'hidden' },
  sound: { position: 'absolute', left: 0, right: 0, bottom: 0, backgroundColor: '#101013' },
  done: { flexDirection: 'row', alignItems: 'center', gap: 5, paddingHorizontal: 11 },
  doneLabel: { color: '#8e8e96', fontFamily: font.semibold, fontSize: 13 },
  pause: { height: LINE, borderRadius: 7, alignItems: 'center', justifyContent: 'center', backgroundColor: '#ffffff14' },
  stays: { backgroundColor: color.raised },
  pauseLabel: { color: '#ffffff', fontFamily: font.semibold, fontSize: 13, fontVariant: ['tabular-nums'] },
  staysLabel: { color: color.fg },
});
