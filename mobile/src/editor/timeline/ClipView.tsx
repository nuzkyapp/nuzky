import {
  AudioLines,
  FileX,
  Film,
  Image as ImageIcon,
  Layers,
  Music2,
  Plus,
  Rewind,
  Shapes,
  SlidersHorizontal,
  Snowflake,
  TriangleAlert,
  Type,
  type LucideIcon,
} from 'lucide-react-native';
import { Fragment, memo, useEffect, useState, type ReactNode } from 'react';
import { Image, StyleSheet, Text, View } from 'react-native';
import Svg, { Path } from 'react-native-svg';

import { adjustmentName } from '../../../../src/lib/effects';
import { fadeCurve, fadeShade } from '../../../../src/lib/fades';
import { flipsOf } from '../../../../src/lib/flip';
import { graphicName } from '../../../../src/lib/graphics';
import { isFreeze, stemName } from '../../../../src/lib/project';
import { retime } from '../../../../src/lib/retime';
import { shapeName } from '../../../../src/lib/shapes';
import { useEngine } from '../../engine';
import { useSilentSong } from '../songs';
import { FIXED_TEXT, color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { Waveform } from '../panels/Waveform';
import { useEditor, type ClipKind } from '../state';
import { useLift, type LiftHandlers } from './gestures';
import { loadStrip, useStrips, type Strip } from './strips';

const MISSING_FILL = '#3a1513';
export const HEIGHT: Record<ClipKind, number> = { caption: 22, text: 24, overlay: 30, video: 56, audio: 30 };
export const COMPACT: Record<ClipKind, number> = { caption: 20, text: 20, overlay: 24, video: 44, audio: 20 };
/** A clip's colour by what it is, whatever track it lies on. */
export function fillOf(project: Project, clip: Clip, kind: ClipKind, selected = false): string {
  const { type } = clip.content;
  if (kind === 'caption') return selected ? color.captions : color.captionsQuiet;
  if (type === 'text') return selected ? color.textOn : color.text;
  if (type === 'shape' || type === 'adjustment' || type === 'graphic') return color[type];
  if (kind === 'audio') return color.sound;
  return assetOf(project, clip)?.kind === 'image' ? color.image : color.video;
}
export const cornerOf = (kind: ClipKind) => (kind === 'caption' ? 5 : 6);

/** Where a sound's bars start, under its name, and where they do on a low track. */
const WAVE_TOP = 14;
const COMPACT_WAVE_TOP = 11;
/** How tall the strip of a video's own sound is along the bottom of its clip, and of an overlay's. */
const SOUND_STRIP = 14;
const OVERLAY_STRIP = 10;
/** How much of a tall main track its sound takes. */
const TALL_SOUND = 0.3;
/** The height its frames are cut for, whatever its own is, so they stay the same ones while it grows and shrinks. */
const TALL_FILM = 100;

const KIND_NAMES: Record<ClipKind, string> = { video: 'Video clip', audio: 'Sound', caption: 'Caption', text: 'Text', overlay: 'Overlay' };

export const assetOf = (project: Project, clip: Clip) => {
  const content = clip.content;
  return content.type === 'media' ? project.assets.find((a) => a.id === content.assetId) : undefined;
};

export function clipName(project: Project, kind: ClipKind, clip: Clip): string {
  const { content } = clip;
  if (content.type === 'text') return content.text;
  if (content.type === 'graphic') return graphicName(content.scene);
  if (content.type === 'shape') return shapeName(content.kind);
  if (content.type === 'adjustment') return adjustmentName(clip);
  const asset = assetOf(project, clip);
  if (kind === 'audio' && asset?.credit) return [stemName(clip), asset.credit.title, asset.credit.author].filter(Boolean).join(' · ');
  return [stemName(clip), asset?.name].filter(Boolean).join(' · ');
}

function iconOf(project: Project, clip: Clip, kind: ClipKind): LucideIcon {
  const { type } = clip.content;
  if (type === 'shape') return Shapes;
  if (type === 'adjustment') return SlidersHorizontal;
  if (type === 'graphic') return Layers;
  const asset = assetOf(project, clip);
  if (kind === 'audio') return asset?.kind === 'video' ? AudioLines : Music2;
  if (isFreeze(clip)) return Snowflake;
  return asset?.kind === 'video' ? Film : ImageIcon;
}

const times = (speed: number) => Math.round(speed * 100) / 100;

/** The clip's speed as it is marked on the timeline: "1.5×", "0.5–2×" on a ramp, nothing at 1× or for a still. */
function speedText({ content }: Clip) {
  if (content.type !== 'media' || content.speed === 0) return '';
  const speeds = content.ramp?.length ? content.ramp.map((p) => p.speed) : [content.speed];
  const [slowest, fastest] = [times(Math.min(...speeds)), times(Math.max(...speeds))];
  if (slowest !== fastest) return `${slowest}–${fastest}×`;
  return slowest === 1 ? '' : `${slowest}×`;
}

/** The clip as it says itself aloud: what it is, its name and what the marks on it mean. */
function described(kind: ClipKind, clip: Clip, name: string, missing?: boolean) {
  const reverse = clip.content.type === 'media' && clip.content.reverse;
  const speed = speedText(clip);
  return [KIND_NAMES[kind], name, missing && 'missing', speed, reverse && 'plays backwards'].filter(Boolean).join(', ');
}

type Props = {
  clip: Clip;
  kind: ClipKind;
  project: Project;
  /** Where the clip starts in the lanes, and how wide it is. */
  left: number;
  width: number;
  /** The part of the clip that is drawn, from its start: a long clip reaches past the screen at both ends. */
  from: number;
  to: number;
  zoom: number;
  compact?: boolean;
  /** How tall it is in a strip over an open panel, which has no room for its sound. */
  strip?: number;
  /** How tall the main track is drawn when it stands alone, with its sound under the pictures. */
  tall?: number;
  selected: boolean;
  /** Framed with its trim handles outside, so nothing marks it inside. */
  framed?: boolean;
  /** The next piece of the file before it: the first piece names the file, and this one while it is selected. */
  continued?: boolean;
  lifted?: boolean;
  /** Its track is hidden, or a sound track is muted. */
  off?: boolean;
  muted?: boolean;
  /** How many flags of its track stand at the lane's visible left edge, where its name makes room for them. */
  flags?: number;
  /** Its file is gone: drawn as missing with its name, in place of its picture. */
  missing?: boolean;
  before?: number;
  after?: number;
  /** Stays the same between renders, so a clip that did not change is not drawn again. */
  handlers?: LiftHandlers;
};

export const ClipView = memo(function ClipView({
  clip,
  kind,
  project,
  left,
  width: w,
  from,
  to,
  zoom,
  compact,
  strip: low,
  tall: tallMain,
  selected,
  framed,
  continued,
  lifted,
  off,
  muted,
  flags = 0,
  missing,
  before = 0,
  after = 0,
  handlers,
}: Props) {
  const tall = kind === 'video' ? tallMain : undefined;
  const height = tall ?? low ?? (compact ? COMPACT : HEIGHT)[kind];
  const content = clip.content.type === 'media' ? clip.content : null;
  const asset = assetOf(project, clip);
  const pictured = !missing && !!asset && !asset.emptyShot && (kind === 'video' || (kind === 'overlay' && !compact));
  const strip = useStrips((s) => (pictured ? s[asset.path] : undefined));
  const unasked = pictured && strip === undefined;
  useEffect(() => {
    if (unasked) loadStrip(asset);
  }, [unasked, asset]);

  const song = useSilentSong(kind === 'audio' ? clip : undefined);
  const hollow = !!asset?.emptyShot && !missing;
  const name = song ? `${song.title}, silent on the phone` : clipName(project, kind, clip);
  const Icon = hollow ? Plus : song ? TriangleAlert : iconOf(project, clip, kind);
  const speed = speedText(clip);
  const first = kind === 'overlay' && content && strip ? pictureAt(strip, retime(content, clip.durationUs).sourceAt(0)) : undefined;
  const soundStrip =
    !low &&
    !missing &&
    !!content &&
    (kind === 'video' || kind === 'overlay') &&
    asset?.kind === 'video' &&
    asset.hasAudio &&
    content.speed > 0 &&
    content.volume > 0;
  const stripHeight = tall ? Math.round(tall * TALL_SOUND) : kind === 'video' ? SOUND_STRIP : OVERLAY_STRIP;
  const filmHeight = tall ? height - stripHeight : height;
  const fadedIn = from === 0 && kind === 'audio' && content ? (content.fadeInUs / 1e6) * zoom : 0;
  const clearOfFade = fadedIn > 0 && fadedIn + 12 < w - 64 ? fadedIn + 6 : 0;
  const waveTop = compact ? COMPACT_WAVE_TOP : WAVE_TOP;
  const shown = to - from;
  const corner = cornerOf(kind);
  const corners = {
    borderTopLeftRadius: from > 0 ? 0 : corner,
    borderBottomLeftRadius: from > 0 ? 0 : corner,
    borderTopRightRadius: to < w ? 0 : corner,
    borderBottomRightRadius: to < w ? 0 : corner,
  };
  const bare = continued && !selected ? '' : kind === 'video' ? name.replace(/\.[^./]+$/, '') : name;
  const marks = !missing && (speed !== '' || content?.reverse || (kind === 'video' && isFreeze(clip)));
  const markIcon =
    isFreeze(clip) && kind === 'video' ? <Snowflake size={10} color="#fff" /> : content?.reverse ? <Rewind size={10} color="#fff" /> : null;
  const panHandlers = useLift(handlers, clip.id);
  return (
    <View
      accessible
      accessibilityRole="button"
      accessibilityLabel={described(kind, clip, name, missing)}
      accessibilityState={{ selected }}
      onAccessibilityTap={() => handlers?.onTap(clip.id)}
      hitSlop={before || after ? { left: before, right: after } : undefined}
      {...panHandlers}
      style={[
        styles.clip,
        corners,
        { left: left + from, width: shown, backgroundColor: missing ? MISSING_FILL : tall ? undefined : fillOf(project, clip, kind, selected) },
        hollow && styles.hollow,
        off && styles.off,
        lifted && styles.lifted,
      ]}>
      {kind === 'video' && strip && content && (
        <Filmstrip
          strip={strip}
          clip={clip}
          height={filmHeight}
          pitch={Math.max(16, Math.round((tall ? TALL_FILM : filmHeight) * (project.canvas.width / project.canvas.height)))}
          steady={!!tall}
          width={w}
          from={from}
          to={to}
          zoom={zoom}
        />
      )}
      {kind === 'audio' && !missing && (
        <View style={styles.fill}>
          <View style={{ marginTop: waveTop }}>
            <Waveform project={project} clip={clip} from={from} to={to} height={height - waveTop} zoom={zoom} bars={color.soundBars} beats />
          </View>
          <Fades clip={clip} width={w} from={from} shown={shown} height={height} zoom={zoom} />
        </View>
      )}
      {soundStrip && w > 8 && (
        <View pointerEvents="none" style={[styles.soundStrip, !!tall && styles.soundUnder, { height: stripHeight }, muted && styles.off]}>
          <Waveform project={project} clip={clip} from={from} to={to} height={stripHeight} zoom={zoom} bars={color.muted} />
        </View>
      )}
      {kind === 'video' && !tall && !missing && !hollow && w > 24 && (bare !== '' || marks) && (
        <Sticky left={left + from} width={shown} inset={4} style={styles.chipPlace}>
          <View style={[styles.nameChip, { maxWidth: shown - 8 }]}>
            {markIcon}
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.nameChipLabel}>
              {[bare, speed].filter(Boolean).join(' · ')}
            </Text>
          </View>
        </Sticky>
      )}
      {missing && w > 16 && (
        <Sticky left={left + from} width={shown} inset={6} flags={flags} style={styles.middle}>
          <View style={[styles.title, { maxWidth: shown - 12 }]}>
            <FileX size={12} color={color.danger} />
            {w > 34 && (
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.name}>
                {name}
              </Text>
            )}
          </View>
        </Sticky>
      )}
      {hollow && w > 24 && (
        <Sticky left={left + from} width={shown} inset={8} flags={flags} style={styles.middle}>
          <View style={[styles.title, { maxWidth: shown - 16 }]}>
            <Plus size={12} color={color.muted} />
            {w > 48 && (
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.name, { color: color.muted }]}>
                {name}
              </Text>
            )}
          </View>
        </Sticky>
      )}
      {!missing && !hollow && (kind === 'audio' || kind === 'overlay') && w > 24 && (
        <Sticky
          left={left + from}
          width={shown}
          inset={kind === 'overlay' ? 4 : 6}
          start={clearOfFade}
          flags={flags}
          style={kind === 'audio' ? styles.soundPlace : soundStrip ? [styles.middle, { bottom: stripHeight }] : styles.middle}>
          <View style={[styles.title, { maxWidth: shown - 10 }]}>
            {first && !soundStrip ? (
              <Image fadeDuration={0} source={{ uri: first }} style={styles.picture} />
            ) : (
              <Icon size={11} color={song ? color.warn : kind === 'audio' ? color.soundIcon : color.fg} />
            )}
            {w > 34 && markIcon}
            {w > 34 && (
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={kind === 'audio' ? styles.soundName : styles.name}>
                {[name, speed].filter(Boolean).join(' · ')}
              </Text>
            )}
          </View>
        </Sticky>
      )}
      {!missing && kind === 'caption' && !selected && <View pointerEvents="none" style={styles.captionEdge} />}
      {!missing && kind === 'caption' && w > 14 && name !== '' && (
        <View style={[styles.caption, { left: -from, width: w }]}>
          <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} ellipsizeMode="tail" style={styles.words}>
            {name}
          </Text>
        </View>
      )}
      {!missing && kind === 'text' && w > 14 && name !== '' && (
        <Sticky left={left + from} width={shown} inset={8} flags={flags} style={styles.middle}>
          <View style={[styles.title, { maxWidth: shown - 16 }]}>
            {w > 34 && <Type size={11} color={selected ? color.fg : color.textIcon} />}
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.name, !selected && styles.textName]}>
              {name}
            </Text>
          </View>
        </Sticky>
      )}
      {kind !== 'caption' && <AnimationBars clip={clip} width={w} from={from} zoom={zoom} />}
      {!selected && !tall && kind !== 'caption' && <View pointerEvents="none" style={[StyleSheet.absoluteFill, corners, styles.edge]} />}
      {selected && !framed && (
        <View
          pointerEvents="none"
          style={[StyleSheet.absoluteFill, corners, styles.picked, { borderWidth: kind === 'caption' ? 1.5 : 2 }]}
        />
      )}
      {framed &&
        clip.keyframes
          .map((k) => ({ t: k.tUs, x: Math.max(4, Math.min(w - 12, (k.tUs / 1e6) * zoom - 4)) - from }))
          .filter(({ x }) => x > -10 && x < shown)
          .map(({ t, x }) => <View key={t} pointerEvents="none" style={[styles.keyframe, { left: x }]} />)}
    </View>
  );
});

