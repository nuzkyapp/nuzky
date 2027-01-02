import { ChevronsLeftRight } from 'lucide-react-native';
import { memo, useEffect, useReducer, useRef } from 'react';
import { PanResponder, Pressable, StyleSheet, View } from 'react-native';

import { useEngine } from '../../engine';
import { color, timecode } from '../../theme';
import type { Clip, Project, Track } from '../../types';
import { editedCaptions, useCaptionUi } from '../captions';
import { TRANSITIONS } from '../panels/Transition';
import { MAIN_TRACK, clipKind, selectCut, useEditor } from '../state';
import { COMPACT, ClipView, HEIGHT, cornerOf, fillOf } from './ClipView';
import { Closing, Gaps, SETTLE_MS, keyOf, useChange } from './Closing';
import { useMove, useTrim, type LiftHandlers } from './gestures';
import { clipAt, drawnWidth, lanePieces, type Shown } from './pieces';

const HANDLE = 10;
/** How wide a finger's target a trim handle is; on a short clip less of it lies over the clip. */
const HANDLE_HIT = 44;
/** Cuts between clips narrower than this show no marker, except the one at the playhead. */
const MARKED_CUT = 20;
/** The marker of a cut, and how far past it a tap still counts. */
const CUT_SIZE = 16;
const CUT_SLOP = 14;

export type TrimHandlers = {
  onTrim: (clipId: string, side: 'left' | 'right') => boolean;
  onTrimMove: (dx: number, pageX: number) => void;
  onTrimEnd: (keep: boolean) => void;
  /** Moves the side by a frame, for VoiceOver and TalkBack. */
  onTrimStep: (clipId: string, side: 'left' | 'right', dir: 1 | -1) => void;
};

/** The clips as a trim under the finger leaves them: on the main track what follows the clip's end moves with it. */
function trimmedClips(track: Track, trim: ReturnType<typeof useTrim.getState>['trim']): Clip[] {
  if (!trim) return track.clips;
  const { clip, side, result } = trim;
  const shift = track.id === MAIN_TRACK && side === 'right' ? result.durationUs - clip.durationUs : 0;
  return track.clips.map((c) => {
    if (c.id !== clip.id) return shift !== 0 && c.startUs > clip.startUs ? { ...c, startUs: c.startUs + shift } : c;
    const content =
      c.content.type === 'media' && result.sourceInUs !== undefined ? { ...c.content, sourceInUs: result.sourceInUs } : c.content;
    return { ...c, content, startUs: result.startUs, durationUs: result.durationUs };
  });
}

/** How tall the main track was until a moment ago, when it no longer stands alone. */
function useLeaving(tall: number | undefined) {
  const was = useRef(tall);
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  if (tall) was.current = tall;
  useEffect(() => {
    if (tall || !was.current) return;
    const settled = setTimeout(() => {
      was.current = undefined;
      redraw();
    }, 2 * SETTLE_MS);
    return () => clearTimeout(settled);
  }, [tall]);
  return tall ? undefined : was.current;
}

/** Whether `clip` is the next piece of the same file as `before`, right after it. */
const goesOn = (before: Clip, clip: Clip) =>
  before.content.type === 'media' &&
  clip.content.type === 'media' &&
  before.content.assetId === clip.content.assetId &&
  Math.abs(before.startUs + before.durationUs - clip.startUs) < 1000;

