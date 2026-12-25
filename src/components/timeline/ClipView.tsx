import { memo, useEffect } from "react";
import { AudioLines, Film, Gauge, Image as ImageIcon, Layers, Plus, Rewind, Shapes, SlidersHorizontal, Snowflake, TriangleAlert, Type } from "lucide-react";
import { retime, type Timing } from "../../lib/retime";
import { graphicName } from "../../lib/graphics";
import { shapeName } from "../../lib/shapes";
import { adjustmentName } from "../../lib/effects";
import { MAIN_TRACK, isCaptionTrack, stemName, useEditor, waveformKey } from "../../lib/store";
import { US, formatDuration } from "../../lib/time";
import { PEEK_WORDS, type PeekMark } from "../../lib/peek";
import type { Animation, Asset, Clip, Filmstrip, Track } from "../../lib/types";
import { BeatTicks } from "./BeatTicks";
import { Waveform } from "./Waveform";

/** Width of `text` in px in the timeline's 11 px Inter at `weight`, measured once per text. */
const measured = new Map<string, number>();
let pen: CanvasRenderingContext2D | null = null;
function labelWidth(text: string, weight: number) {
  const key = `${weight} ${text}`;
  let w = measured.get(key);
  if (w === undefined) {
    pen ??= document.createElement("canvas").getContext("2d");
    if (!pen) return text.length * 6.5;
    pen.font = `${weight} 11px "Inter UI"`;
    w = Math.ceil(pen.measureText(text).width);
    if (measured.size > 4000) measured.clear();
    measured.set(key, w);
  }
  return w;
}

/** The leading words of `text` that fit whole in `room` px; null when not even the first does. */
function fitWords(text: string, room: number) {
  if (labelWidth(text, 400) <= room) return text;
  const words = text.split(" ");
  for (let n = words.length - 1; n > 0; n--) {
    const part = words.slice(0, n).join(" ");
    if (labelWidth(part, 400) <= room) return part;
  }
  return null;
}

const EDGE = 8;
/** Width of the trim handles, and of the zone at each end that trims instead of moving: a quarter of a short clip, so its middle still moves it. */
export const trimZone = (width: number) => Math.min(EDGE, width / 4);
/** Size of the zone at each top corner of a sound clip's waveform that drags its fade instead of trimming. */
const FADE_HANDLE = 16;
/** A sound clip's name row; its waveform starts below it. */
const WAVE_TOP = 17;

/** What a clip's look takes from its track, the same object while that stays, whatever happens to the other clips. */
export type ClipTrack = { id: string; kind: Track["kind"]; hidden: boolean; captions: boolean };

