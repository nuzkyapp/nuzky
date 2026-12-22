import { Image } from 'expo-image';
import { router } from 'expo-router';
import { RefreshCw, RotateCcw, ScanFace, Trash2, WandSparkles } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { PanResponder, Pressable, ScrollView, StyleSheet, Text, View, type GestureResponderEvent } from 'react-native';

import { NO_FACE, candidateReason, lastCoverFrame } from '../../../../src/lib/coverParts';
import { DEFAULT_TRANSFORM } from '../../../../src/lib/presets';
import type { Thumbnail } from '../../../../src/lib/types';
import { makeCover } from '../../ai';
import { call, latestJob, result, useEngine } from '../../engine';
import { FIXED_TEXT, color, font, time, timecode } from '../../theme';
import type { Job, Project } from '../../types';
import { Button } from '../../ui';
import { fail } from '../controls';
import { Action, PanelTabs } from '../parts';
import { useLock } from '../state';
import { PlaceSliders } from './Place';
import { choose, editCover, framed, pickFrames, placedPart, removeCover, showCover, useCover, usePicks } from './state';

/** How many frames of the video the strip shows. */
const STRIP = 7;

const running = (job: Job | null) => !!job && !job.done;

/** Which frame of the video the cover shows, and with the picture selected, how it is placed. */
export function FrameTool({ project, cover, made, thumbs }: { project: Project; cover: Thumbnail; made: boolean; thumbs: string[] }) {
  const placing = useCover((s) => s.selected === 'frame');
  return (
    <View style={styles.tool}>
      <View style={styles.head}>
        <PanelTabs
          label="Picture"
          value={placing ? 'place' : 'moment'}
          onChange={(tab) => choose(tab === 'place' ? 'frame' : null)}
          tabs={[
            { id: 'moment', label: 'Choose frame' },
            { id: 'place', label: 'Zoom and place' },
          ]}
          style={styles.tabs}
        />
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.time}>
          {cover.image ? 'Image' : timecode(cover.timeUs)}
        </Text>
      </View>
      {placing ? (
        <>
          <PlaceSliders part="frame" transform={cover.frame} />
          <View style={styles.actions}>
            <Action label="Reset" Icon={RotateCcw} onPress={() => editCover(placedPart('frame', DEFAULT_TRANSFORM))} />
          </View>
        </>
      ) : (
        <>
          <Strip project={project} cover={cover} thumbs={thumbs} />
          <Picks project={project} cover={cover} />
          <Making project={project} made={made} />
        </>
      )}
    </View>
  );
}

/** The frames of the strip, drawn when the cover editor opens and again once the video has another length. */
export function useStrip(project: Project) {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const [thumbs, setThumbs] = useState<string[]>([]);
  const { width, height } = project.canvas;
  const last = lastCoverFrame(project);
  useEffect(() => {
    let live = true;
    const k = 160 / Math.max(width, height);
    result<string[]>('thumbs', { count: STRIP, width: Math.round(width * k) & ~1, height: Math.round(height * k) & ~1 }).then(
      (paths) => live && setThumbs(paths),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [epoch, last, width, height]);
  return thumbs;
}

/** The whole video as a strip of frames; a finger on it takes the frame there, one undo step per touch. */
function Strip({ project, cover, thumbs }: { project: Project; cover: Thumbnail; thumbs: string[] }) {
  const lock = useLock();
  const [width, setWidth] = useState(0);
  const last = Math.max(1, lastCoverFrame(project));
  const now = useRef({ width, last, lock });
  now.current = { width, last, lock };
  const at = useRef(0);
  const left = useRef(0);
  const follow = (e: GestureResponderEvent) => {
    const { width, last } = now.current;
    at.current = Math.max(0, Math.min(1, (e.nativeEvent.pageX - left.current) / Math.max(1, width))) * last;
    showCover(framed(at.current));
  };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => !now.current.lock,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: (e) => {
        left.current = e.nativeEvent.pageX - e.nativeEvent.locationX;
        follow(e);
      },
      onPanResponderMove: follow,
      onPanResponderRelease: () => void editCover(framed(at.current)),
      onPanResponderTerminate: () => void editCover(framed(at.current)),
    }),
  ).current;

  const mark = width / STRIP;
  const share = Math.min(1, cover.timeUs / last);
  const step = (dir: 1 | -1) => editCover(framed(Math.max(0, cover.timeUs + dir * 1e6)));
  return (
    <View
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel="Frame of the video"
      accessibilityValue={{ text: cover.image ? 'The cover is an image' : time(cover.timeUs, true) }}
      accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
      onAccessibilityAction={(e) => step(e.nativeEvent.actionName === 'increment' ? 1 : -1)}
      onLayout={(e) => setWidth(e.nativeEvent.layout.width)}
      style={styles.strip}
      {...responder.panHandlers}>
      <View pointerEvents="none" style={styles.frames}>
        {Array.from({ length: STRIP }, (_, i) => (
          <Image key={i} source={thumbs[i] && { uri: `file://${thumbs[i]}` }} style={styles.frame} />
        ))}
      </View>
      {!cover.image && <View pointerEvents="none" style={[styles.mark, { width: mark, left: share * (width - mark) }]} />}
    </View>
  );
}