/** One track's clips, with the cuts between those of the main track and the frame and handles of the selected one. */
export const Lane = memo(function Lane({
  track,
  project,
  zoom,
  origin,
  view,
  compact,
  strip,
  tall,
  missing,
  selectedClip,
  handlers,
  trimming,
}: {
  track: Track;
  project: Project;
  zoom: number;
  /** Where the video starts in the lanes. */
  origin: number;
  /** The part of the lanes near the screen, which is all that is drawn. */
  view: [number, number];
  compact?: boolean;
  /** How tall it is drawn in a strip over an open panel. */
  strip?: number;
  /** How tall the main track is drawn when it stands alone. */
  tall?: number;
  missing: string[];
  selectedClip: string | null;
  handlers: LiftHandlers;
  trimming: TrimHandlers;
}) {
  const kind = clipKind(track);
  const height = (kind === 'video' && (strip ?? tall)) || (compact ? COMPACT : HEIGHT)[kind];
  const picked = useEditor((s) => s.picked);
  const marked = useEditor((s) => s.marked);
  const cut = useEditor((s) => s.cut);
  const translation = useCaptionUi((s) => s.translation);
  const captionsOpen = useEditor((s) => s.panel === 'captions') && editedCaptions(project, translation)?.id === track.id;
  const quiet = useEditor((s) => !!s.selection || (s.panel !== null && s.panel !== 'transition'));
  const main = track.id === MAIN_TRACK;
  const nearest = useEngine((s) => (main ? nearestCut(track.clips, s.transport.tUs) : null));
  const lifted = useMove((s) => s.move?.ids ?? null);
  const trim = useTrim((s) => (s.trim?.track.id === track.id ? s.trim : null));
  const x = (us: number) => origin + (us / 1e6) * zoom;
  const leaving = useLeaving(main ? tall : undefined);
  const standing = tall ?? leaving;
  const change = useChange(track.clips, !!tall && kind === 'video');
  const clips = trimmedClips(track, trim);
  const apart = [...(selectedClip ? [selectedClip] : []), ...(lifted ? lifted.slice(0, 1) : [])].filter((id) =>
    clips.some((c) => c.id === id),
  );
  const { shown, bands } = lanePieces(clips, x, view, apart);
  const chosen = picked === null && !lifted ? clips.find((c) => c.id === selectedClip) : undefined;
  const isMarked = (id: string) => id === selectedClip || id === marked || !!picked?.includes(id) || captionsOpen;
  const off = track.hidden || (track.muted && kind === 'audio');
  const kept = new Set(tall && change ? clips.map(keyOf) : []);
  const continued = new Set(clips.filter((clip, i) => i > 0 && goesOn(clips[i - 1], clip)).map((clip) => clip.id));
  const named = trim ? (clip: Clip) => clip.id : keyOf;
  const draw = ({ clip, ...place }: Shown, own?: LiftHandlers, high = tall) => (
    <ClipView
      key={clip.id}
      clip={clip}
      kind={kind}
      project={project}
      {...place}
      zoom={zoom}
      compact={compact}
      strip={strip}
      tall={high}
      selected={isMarked(clip.id)}
      framed={clip.id === chosen?.id}
      continued={continued.has(clip.id)}
      lifted={!!lifted?.includes(clip.id)}
      off={off}
      muted={track.muted}
      flags={Number(!!track.hidden) + Number(!!track.muted) + Number(!!track.locked)}
      missing={clip.content.type === 'media' && missing.includes(clip.content.assetId)}
      handlers={own}
    />
  );
  return (
    <>
      {bands.map((band) => (
        <Pressable
          key={band.clips[0].id}
          accessibilityRole="button"
          accessibilityLabel={band.clips.length === 1 ? '1 clip' : `${band.clips.length} clips`}
          onPress={(e) => handlers.onTap(clipAt(band, band.left + e.nativeEvent.locationX, x).id)}
          style={[
            styles.band,
            { left: band.left, width: band.width, backgroundColor: fillOf(project, band.clips[0], kind) },
            off && styles.off,
            band.clips.some((c) => isMarked(c.id)) && styles.bandOn,
          ]}
        />
      ))}
      {tall && change && (
        <>
          {lanePieces(change.was, x, view, [])
            .shown.filter(({ clip }) => !kept.has(keyOf(clip)))
            .map((piece) => (
              <Closing key={keyOf(piece.clip)} clip={piece.clip} zoom={zoom} change={null}>
                {draw(piece)}
              </Closing>
            ))}
          <Gaps change={change} x={x} color={color.well} />
        </>
      )}
      {!tall && shown.map((piece) => draw(piece, handlers))}
      {standing &&
        shown.map((piece) => (
          <Closing key={named(piece.clip)} clip={piece.clip} zoom={zoom} change={change}>
            {draw(piece, tall ? handlers : undefined, standing)}
          </Closing>
        ))}
      {main &&
        !tall &&
        clips.map((clip, i) => {
          const at = x(clip.startUs);
          if (i === 0 || at < view[0] || at > view[1]) return null;
          const on = cut === clip.id || !!clip.transitionIn;
          const narrow = (Math.min(clip.durationUs, clips[i - 1].durationUs) / 1e6) * zoom < MARKED_CUT;
          if (cut !== clip.id && (quiet || (clip.id !== nearest && (!on || narrow)))) return null;
          // It leaves half of a short clip beside it to a tap on the clip.
          const beside = (c: Clip) => Math.max(0, Math.min(CUT_SLOP, ((c.durationUs / 1e6) * zoom) / 2 - CUT_SIZE / 2));
          const Icon = TRANSITIONS.find((t) => t.kind === clip.transitionIn?.kind)?.Icon;
          return (
            <Pressable
              key={`cut-${clip.id}`}
              accessibilityRole="button"
              accessibilityLabel="Transition"
              accessibilityState={{ selected: cut === clip.id }}
              hitSlop={{ top: CUT_SLOP, bottom: CUT_SLOP, left: beside(clips[i - 1]), right: beside(clip) }}
              onPress={() => selectCut(clip.id)}
              style={[styles.cut, !!clip.transitionIn && styles.cutSet, { left: at - 9, top: (height - CUT_SIZE) / 2 }, cut === clip.id && styles.cutChosen]}>
              {Icon && clip.transitionIn ? <Icon size={11} color="#000" strokeWidth={2.5} /> : <ChevronsLeftRight size={11} color={color.fg} />}
            </Pressable>
          );
        })}
      {chosen && (
        <Selected
          clip={chosen}
          left={x(chosen.startUs)}
          width={drawnWidth((chosen.durationUs / 1e6) * zoom)}
          height={height}
          radius={cornerOf(kind)}
          view={view}
          held={trim?.side ?? null}
          trimming={trimming}
        />
      )}
    </>
  );
});