/** The picture of the file nearest `sourceUs` of those drawn so far. */
function pictureAt({ pictures, intervalUs }: Strip, sourceUs: number): string | undefined {
  const at = Math.max(0, Math.min(pictures.length - 1, Math.round(sourceUs / intervalUs)));
  for (let away = 0; away < pictures.length; away++) {
    const picture = pictures[at - away] ?? pictures[at + away];
    if (picture) return picture;
  }
  return undefined;
}

/** One frame per tile, as wide as the canvas's shape at the clip's height, of the moment the clip plays there. */
export function Filmstrip({
  strip,
  clip,
  height,
  pitch,
  width,
  from,
  to,
  zoom,
  steady,
}: {
  strip: Strip;
  clip: Clip;
  height: number;
  pitch: number;
  /** The frames keep their place in the file, not in the clip, so a cut moves them along instead of drawing others. */
  steady?: boolean;
  width: number;
  from: number;
  to: number;
  zoom: number;
}) {
  if (clip.content.type !== 'media') return null;
  const map = retime(clip.content, clip.durationUs);
  const { speed, ramp, reverse, sourceInUs } = clip.content;
  const ahead = steady && speed === 1 && !ramp?.length && !reverse ? (sourceInUs / 1e6) * zoom : 0;
  const [across, down] = flipsOf(clip);
  const mirror = (across || down) && { transform: [{ scaleX: across ? -1 : 1 }, { scaleY: down ? -1 : 1 }] };
  const tiles = [];
  for (let i = Math.floor((from + ahead) / pitch); i * pitch - ahead < Math.min(to, width); i++) {
    const uri = pictureAt(strip, ahead ? (((i + 0.5) * pitch) / zoom) * 1e6 : map.sourceAt((((i + 0.5) * pitch) / zoom) * 1e6));
    if (!uri) continue;
    tiles.push(
      <Image
        key={i}
        fadeDuration={0}
        source={{ uri }}
        style={[styles.tile, { left: i * pitch - ahead - from, width: pitch - 1, height }, mirror]}
      />,
    );
  }
  return <View style={[styles.strip, steady && styles.stripBare]}>{tiles}</View>;
}