/** Pick for me, and the frames it found, best first, with why the chosen one was picked. */
function Picks({ project, cover }: { project: Project; cover: Thumbnail }) {
  const job = useEngine(latestJob('cover-pick'));
  const picks = usePicks(project);
  const kept = useCover((s) => s.kept === cover.format);
  if (running(job))
    return (
      <View accessibilityLiveRegion="polite" style={styles.picks}>
        <Text numberOfLines={1} style={styles.working}>
          {job?.phase || 'Looking through the video'} · {Math.round((job?.progress ?? 0) * 100)} %
        </Text>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Stop picking frames"
          hitSlop={14}
          onPress={() => job && call('cancel', { id: job.id }).catch(fail)}>
          <Text style={styles.stop}>Stop</Text>
        </Pressable>
      </View>
    );
  if (picks.length === 0) return <Button kind="raised" height={44} Icon={ScanFace} label="Pick for me" onPress={pickFrames} />;
  const half = 1e6 / project.canvas.fps / 2;
  const chosen = cover.image ? undefined : picks.find((c) => Math.abs(c.timeUs - cover.timeUs) < half);
  const noFace = picks.every((c) => !c.face);
  const said =
    kept && !chosen
      ? 'Kept the frame you chose. The best one is first.'
      : noFace
        ? NO_FACE
        : chosen && candidateReason(chosen, cover.format);
  return (
    <View style={styles.found}>
      <View style={styles.picks}>
        <ScrollView
          horizontal
          accessibilityRole="radiogroup"
          accessibilityLabel="Frames for the cover"
          showsHorizontalScrollIndicator={false}
          contentContainerStyle={styles.pickList}>
          {picks.map((c) => (
            <Pressable
              key={c.timeUs}
              accessibilityRole="radio"
              accessibilityLabel={`Frame at ${time(c.timeUs, true)}, ${candidateReason(c, cover.format)}`}
              accessibilityState={{ selected: c === chosen }}
              onPress={() => editCover(framed(c.timeUs))}>
              <Image
                source={{ uri: `file://${c.still}` }}
                style={[
                  styles.pick,
                  { aspectRatio: Math.max(0.8, project.canvas.width / project.canvas.height) },
                  c === chosen && styles.pickOn,
                ]}
              />
            </Pressable>
          ))}
        </ScrollView>
        <Pressable accessibilityRole="button" accessibilityLabel="Pick again" onPress={pickFrames} style={styles.again}>
          <RefreshCw size={16} color={color.fg} />
        </Pressable>
      </View>
      {said && (
        <Text numberOfLines={2} style={styles.why}>
          {said}
        </Text>
      )}
    </View>
  );
}

/** Make it with AI, the main button until either cover is made, and Remove. */
function Making({ project, made }: { project: Project; made: boolean }) {
  const lock = useLock();
  return (
    <View style={styles.making}>
      <Button
        kind={project.thumbnails?.length ? 'raised' : 'prominent'}
        height={44}
        Icon={WandSparkles}
        label="Make it with AI"
        reason={lock}
        onPress={() => {
          router.back();
          makeCover().catch(fail);
        }}
        style={styles.main}
      />
      {made && (
        <Pressable accessibilityRole="button" accessibilityLabel="Remove the cover" onPress={removeCover} style={styles.remove}>
          <Trash2 size={18} color={color.danger} />
        </Pressable>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  tool: { gap: 12 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  tabs: { flex: 1 },
  time: { minWidth: 62, textAlign: 'right', color: color.muted, fontFamily: font.mono, fontSize: 12 },
  strip: { height: 44, borderRadius: 8, overflow: 'hidden' },
  frames: { flex: 1, flexDirection: 'row', gap: 1 },
  frame: { flex: 1, height: 44, backgroundColor: color.raised },
  mark: { position: 'absolute', top: 0, height: 44, borderRadius: 6, borderWidth: 2, borderColor: '#fff' },
  found: { gap: 6 },
  picks: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 8 },
  pickList: { gap: 8 },
  pick: { height: 56, borderRadius: 8, borderWidth: 2, borderColor: 'transparent', backgroundColor: color.raised },
  pickOn: { borderColor: '#fff' },
  again: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  why: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 16 },
  working: { flex: 1, color: color.muted, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  stop: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  actions: { flexDirection: 'row' },
  making: { flexDirection: 'row', gap: 8 },
  main: { flex: 1 },
  remove: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
});