/** The white frame around the selected clip with a trim handle at each end. */
function Selected({
  clip,
  left,
  width,
  height,
  radius,
  view: [start, end],
  held,
  trimming,
}: {
  clip: Clip;
  left: number;
  width: number;
  height: number;
  radius: number;
  view: [number, number];
  held: 'left' | 'right' | null;
  trimming: TrimHandlers;
}) {
  const right = left + width;
  const from = Math.max(left, start - HANDLE) - HANDLE;
  const to = Math.min(right, end + HANDLE) + HANDLE;
  const inside = Math.min((HANDLE_HIT - HANDLE) / 2, width / 4);
  return (
    <>
      {to > from + 2 * HANDLE && (
        <View pointerEvents="none" style={[styles.frame, { left: from, width: to - from, height: height + 4, borderRadius: radius + 1 }]}>
          <View style={[styles.grip, { top: (height - 16) / 2, left: (HANDLE - 2) / 2 - HANDLE }]} />
          <View style={[styles.grip, { top: (height - 16) / 2, right: (HANDLE - 2) / 2 - HANDLE }]} />
        </View>
      )}
      {(['left', 'right'] as const).map((side) => {
        const at = side === 'left' ? left - HANDLE : right;
        if (held !== side && (at < start || at > end)) return null;
        const outside = HANDLE_HIT - HANDLE - inside;
        return (
          <Handle
            key={side}
            side={side}
            clipId={clip.id}
            left={at}
            hitSlop={{ top: 8, bottom: 8, left: side === 'left' ? outside : inside, right: side === 'left' ? inside : outside }}
            atUs={side === 'left' ? clip.startUs : clip.startUs + clip.durationUs}
            trimming={trimming}
          />
        );
      })}
    </>
  );
}

