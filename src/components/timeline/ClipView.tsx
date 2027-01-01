import { memo, useLayoutEffect, useRef, useState } from "react";
import { AudioLines, Film, Gauge, Image as ImageIcon, Layers, Music2, Plus, Rewind, Shapes, SlidersHorizontal, Snowflake, TriangleAlert, Type } from "lucide-react";
import { isRetimed, retime, type Timing } from "../../lib/retime";
import { graphicName } from "../../lib/graphics";
import { shapeName } from "../../lib/shapes";
import { adjustmentName } from "../../lib/effects";
import { fadeCurve, fadeShade } from "../../lib/fades";
import { MAIN_TRACK, isCaptionTrack, stemName, useEditor, waveformKey } from "../../lib/store";
import { US, formatDuration, formatTime } from "../../lib/time";
import { PEEK_WORDS, type PeekMark } from "../../lib/peek";
import { flipsOf } from "../../lib/flip";
import { move as glide } from "../../lib/glide";
import { labelWidth } from "../../lib/textWidth";
import { spaced } from "../../lib/writing";
import { silentSong } from "../../lib/songs";
import type { Animation, Asset, Clip, Filmstrip, Track } from "../../lib/types";
import { BeatTicks } from "./BeatTicks";
import { Waveform } from "./Waveform";

/** The leading words of `text` that fit whole in `room` px; null when not even the first does. */
export function fitWords(text: string, room: number) {
  if (labelWidth(text, 400) <= room) return text;
  const ends = [...text].flatMap((_, i, all) => (i > 0 && (all[i] === " " || (all[i - 1] !== " " && !spaced(all[i - 1], all[i]))) ? [all.slice(0, i).join("")] : []));
  return ends.findLast((part) => labelWidth(part, 400) <= room) ?? null;
}

const EDGE = 9;
/** The room the speed's chip takes on a clip with a picture. */
const SPEED_CHIP_W = 60;
export const CLIP_INSET = 1.5;
/** Width of the trim handles, and of the zone at each end that trims instead of moving: a quarter of a short clip, so its middle still moves it. */
export const trimZone = (width: number) => Math.min(EDGE, width / 4);
const FADE_HANDLE = 16;
const WAVE_TOP = 18;
/** The strip of a video's sound under its pictures. */
export const SOUND_H = 14;

/** What a clip's look takes from its track, the same object while that stays, whatever happens to the other clips. */
export type ClipTrack = { id: string; kind: Track["kind"]; hidden: boolean; captions: boolean; locked: boolean };

const clipTracks = new Map<string, ClipTrack>();
export function clipTrack(track: Track): ClipTrack {
  const known = clipTracks.get(track.id);
  const now = { id: track.id, kind: track.kind, hidden: track.hidden, captions: isCaptionTrack(track), locked: !!track.locked };
  if (known && known.kind === now.kind && known.hidden === now.hidden && known.captions === now.captions && known.locked === now.locked) return known;
  clipTracks.set(track.id, now);
  return now;
}

const ends = new WeakMap<Track, Map<string, Clip[]>>();
/** Whether a clip starting at `startUs` goes on from another of `track` cut from the same file, within a millisecond. */
export function continuesOn(track: Track, clip: Clip, startUs: number): boolean {
  const c = clip.content;
  if (c.type !== "media") return false;
  let at = ends.get(track);
  if (!at) {
    at = new Map();
    for (const o of track.clips) {
      if (o.content.type !== "media") continue;
      const key = `${o.content.assetId} ${Math.floor((o.startUs + o.durationUs) / 1000)}`;
      const there = at.get(key);
      if (there) there.push(o);
      else at.set(key, [o]);
    }
    ends.set(track, at);
  }
  const slot = Math.floor(startUs / 1000);
  for (const s of [slot, slot - 1, slot + 1]) if (at.get(`${c.assetId} ${s}`)?.some((o) => o !== clip && Math.abs(o.startUs + o.durationUs - startUs) < 1000)) return true;
  return false;
}

interface Film {
  strip: Filmstrip;
  /** A CSS transform that mirrors each frame as the clip's flip mirrors its picture. */
  mirror?: string;
  /** Where the clip plays its file, ramp and direction included. */
  timing: Timing;
  durationUs: number;
  zoom: number;
  width: number;
  height: number;
  visible: [number, number];
}