/** A sound's fades as shaded corners over its waveform: the part above the line is how much quieter it plays there. */
function Fades({
  clip,
  width,
  from,
  shown,
  height,
  zoom,
}: {
  clip: Clip;
  width: number;
  from: number;
  shown: number;
  height: number;
  zoom: number;
}) {
  if (clip.content.type !== 'media') return null;
  const { fadeInUs, fadeOutUs } = clip.content;
  const [into, out] = [fadeInUs, fadeOutUs].map((us) => (us / 1e6) * zoom);
  if (into + out === 0) return null;
  const start = -from;
  const end = width - from;
  return (
    <Svg width={shown} height={height} style={StyleSheet.absoluteFill}>
      {[
        { at: start, run: into },
        { at: end, run: -out },
      ]
        .filter(({ run }) => run !== 0)
        .map(({ at, run }) => (
          <Fragment key={at}>
            <Path d={fadeShade(at, run, height)} fill="#00000073" />
            <Path d={fadeCurve(at, run, height)} fill="none" stroke="#ffffffb3" strokeWidth={1.5} strokeLinecap="round" />
          </Fragment>
        ))}
    </Svg>
  );
}

/** How long the clip's entry and exit animations are, as light bars along its top corners, with a fainter one between them
 * while the clip loops. */