/** A side of the selected clip: dragging it sideways trims the clip, as one edit when the finger lets go. */
/** A side of the selected clip that a finger pulls. */
export function Handle({
  side,
  clipId,
  left,
  hitSlop,
  atUs,
  trimming,
}: {
  side: 'left' | 'right';
  clipId: string;
  left: number;
  hitSlop: { left: number; right: number; top: number; bottom: number };
  /** Where on the timeline the side is, for a screen reader, whose swipes move it a frame. */
  atUs: number;
  trimming: TrimHandlers;
}) {
  const props = useRef({ side, clipId, trimming });
  props.current = { side, clipId, trimming };
  const state = useRef<{ on: boolean; sideways: boolean | null }>({ on: false, sideways: null });
  const end = (keep: boolean) => {
    if (state.current.on) props.current.trimming.onTrimEnd(keep);
    state.current = { on: false, sideways: null };
  };
  const responder = useRef(
    PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: () => {
        const { side, clipId, trimming } = props.current;
        state.current = { on: trimming.onTrim(clipId, side), sideways: null };
      },
      onPanResponderMove: (e, g) => {
        const s = state.current;
        if (!s.on) return;
        if (s.sideways === null && Math.hypot(g.dx, g.dy) >= 8) s.sideways = Math.abs(g.dx) >= Math.abs(g.dy);
        if (s.sideways) props.current.trimming.onTrimMove(g.dx, e.nativeEvent.pageX);
      },
      onPanResponderRelease: () => end(state.current.sideways === true),
      onPanResponderTerminate: () => end(false),
    }),
  ).current;
  return (
    <View
      accessible
      accessibilityRole="adjustable"
      accessibilityLabel={side === 'left' ? 'Trim the start' : 'Trim the end'}
      accessibilityValue={{ text: timecode(atUs) }}
      accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
      onAccessibilityAction={(e) => trimming.onTrimStep(clipId, side, e.nativeEvent.actionName === 'increment' ? 1 : -1)}
      hitSlop={hitSlop}
      style={[styles.handle, { left }]}
      {...responder.panHandlers}
    />
  );
}

/** The main-track clip whose cut before it is nearest `tUs`, so a cut between short clips still offers its transition there. */
function nearestCut(clips: Clip[], tUs: number) {
  let best = -1;
  for (let i = 1; i < clips.length; i++) {
    if (best > 0 && Math.abs(clips[i].startUs - tUs) >= Math.abs(clips[best].startUs - tUs)) break;
    best = i;
  }
  return best > 0 ? clips[best].id : null;
}

const styles = StyleSheet.create({
  off: { opacity: 0.4 },
  band: { position: 'absolute', top: 0, bottom: 0, borderRadius: 1, borderWidth: 1, borderColor: color.hairline },
  bandOn: { backgroundColor: '#ffffff' },
  handle: { position: 'absolute', top: 0, bottom: 0, width: HANDLE },
  frame: {
    position: 'absolute',
    top: -2,
    borderColor: '#ffffff',
    borderTopWidth: 2,
    borderBottomWidth: 2,
    borderLeftWidth: HANDLE,
    borderRightWidth: HANDLE,
  },
  grip: { position: 'absolute', width: 2, height: 16, borderRadius: 1, backgroundColor: color.well },
  cut: {
    position: 'absolute',
    width: CUT_SIZE,
    height: CUT_SIZE,
    borderRadius: 4,
    borderWidth: 1,
    borderColor: '#ffffff4d',
    backgroundColor: '#18181bf2',
    alignItems: 'center',
    justifyContent: 'center',
  },
  cutSet: { backgroundColor: color.fg, borderColor: '#00000066' },
  cutChosen: { outlineWidth: 2, outlineColor: color.accent, outlineOffset: 1 },
});