/**
 * Frames from the filmstrip sprite matching the source time under each tile, as wide as they are `laidFor` high and cropped
 * where the clip has another height. Tiles lie at whole tiles of the file, so a split, a trim or a cut leaves every picture
 * where it is; a ramp or playing backwards lays them from the clip's start.
 */
function FilmTiles({ strip, timing, durationUs, zoom, width, height, visible, mirror, laidFor }: Film & { laidFor: number }) {
  const tileW = Math.max(8, (laidFor * strip.frameWidth) / strip.frameHeight);
  const scale = Math.max(height / strip.frameHeight, tileW / strip.frameWidth);
  const [frameW, frameH] = [strip.frameWidth * scale, strip.frameHeight * scale];
  const map = retime(timing, durationUs);
  const anchored = !isRetimed(timing) && timing.speed > 0;
  const shift = anchored ? -(((timing.sourceInUs / timing.speed / US) * zoom + CLIP_INSET) % tileW) : 0;
  const first = Math.max(0, Math.floor((visible[0] - shift) / tileW));
  const last = Math.min(Math.ceil((width - shift) / tileW), Math.ceil((visible[1] - shift) / tileW));
  const tiles = [];
  for (let i = first; i < last; i++) {
    const sourceUs = map.sourceAt((Math.max(0, Math.min(width, shift + (i + 0.5) * tileW)) / zoom) * US);
    const frame = Math.max(0, Math.min(strip.count - 1, Math.round(sourceUs / strip.intervalUs)));
    tiles.push(
      <div
        key={i}
        className="absolute inset-y-0"
        style={{
          left: shift + i * tileW,
          width: tileW,
          backgroundImage: `url(${strip.url})`,
          backgroundSize: `${strip.count * frameW}px ${frameH}px`,
          backgroundPosition: `${-frame * frameW - (frameW - tileW) / 2}px ${(height - frameH) / 2}px`,
          transform: mirror,
        }}
      />,
    );
  }
  return tiles;
}

/** The clip's pictures. While a track changes its height (`restsAt` is where it goes) they stand still, and those of the new height fade in over them. */
function FilmstripTiles({ restsAt = 0, ...film }: Film & { restsAt?: number }) {
  const laidFor = restsAt || film.height;
  const [laid, setLaid] = useState({ now: laidFor, was: null as number | null });
  if (laid.now !== laidFor) setLaid({ now: laidFor, was: restsAt ? laid.now : null });
  const leaving = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (laid.was === null) return;
    const fade = glide(leaving.current, [{ opacity: 1 }, { opacity: 0 }]);
    const gone = () => setLaid((l) => ({ ...l, was: null }));
    if (fade) fade.finished.then(gone, () => {});
    else gone();
    return () => fade?.cancel();
  }, [laid.was, laid.now]);
  return (
    <div className="pointer-events-none absolute inset-x-0 top-0 overflow-hidden" style={{ height: film.height }}>
      <FilmTiles {...film} laidFor={laidFor} />
      {laid.was !== null && (
        <div ref={leaving} className="absolute inset-0">
          <FilmTiles {...film} laidFor={laid.was} />
        </div>
      )}
    </div>
  );
}