function AnimationBars({ clip, width, from, zoom }: { clip: Clip; width: number; from: number; zoom: number }) {
  const long = (us: number) => Math.min(width / 2, (us / 1e6) * zoom);
  const [entry, exit] = [clip.animIn, clip.animOut].map((animation) => (animation ? long(animation.durationUs) : 0));
  return (
    <>
      {clip.animLoop && (
        <View pointerEvents="none" style={[styles.animation, styles.loop, { left: entry - from, width: width - entry - exit }]} />
      )}
      {clip.animIn && <View pointerEvents="none" style={[styles.animation, { left: -from, width: long(clip.animIn.durationUs) }]} />}
      {clip.animOut && (
        <View
          pointerEvents="none"
          style={[styles.animation, { left: width - long(clip.animOut.durationUs) - from, width: long(clip.animOut.durationUs) }]}
        />
      )}
    </>
  );
}

/** The room a flag of the track takes at the lane's left edge. */
const FLAG_ROOM = 26;

/** Keeps a clip's name at the visible left edge, after the track's `flags`, while the clip runs off it. */
export function Sticky({
  left,
  width,
  inset,
  start = 0,
  flags = 0,
  style,
  children,
}: {
  left: number;
  width: number;
  inset: number;
  /** Where the name starts while the clip's own start is in view, when that is further in. */
  start?: number;
  flags?: number;
  style: object;
  children: ReactNode;
}) {
  const [own, setOwn] = useState(0);
  const zoom = useEditor((s) => s.zoom);
  const offset = useEngine((s) =>
    Math.max(inset, start, Math.min(width - own - inset, Math.round((s.transport.tUs / 1e6) * zoom) + inset + flags * FLAG_ROOM - left)),
  );
  return (
    <View pointerEvents="none" onLayout={(e) => setOwn(e.nativeEvent.layout.width)} style={[styles.sticky, style, { left: offset }]}>
      {children}
    </View>
  );
}