const clipTracks = new Map<string, ClipTrack>();
export function clipTrack(track: Track): ClipTrack {
  const known = clipTracks.get(track.id);
  const now = { id: track.id, kind: track.kind, hidden: track.hidden, captions: isCaptionTrack(track) };
  if (known && known.kind === now.kind && known.hidden === now.hidden && known.captions === now.captions) return known;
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

/** Frames from the filmstrip sprite matching the source time under each tile. */
function FilmstripTiles({
  strip,
  timing,
  durationUs,
  zoom,
  width,
  height,
  visible,
}: {
  strip: Filmstrip;
  /** Where the clip plays its file, ramp and direction included. */
  timing: Timing;
  durationUs: number;
  zoom: number;
  width: number;
  height: number;
  visible: [number, number];
}) {
  const tileW = Math.max(8, (height * strip.frameWidth) / strip.frameHeight);
  const first = Math.max(0, Math.floor(visible[0] / tileW));
  const last = Math.min(Math.ceil(width / tileW), Math.ceil(visible[1] / tileW));
  const tiles = [];
  const map = retime(timing, durationUs);
  for (let i = first; i < last; i++) {
    const sourceUs = map.sourceAt((((i + 0.5) * tileW) / zoom) * US);
    const frame = Math.max(0, Math.min(strip.count - 1, Math.round(sourceUs / strip.intervalUs)));
    tiles.push(
      <div
        key={i}
        className="absolute inset-y-0"
        style={{
          left: i * tileW,
          width: tileW,
          backgroundImage: `url(${strip.url})`,
          backgroundSize: `${strip.count * tileW}px ${height}px`,
          backgroundPosition: `${-frame * tileW}px 0`,
        }}
      />,
    );
  }
  return <div className="pointer-events-none absolute inset-0 overflow-hidden">{tiles}</div>;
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
  replacing,
  dimmed,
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
  /** Dragged media dropped now would go in this clip, or is too short for it. */
  replacing?: "replace" | "short";
  /** While Undo or Redo is hovered: the clip stays as it is, so it steps back for the ones that change. */
  dimmed?: boolean;
  onPointerDown?: (e: React.PointerEvent, clip: Clip, trackId: string) => void;
  onContextMenu?: (e: React.MouseEvent, clip: Clip) => void;
}) {
  // Detached sound keeps pointing at the video file; the audio track decides how it looks.
  const sound = track.kind === "audio" || asset?.kind === "audio";
  const empty = !!asset?.emptyShot;
  const visual = !!asset && !sound && !empty;
  const thumb = useEditor((s) => (visual ? s.thumbs[asset.id] : undefined));
  const strip = useEditor((s) => (visual && asset.kind === "video" ? s.filmstrips[asset.id] : undefined));
  useEffect(() => {
    if (!visual) return;
    useEditor.getState().loadThumb(asset.id);
    if (asset.kind === "video") useEditor.getState().loadFilmstrip(asset.id);
  }, [asset, visual]);

  const { startUs, durationUs } = timing ?? clip;
  const c = clip.content;
  // Inset by 1 px on each side so the cut between neighbouring clips stays visible.
  const left = (startUs / US) * zoom + 1;
  const width = Math.max(2, (durationUs / US) * zoom - 2);
  const innerH = height - 8;
  const isCaption = c.type === "text" && track.captions;
  // Captions run the video's length, so they are a quiet tint of their colour with a full-colour top edge; selected, solid.
  const bg = c.type === "adjustment" ? "bg-clip-adjustment" : c.type === "shape" ? "bg-clip-shape" : c.type === "graphic" ? "bg-clip-graphic" : c.type === "text" ? (isCaption ? (selected ? "bg-clip-captions" : "bg-clip-captions/55 caption-edge") : "bg-clip-title") : sound ? "bg-clip-audio" : empty ? "bg-panel" : asset?.kind === "image" ? "bg-clip-image" : "bg-clip-video";
  const speed = c.type === "media" ? c.speed : 1;
  const Icon = c.type === "adjustment" ? SlidersHorizontal : c.type === "shape" ? Shapes : c.type === "graphic" ? Layers : c.type === "text" ? Type : sound ? AudioLines : asset?.kind === "image" ? ImageIcon : speed === 0 ? Snowflake : Film;
  const stem = stemName(clip);
  const label = c.type === "text" ? c.text : c.type === "adjustment" ? adjustmentName(clip) : c.type === "shape" ? shapeName(c.kind) : c.type === "graphic" ? graphicName(c.scene) : [stem, asset?.name ?? "Missing media"].filter(Boolean).join(" · ");
  // A caption shows the words that fit whole, else a small dot, never a cut word; every caption keeps the same fill and top
  // edge, so the row reads as one band whatever room a block has for its text.
  const captionText = isCaption ? (fitWords(label, width - 8) ?? "") : "";
  // A piece cut from the same file as the clip right before it keeps only its length; the run's first piece, and a
  // selected one, name the file, so a row of cuts does not repeat one name over every picture.
  const continues = follows && !selected;
  const sourceInUs = timing?.sourceInUs ?? (c.type === "media" ? c.sourceInUs : 0);
  const soundStrip = visual && c.type === "media" && asset.kind === "video" && asset.hasAudio && c.volume > 0;
  const local: [number, number] = [visible[0] - left, visible[1] - left];
  const onScreen = local[1] > 0 && local[0] < width;
  const fade = sound && c.type === "media" ? (fades ?? { inUs: c.fadeInUs, outUs: c.fadeOutUs }) : null;
  /** The bar of an entry or exit animation, never past the clip's middle. */
  const endBar = (animation: Animation | null | undefined) => (animation ? Math.min(width / 2, (animation.durationUs / US) * zoom) : 0);
  const fadeIn = fade ? (fade.inUs / US) * zoom : 0;
  const fadeOut = fade ? (fade.outUs / US) * zoom : 0;
  const fadeHandles = !!fade && !locked && !ghost && width >= 3 * FADE_HANDLE;
  const waveH = innerH - WAVE_TOP - 3;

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
      className={`group absolute top-1 bottom-1 overflow-hidden ${"rounded-[4px]"} ${bg} ${ghost ? "z-30 opacity-85 shadow-[0_4px_12px_rgb(0_0_0/.5)]" : `[contain:layout_paint_style] ${onScreen ? "" : "[content-visibility:hidden]"} ${selected ? "z-10" : ""}`} ${
        track.hidden ? "opacity-40" : dimmed ? "opacity-35" : ""
      } ${locked ? "cursor-default" : "cursor-grab active:cursor-grabbing"}`}
      style={{
        left,
        width,
        backgroundImage: visual && !strip && thumb ? `url(${thumb})` : undefined,
        backgroundSize: "auto 100%",
        backgroundRepeat: "repeat-x",
      }}
      title={empty && !ghost ? `${label}, ${formatDuration(durationUs)}. Drop a video or picture here` : undefined}
      aria-label={`${label}, ${formatDuration(durationUs)}${missing ? ", file missing" : ""}${empty ? ", empty shot" : ""}`}
    >
      {strip && c.type === "media" && <FilmstripTiles strip={strip} timing={{ ...c, sourceInUs }} durationUs={durationUs} zoom={zoom} width={width} height={innerH} visible={local} />}
      {sound && asset && c.type === "media" && (
        // The name gets its own row above the sound, so the bars, beats and fades below it are never covered.
        <div className="pointer-events-none absolute inset-x-0" style={{ top: WAVE_TOP, height: waveH }}>
          <Waveform assetId={waveformKey(asset.id, c.stem)} sourceInUs={sourceInUs} durationUs={durationUs} speed={speed} reverse={c.reverse} ramp={c.ramp} gain={c.volume} width={width} visible={local} color="#5fd497" className="absolute top-0 h-full" />
          <BeatTicks path={asset.path} sourceInUs={sourceInUs} speed={speed} reverse={c.reverse} ramp={c.ramp} durationUs={durationUs} zoom={zoom} width={width} height={waveH} visible={local} />
          {(fadeIn > 0 || fadeOut > 0) && (
            // The fades as ramps over the waveform: the shaded corner above the line is how much quieter the sound plays there.
            // The line has a dark edge, like the snap guide, so it stays visible over loud sound.
            <svg className="absolute left-0 top-0" width={width} height={waveH}>
              {fadeIn > 0 && <path d={`M0 0H${fadeIn}L0 ${waveH}Z`} className="fill-black/45" />}
              {fadeOut > 0 && <path d={`M${width} 0H${width - fadeOut}L${width} ${waveH}Z`} className="fill-black/45" />}
              {[fadeIn > 0 && `M0 ${waveH}L${fadeIn} 0`, fadeOut > 0 && `M${width - fadeOut} 0L${width} ${waveH}`].map(
                (d) =>
                  d && (
                    <g key={d}>
                      <path d={d} strokeWidth={3} className="stroke-black/50" />
                      <path d={d} strokeWidth={1.5} className="stroke-white/90" />
                    </g>
                  ),
              )}
            </svg>
          )}
        </div>
      )}
      {soundStrip && (
        <div className="pointer-events-none absolute inset-x-0 bottom-0 h-3.5 bg-[#141416]">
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
      ) : c.type !== "media" ? (
        // Text, shapes and adjustment layers sit straight on their colour, centred; caption clips are short and the track header carries their icon, so the text gets the room.
        <div className={`pointer-events-none absolute inset-0 flex items-center gap-1.5 text-[11px] text-fg ${isCaption ? "px-1" : "px-2 font-medium"}`}>
          {!isCaption && <Icon size={11} className="shrink-0" />}
          {isCaption ? (
            captionText ? <span className="whitespace-nowrap text-fg/90">{captionText}</span> : <span aria-hidden className="mx-auto size-[3px] shrink-0 rounded-full bg-fg/50" />
          ) : (
            <span className="truncate">{label}</span>
          )}
          {width > 110 && <span className="tabular shrink-0 font-normal text-fg/70">{formatDuration(durationUs)}</span>}
        </div>
      ) : (
        // Over pictures the name sits in a dark chip, readable over bright footage. A plain fill, not a blur: there is one per clip.
        // On sound it sits on the clip's colour in the row above the waveform.
        <div className={`pointer-events-none absolute inset-x-0 ${sound ? "top-0.5" : "top-1"} flex items-center gap-1 px-2.5 text-[11px] font-medium text-fg`}>
          <span className={`flex min-w-0 items-center gap-1 ${continues && width <= 72 ? "hidden" : ""} ${sound ? "h-3.5" : `h-[17px] rounded-[3px] bg-black/60 ${continues ? "px-1.5" : "pl-[5px] pr-1.5"}`}`}>
            {!continues && <Icon size={11} className="shrink-0" />}
            {/* The name shows whole, or the chip keeps only the length: a file name cut to "The…" says nothing. */}
            {!continues &&
              // Two parts of one file sit under each other, so which part it is shows as long as that fits.
              [label, stem].flatMap((name) => (name && labelWidth(name, 500) + (width > 110 ? 76 : 40) <= width ? [name] : [])).slice(0, 1).map((name) => (
                <span key={name} className="truncate">
                  {name}
                </span>
              ))}
            {width > 72 && <span className={`tabular shrink-0 font-normal text-fg/80 ${continues ? "" : "pl-0.5"}`}>{formatDuration(durationUs)}</span>}
          </span>
          {c.type === "media" && (speed !== 1 || c.reverse || !!c.ramp?.length) && speed !== 0 && width > 40 && (
            <span className={`tabular ml-auto flex shrink-0 items-center gap-1 font-semibold ${sound ? "h-3.5" : "h-[17px] rounded-[3px] bg-black/60 px-1"}`}>
              {c.reverse && <Rewind size={11} aria-label="Plays backwards" />}
              {(speed !== 1 || !!c.ramp?.length) && <Gauge size={11} />}
              {c.ramp?.length
                ? `${Number(Math.min(...c.ramp.map((p) => p.speed)).toFixed(2))}–${Number(Math.max(...c.ramp.map((p) => p.speed)).toFixed(2))}x`
                : speed !== 1 && `${Number(speed.toFixed(2))}x`}
            </span>
          )}
        </div>
      )}
      {/* A piece too narrow for the speed, such as a pause sped up, keeps the gauge alone. */}
      {c.type === "media" && speed !== 1 && speed !== 0 && !c.ramp?.length && width > 14 && width <= 40 && (
        <span className="pointer-events-none absolute top-1 left-1/2 flex h-[17px] -translate-x-1/2 items-center rounded-[3px] bg-black/60 px-px text-fg">
          <Gauge size={11} aria-label={`Plays at ${Number(speed.toFixed(2))}x`} />
        </span>
      )}

      {/* The edge goes over the frames: a hairline with its top and bottom edges, or the selection ring. */}
      {!mark && !replacing && !selected && !empty && <span aria-hidden className="clip-bevel pointer-events-none absolute inset-0 overflow-hidden rounded-[4px]" />}
      <span
        className={`pointer-events-none absolute inset-0 rounded-[4px] ${
          mark === "back"
            ? "border-2 border-dashed border-accent"
            : mark === "gone"
              ? "border-2 border-dashed border-danger bg-[repeating-linear-gradient(135deg,rgb(0_0_0/.55)_0_6px,rgb(255_69_58/.25)_6px_12px)]"
              : replacing
                ? `inset-ring-2 ${replacing === "short" ? "inset-ring-danger bg-danger/15" : "inset-ring-accent bg-accent/15"}`
                : mark
                  ? "inset-ring-2 inset-ring-accent"
                : selected
                  ? "inset-ring-2 inset-ring-accent"
                  : empty
                    ? "border border-dashed border-white/35 group-hover:border-white/60"
                    : "border border-white/10 group-hover:border-white/30"
        }`}
      />

      {(mark || replacing) && width > (empty ? 62 : 56) && (
        <span
          className={`pointer-events-none absolute right-1 top-1 flex h-[17px] items-center whitespace-nowrap rounded-[5px] px-1.5 text-[10px] font-semibold ${mark === "gone" || replacing === "short" ? "bg-black/75 text-danger" : "bg-accent-strong text-white"}`}
        >
          {mark ? PEEK_WORDS[mark] : replacing === "short" ? "Too short" : empty ? "Fill" : "Replace"}
        </span>
      )}
      {missing && !mark && !replacing && width > 56 && (
        <span className="pointer-events-none absolute right-1 top-1 flex h-[17px] items-center gap-1 rounded-[5px] bg-black/75 px-1 text-[10px] font-semibold text-warn">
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

      {/* The main track's diamonds run along the bottom, clear of its cut markers on the top edge. All stay clear of the trim handles. */}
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

      {/* Trim handles: accent with a dark grip when selected, a faint hint on hover so edges look grabbable. The clip's rounding clips them. */}
      {!locked &&
        (["left-0", "right-0"] as const).map((side) => (
          <div
            key={side}
            className={`absolute inset-y-0 ${side} flex cursor-ew-resize items-center justify-center ${isCaption ? "" : selected ? "bg-accent" : "group-hover:bg-white/25"}`}
            style={{ width: trimZone(width) }}
          >
            {/* On a caption, a word or two wide, the handle shows as a 3 px bar so it does not cover the word; it still grabs 8 px. */}
            {isCaption ? (
              <span className={`absolute inset-y-0 w-[3px] ${side === "left-0" ? "left-0" : "right-0"} ${selected ? "bg-accent" : "group-hover:bg-white/30"}`} />
            ) : (
              selected && <span className="h-3.5 w-0.5 rounded-full bg-black/55" />
            )}
          </div>
        ))}

      {/* Fade handles: a dot at the end of each fade, over the top of the trim handles while there is none; drag along the
          clip. Each keeps to its half, so two fades meeting in the middle can both still be grabbed. */}
      {fadeHandles &&
        (
          [
            ["in", fadeIn, 0, width / 2 - FADE_HANDLE, "Drag to fade the sound in"],
            ["out", width - fadeOut, width / 2, width - FADE_HANDLE, "Drag to fade the sound out"],
          ] as const
        ).map(([end, x, min, max, title]) => (
          <div
            key={end}
            data-fade={end}
            title={title}
            className={`absolute flex cursor-ew-resize items-center justify-center ${selected || fades ? "" : "opacity-0 group-hover:opacity-100"}`}
            style={{ top: WAVE_TOP, left: Math.max(min, Math.min(max, x - FADE_HANDLE / 2)), width: FADE_HANDLE, height: FADE_HANDLE }}
          >
            <span className="h-2.5 w-2.5 rounded-full border border-black/70 bg-fg" />
          </div>
        ))}
    </div>
  );
});