/** Memoized: playback and pointer moves elsewhere never re-render a clip whose props stay the same. */
export const ClipView = memo(function ClipView({
  clip,
  track,
  asset,
  missing,
  follows,
  nth,
  of,
  zoom,
  height,
  selected,
  locked,
  tabbable,
  ghost,
  timing,
  visible,
  fades,
  mark,
  agentMark,
  replacing,
  dimmed,
  laneEnd,
  soundHeight = SOUND_H,
  picturesRest,
  onPointerDown,
  onContextMenu,
}: {
  clip: Clip;
  track: ClipTrack;
  asset: Asset | undefined;
  missing: boolean;
  /** Cut from the same file as the clip right before it. */
  follows: boolean;
  /** Which clip of its track it is, and of how many, as only those in view are drawn. */
  nth?: number;
  of?: number;
  zoom: number;
  height: number;
  selected: boolean;
  /** The AI is editing: the clip can be selected but not moved or trimmed. */
  locked?: boolean;
  /** The timeline's one tab stop among the clips (roving tabindex); arrows move from it. */
  tabbable?: boolean;
  ghost?: boolean;
  /** While a drag is in progress: where the clip goes, and for a trim of its start, where its source starts. */
  timing?: { startUs: number; durationUs: number; sourceInUs?: number };
  /** Visible lane range in px, so long clips only draw the frames and waveform on screen. */
  visible: [number, number];
  /** While a fade handle is dragged, the fades it would set. */
  fades?: { inUs: number; outUs: number };
  /** While Undo or Redo is hovered: how this clip changes when the step is taken. */
  mark?: PeekMark;
  /** While an agent edits: its colour, when its last change added or changed this clip. */
  agentMark?: string;
  /** Dragged media dropped now would go in this clip, or is too short for it. */
  replacing?: "replace" | "short";
  /** While Undo or Redo is hovered: the clip stays as it is, so it steps back for the ones that change. */
  dimmed?: boolean;
  laneEnd?: number;
  /** The strip of a video's sound under its pictures, taller in the intro, where silence is what counts. */
  soundHeight?: number;
  /** How high the pictures are once the track has the height it is changing to. */
  picturesRest?: number;
  onPointerDown?: (e: React.PointerEvent, clip: Clip, trackId: string) => void;
  onContextMenu?: (e: React.MouseEvent, clip: Clip) => void;
}) {
  // Detached sound keeps pointing at the video file; the audio track decides how it looks.
  const sound = track.kind === "audio" || asset?.kind === "audio";
  const silent = sound && !!silentSong(asset);
  const empty = !!asset?.emptyShot;
  const visual = !!asset && !sound && !empty;
  const thumb = useEditor((s) => (visual ? s.thumbs[asset.id] : undefined));
  const strip = useEditor((s) => (visual && asset.kind === "video" ? s.filmstrips[asset.id] : undefined));

  const { startUs, durationUs } = timing ?? clip;
  const c = clip.content;
  const left = (startUs / US) * zoom + CLIP_INSET;
  const width = Math.max(2, (durationUs / US) * zoom - 2 * CLIP_INSET);
  const innerH = height;
  const isCaption = c.type === "text" && track.captions;
  const title = c.type === "text" && !isCaption;
  const tone = c.type === "adjustment" ? "bg-clip-adjustment" : c.type === "shape" ? "bg-clip-shape" : c.type === "graphic" ? "bg-clip-graphic" : c.type === "text" ? (isCaption ? "bg-clip-captions" : selected ? "bg-clip-title-selected" : "bg-clip-title") : sound ? "bg-clip-audio" : empty ? "bg-panel" : asset?.kind === "image" ? "bg-clip-image" : "bg-clip-video";
  const bg = isCaption && !selected ? "bg-clip-captions/55 caption-edge" : tone;
  const speed = c.type === "media" ? c.speed : 1;
  const Icon = c.type === "adjustment" ? SlidersHorizontal : c.type === "shape" ? Shapes : c.type === "graphic" ? Layers : c.type === "text" ? Type : sound ? (asset?.kind === "audio" ? Music2 : AudioLines) : asset?.kind === "image" ? ImageIcon : speed === 0 ? Snowflake : Film;
  const stem = stemName(clip);
  const label = c.type === "text" ? c.text : c.type === "adjustment" ? adjustmentName(clip) : c.type === "shape" ? shapeName(c.kind) : c.type === "graphic" ? graphicName(c.scene) : [stem, asset?.name ?? "Missing media"].filter(Boolean).join(" · ");
  // A caption shows the words that fit whole, else a small dot, never a cut word; every caption keeps the same fill and top
  // edge, so the row reads as one band whatever room a block has for its text.
  const shown = laneEnd === undefined ? width : Math.max(0, Math.min(width, laneEnd));
  const captionText = isCaption ? (fitWords(label, shown - 8) ?? "") : "";
  // A piece cut from the same file as the clip right before it keeps only its length; the run's first piece, and a
  // selected one, name the file, so a row of cuts does not repeat one name over every picture.
  const continues = follows && !selected;
  const sourceInUs = timing?.sourceInUs ?? (c.type === "media" ? c.sourceInUs : 0);
  const soundStrip = visual && c.type === "media" && asset.kind === "video" && asset.hasAudio && c.volume > 0;
  const local: [number, number] = [visible[0] - left, visible[1] - left];
  // Decided here rather than by `content-visibility: auto`, with which WebKit can leave a clip on screen without its
  // name, waveform and selection ring.
  const onScreen = local[1] > 0 && local[0] < width;
  const fade = sound && c.type === "media" ? (fades ?? { inUs: c.fadeInUs, outUs: c.fadeOutUs }) : null;
  /** The bar of an entry or exit animation, never past the clip's middle. */
  const endBar = (animation: Animation | null | undefined) => (animation ? Math.min(width / 2, (animation.durationUs / US) * zoom) : 0);
  const fadeIn = fade ? Math.min(width, (fade.inUs / US) * zoom) : 0;
  const fadeOut = fade ? Math.min(width, (fade.outUs / US) * zoom) : 0;
  const fadeDots = !!fade && !ghost && width >= 3 * FADE_HANDLE;
  const waveH = innerH - WAVE_TOP - 3;
  const [flipX, flipY] = flipsOf(clip);
  const mirror = flipX || flipY ? `scale(${flipX ? -1 : 1}, ${flipY ? -1 : 1})` : undefined;
  const still = visual && !strip && thumb ? `url(${thumb})` : undefined;
  const handle = selected ? EDGE : 0;
  const nameLeft = fadeIn > 0 && fadeIn + 12 < width - 64 ? fadeIn + 12 : 9;
  const retimed = c.type === "media" && (speed !== 1 || c.reverse || !!c.ramp?.length) && speed !== 0 && width > (sound ? 40 : SPEED_CHIP_W);
  // A piece too narrow for the speed, such as a pause sped up, keeps the gauge alone.
  const gaugeAlone = c.type === "media" && speed !== 1 && speed !== 0 && !c.ramp?.length && width > 14 && width <= (sound ? 40 : SPEED_CHIP_W);
  const speedChip = retimed && (
    <span className={`timecode flex shrink-0 items-center gap-1 font-semibold ${sound ? "ml-auto h-[15px]" : "h-5 rounded-[5px] bg-black/65 px-1.5"}`}>
      {c.reverse && <Rewind size={11} aria-label="Plays backwards" />}
      {(speed !== 1 || !!c.ramp?.length) && <Gauge size={11} />}
      {c.ramp?.length ? `${Number(Math.min(...c.ramp.map((p) => p.speed)).toFixed(2))}–${Number(Math.max(...c.ramp.map((p) => p.speed)).toFixed(2))}×` : speed !== 1 && `${Number(speed.toFixed(2))}×`}
    </span>
  );

  return (
    <div
      data-clip-id={ghost ? undefined : clip.id}
      data-peek={mark}
      role={ghost ? undefined : "option"}
      aria-selected={ghost ? undefined : selected}
      aria-posinset={nth}
      aria-setsize={of}
      tabIndex={ghost ? undefined : tabbable ? 0 : -1}
      onPointerDown={onPointerDown ? (e) => onPointerDown(e, clip, track.id) : undefined}
      onContextMenu={onContextMenu ? (e) => onContextMenu(e, clip) : undefined}
      className={`group absolute inset-y-0 overflow-hidden rounded-[7px] ${bg} ${ghost ? "z-30 opacity-85 shadow-[0_4px_12px_rgb(0_0_0/.5)]" : `[contain:layout_paint_style] ${onScreen ? "" : "[content-visibility:hidden]"} ${selected ? "z-10" : ""}`} ${
        track.hidden ? "opacity-40" : dimmed ? "opacity-35" : ""
      } ${locked ? "cursor-default" : "cursor-grab active:cursor-grabbing"}`}
      style={{
        left,
        width,
        backgroundImage: mirror ? undefined : still,
        backgroundSize: "auto 100%",
        backgroundRepeat: "repeat-x",
      }}
      title={empty && !ghost ? `${label}, ${formatDuration(durationUs)}. Drop a video or picture here` : undefined}
      aria-label={`${label}, ${formatDuration(durationUs)}${missing ? ", file missing" : ""}${silent ? ", missing song, plays silence" : ""}${empty ? ", empty shot" : ""}${track.locked ? ", locked" : ""}`}
    >
      {mirror && still && <div className="pointer-events-none absolute inset-0" style={{ backgroundImage: still, backgroundSize: "auto 100%", backgroundRepeat: "repeat-x", transform: mirror }} />}
      {strip && c.type === "media" && <FilmstripTiles strip={strip} timing={{ ...c, sourceInUs }} durationUs={durationUs} zoom={zoom} width={width} height={soundHeight > SOUND_H && soundStrip ? innerH - soundHeight : innerH} visible={local} mirror={mirror} restsAt={picturesRest} />}
      {selected && !title && !isCaption && c.type !== "media" && <span aria-hidden className="pointer-events-none absolute inset-0 bg-white/[.08]" />}
      {sound && asset && c.type === "media" && (
        <div className="pointer-events-none absolute inset-x-0" style={{ top: WAVE_TOP, height: waveH }}>
          {silent ? (
            <span aria-hidden className="absolute inset-x-2 top-1/2 border-t border-dashed border-clip-audio-icon/60" />
          ) : (
            <Waveform assetId={waveformKey(asset.id, c.stem)} sourceInUs={sourceInUs} durationUs={durationUs} speed={speed} reverse={c.reverse} ramp={c.ramp} gain={c.volume} width={width} visible={local} color="#4cc38a" className="absolute top-0 h-full" />
          )}
          <BeatTicks path={asset.path} sourceInUs={sourceInUs} speed={speed} reverse={c.reverse} ramp={c.ramp} durationUs={durationUs} zoom={zoom} width={width} height={waveH} visible={local} />
        </div>
      )}
      {(fadeIn > 0 || fadeOut > 0) && (
        <svg aria-hidden className="pointer-events-none absolute left-0 top-0" width={width} height={innerH}>
          {fadeIn > 0 && <path d={fadeShade(0, fadeIn, innerH)} className="fill-black/45" />}
          {fadeOut > 0 && <path d={fadeShade(width, -fadeOut, innerH)} className="fill-black/45" />}
          {fadeIn > 0 && <path d={fadeCurve(0, fadeIn, innerH)} fill="none" strokeWidth={1.5} strokeLinecap="round" className="stroke-white/70" />}
          {fadeOut > 0 && <path d={fadeCurve(width, -fadeOut, innerH)} fill="none" strokeWidth={1.5} strokeLinecap="round" className="stroke-white/70" />}
        </svg>
      )}
      {soundStrip && (
        <div className="pointer-events-none absolute inset-x-0 bottom-0 bg-[#141416]" style={{ height: soundHeight }}>
          <Waveform assetId={asset.id} sourceInUs={sourceInUs} durationUs={durationUs} speed={speed} reverse={c.reverse} ramp={c.ramp} gain={c.volume} width={width} visible={local} color="#a1a1a9" />
        </div>
      )}

      {empty ? (
        // An empty shot is a gap in the film: no picture, what belongs there and how long it is.
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center gap-1.5 text-[11px] font-medium text-fg">
          {/* The name goes last as the gap narrows: it ties the gap to its row in Media. */}
          {(labelWidth(label, 500) + 30 <= width || labelWidth(label, 500) + 12 > width) && <Plus size={12} className="shrink-0 text-muted" />}
          {labelWidth(label, 500) + 12 <= width && <span className="whitespace-nowrap">{label}</span>}
          {labelWidth(label, 500) + 74 <= width && <span className="tabular shrink-0 font-normal text-muted">{formatDuration(durationUs)}</span>}
        </div>
      ) : isCaption ? (
        <div className="pointer-events-none absolute inset-0 flex items-center px-1 text-[11px] text-fg">
          {captionText ? <span className="whitespace-nowrap text-fg/90">{captionText}</span> : <span aria-hidden className="mx-auto size-[3px] shrink-0 rounded-full bg-fg/50" />}
        </div>
      ) : c.type !== "media" ? (
        <div
          className={`pointer-events-none absolute inset-0 flex items-center gap-1.5 text-[13px] ${selected ? "font-semibold text-fg" : `font-medium ${title ? "text-clip-title-fg" : "text-fg/90"}`}`}
          style={{ paddingLeft: handle + 10, paddingRight: Math.max(handle + 10, width - shown + 6) }}
        >
          <Icon size={14} className={`shrink-0 ${selected ? "" : title ? "text-clip-title-icon" : "text-fg/70"}`} />
          <span className="truncate">{label}</span>
          {selected && shown - 2 * (handle + 10) >= labelWidth(label, 600, 13) + 92 && <span className="timecode ml-auto shrink-0 pr-1.5 pl-2 text-[12px] font-medium text-fg/80">{formatTime(durationUs)}</span>}
        </div>
      ) : sound ? (
        <div className="pointer-events-none absolute top-[3px] flex h-[15px] items-center gap-1.5 text-[12px] font-medium text-clip-audio-fg" style={{ left: Math.max(nameLeft, handle + 4), right: Math.max(handle + 8, width - shown + 6) }}>
          {shown >= 28 && <Icon size={13} className="shrink-0 text-clip-audio-icon" />}
          {shown >= 56 && <span className="truncate">{label}</span>}
          {silent && shown >= 44 && (
            <span data-silent-song className="flex h-[17px] shrink-0 items-center gap-1 rounded-[4px] bg-black/65 px-1.5 text-[11px] font-semibold text-fg">
              <TriangleAlert size={11} className="text-warn" />
              {shown >= labelWidth(label, 500, 12) + 130 && "Missing song"}
            </span>
          )}
          {speedChip}
        </div>
      ) : (
        <div className="pointer-events-none absolute inset-x-0 top-[5px] flex items-center gap-1 text-[12px] font-semibold text-white" style={{ paddingLeft: handle + 5, paddingRight: Math.max(handle + 5, width - shown + 5) }}>
          {!continues && !gaugeAlone && shown - (speedChip ? SPEED_CHIP_W : 0) >= 40 && (
            <span className="flex h-5 min-w-0 items-center rounded-[5px] bg-black/65 px-1.5">
              <span className="truncate">{label}</span>
            </span>
          )}
          {speedChip && <span className="ml-auto flex shrink-0">{speedChip}</span>}
        </div>
      )}
      {gaugeAlone && (
        <span className="pointer-events-none absolute top-1 left-1/2 flex h-[17px] -translate-x-1/2 items-center rounded-[3px] bg-black/60 px-px text-fg">
          <Gauge size={11} aria-label={`Plays at ${Number(speed.toFixed(2))}×`} />
        </span>
      )}

      <span
        className={`pointer-events-none absolute inset-0 rounded-[7px] ${
          mark === "back"
            ? "border-2 border-dashed border-accent"
            : mark === "gone"
              ? "border-2 border-dashed border-danger bg-[repeating-linear-gradient(135deg,rgb(0_0_0/.55)_0_6px,rgb(255_69_58/.25)_6px_12px)]"
              : replacing
                ? `inset-ring-2 ${replacing === "short" ? "inset-ring-danger bg-danger/15" : "inset-ring-accent bg-accent/15"}`
                : mark
                  ? "inset-ring-2 inset-ring-accent"
                  : selected
                    ? "border-2 border-white"
                    : empty
                      ? "border border-dashed border-white/35 group-hover:border-white/60"
                      : "border border-white/[.08] group-hover:border-white/30"
        }`}
      />

      {agentMark && (
        <span data-agent-mark aria-hidden className="pointer-events-none absolute inset-0 rounded-[7px] border-[1.5px] border-black/60">
          <span className="absolute -inset-[1.5px] rounded-[7px] border-[1.5px] border-dashed" style={{ borderColor: agentMark }} />
        </span>
      )}

      {(mark || replacing) && width > (empty ? 62 : 56) && (
        <span
          data-peek-word
          className={`pointer-events-none absolute top-[5px] flex h-5 items-center whitespace-nowrap rounded-[5px] px-1.5 text-[10px] font-semibold ${mark === "gone" || replacing === "short" ? "bg-black/75 text-danger" : "bg-accent-strong text-white"}`}
          style={{ right: handle + 5 }}
        >
          {mark ? PEEK_WORDS[mark] : replacing === "short" ? "Too short" : empty ? "Fill" : "Replace"}
        </span>
      )}
      {missing && !mark && !replacing && width > 56 && (
        <span className="pointer-events-none absolute top-[5px] flex h-5 items-center gap-1 rounded-[5px] bg-black/75 px-1.5 text-[10px] font-semibold text-warn" style={{ right: handle + 5 }}>
          <TriangleAlert size={10} />
          {width > 160 && "Missing"}
        </span>
      )}
      {clip.animIn && (
        <div
          className="pointer-events-none absolute left-0 top-0 h-[3px] rounded-br bg-fg/80"
          style={{ width: endBar(clip.animIn) }}
        />
      )}
      {clip.animOut && (
        <div
          className="pointer-events-none absolute right-0 top-0 h-[3px] rounded-bl bg-fg/80"
          style={{ width: endBar(clip.animOut) }}
        />
      )}
      {clip.animLoop && (
        <div
          data-loop
          className="pointer-events-none absolute top-0 border-t-[3px] border-dotted border-fg/60"
          style={{ left: endBar(clip.animIn), right: endBar(clip.animOut) }}
        />
      )}

      {selected && !ghost && clip.keyframes.length > 0 && (
        <div className={`absolute inset-x-0 ${track.id === MAIN_TRACK ? "bottom-[7px]" : "top-1/2"}`}>
          {clip.keyframes.map((k) => (
            <button
              key={k.tUs}
              type="button"
              aria-label={`Go to keyframe at ${formatDuration(k.tUs)}`}
              title="Keyframe"
              // Not a clip drag; Enter and Space activate it like a click.
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => useEditor.getState().seek(clip.startUs + k.tUs)}
              className="absolute -top-[5px] h-[10px] w-[10px] -translate-x-1/2 rotate-45 rounded-[1px] border border-black/70 bg-fg hover:bg-accent"
              // Clear of the trim handles, but never so far in that a short clip's first and last keys meet.
              style={{ left: Math.max(Math.min(EDGE + 7, width / 4), Math.min(width - Math.min(EDGE + 7, width / 4), (k.tUs / US) * zoom)) }}
            />
          ))}
        </div>
      )}

      {!locked &&
        (["left-0", "right-0"] as const).map((side) => (
          <div
            key={side}
            className={`absolute inset-y-0 ${side} flex cursor-ew-resize items-center justify-center ${isCaption ? "" : selected ? "bg-white" : "group-hover:bg-white/25"}`}
            style={{ width: trimZone(width) }}
          >
            {isCaption ? (
              <span className={`absolute inset-y-0 w-[3px] ${side === "left-0" ? "left-0" : "right-0"} ${selected ? "bg-white" : "group-hover:bg-white/30"}`} />
            ) : (
              selected && <span className={`h-3 w-0.5 rounded-full ${tone}`} />
            )}
          </div>
        ))}

      {fadeDots &&
        (
          [
            ["in", fadeIn, 0, width / 2 - FADE_HANDLE, "Drag to fade the sound in", fadeIn > 0],
            ["out", width - fadeOut, width / 2, width - FADE_HANDLE, "Drag to fade the sound out", fadeOut > 0],
          ] as const
        ).map(
          ([end, x, min, max, title, set]) =>
            (set || !locked) && (
              <div
                key={end}
                data-fade={locked ? undefined : end}
                title={locked ? undefined : title}
                className={`absolute flex items-center justify-center ${locked ? "pointer-events-none" : "cursor-ew-resize"} ${set || selected || fades ? "" : "opacity-0 group-hover:opacity-100"}`}
                style={{ top: set ? -3 : WAVE_TOP, left: Math.max(min, Math.min(max, x - FADE_HANDLE / 2)), width: FADE_HANDLE, height: FADE_HANDLE }}
              >
                <span className="size-2.5 rounded-full border-[1.5px] border-clip-audio bg-white" />
              </div>
            ),
        )}
    </div>
  );
});