const styles = StyleSheet.create({
  hollow: { backgroundColor: 'transparent', borderWidth: 1, borderStyle: 'dashed', borderColor: '#ffffff4d' },
  clip: { position: 'absolute', top: 0, bottom: 0, overflow: 'hidden' },
  fill: { ...StyleSheet.absoluteFill },
  off: { opacity: 0.4 },
  lifted: { opacity: 0.35 },
  picked: { borderColor: '#ffffff' },
  edge: { borderWidth: 1, borderColor: color.hairline },
  strip: { ...StyleSheet.absoluteFill, backgroundColor: color.well },
  stripBare: { backgroundColor: 'transparent' },
  tile: { position: 'absolute', top: 0 },
  soundStrip: { position: 'absolute', left: 0, right: 0, bottom: 0, backgroundColor: '#141416' },
  soundUnder: { backgroundColor: '#101013' },
  animation: { position: 'absolute', top: 0, height: 3, backgroundColor: '#ffffffcc' },
  loop: { backgroundColor: '#ffffff59' },
  keyframe: {
    position: 'absolute',
    bottom: 5,
    width: 8,
    height: 8,
    backgroundColor: color.fg,
    borderWidth: 1,
    borderColor: '#000000b3',
    transform: [{ rotate: '45deg' }],
  },
  sticky: { position: 'absolute' },
  chipPlace: { top: 4 },
  middle: { top: 0, bottom: 0, justifyContent: 'center' },
  nameChip: {
    height: 16,
    borderRadius: 4,
    paddingHorizontal: 5,
    gap: 3,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#000000a0',
  },
  nameChipLabel: { flexShrink: 1, color: '#ffffff', fontFamily: font.semibold, fontSize: 10 },
  title: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  picture: { width: 22, height: 22, borderRadius: 4 },
  name: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 11 },
  textName: { color: color.textFg },
  soundPlace: { top: 1 },
  soundName: { flexShrink: 1, color: color.soundFg, fontFamily: font.medium, fontSize: 10, lineHeight: 12 },
  caption: { position: 'absolute', top: 0, bottom: 0, justifyContent: 'center', paddingHorizontal: 5 },
  captionEdge: { position: 'absolute', top: 0, left: 0, right: 0, height: 1, backgroundColor: color.captions },
  words: { color: '#f2f2f5e6', fontFamily: font.medium, fontSize: 11 },
});
