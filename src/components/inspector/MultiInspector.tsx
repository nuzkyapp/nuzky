import { useShallow } from "zustand/react/shallow";
import { Copy, Layers, Repeat2, RotateCcw, Trash2 } from "lucide-react";
import { cropAndMask, ownTransform } from "../../lib/keyframes";
import { LIMITS } from "../../lib/limits";
import { ADJUST_ROWS, DEFAULT_TRANSFORM, NO_ADJUST, SPEED_PRESETS, SPLIT_LAYOUTS, pipBox, sameAdjust } from "../../lib/presets";
import { deleteSelection, duplicateSelection, editClips, findClip, isCaptionTrack, patched, readoutTime, textScale, transformAtPlayhead, useCanvasUnit, useEditor, useTextScales, type StylePatch } from "../../lib/store";
import type { Adjust, Canvas, Clip, EditCmd, Project, Track, Transform } from "../../lib/types";
import { Button, IconButton, PresetTile, Section, Segmented, Slider } from "../ui";
import { InspectorHeader, QUIET } from "./Header";
import { BackgroundSection } from "./BackgroundSection";
import { ChromaKeySection } from "./ChromaKeySection";
import { EyeContactSection } from "./EyeContactSection";
import { DuckingRow, MonoRow, VoiceSection, speedSlider } from "./MediaSections";
import { StyleSection } from "./TextSection";
import { useKeyLabels } from "../../lib/keys";
import { byPart, overlapping, placeIn, useSavedLayouts } from "../../lib/savedLayouts";
import { MyLayouts } from "./MyLayouts";

type Found = { clip: Clip; track: Track };

/** What a clip offers to a shared edit. */
function facts(project: Project, { clip, track }: Found) {
  const c = clip.content;
  const asset = c.type === "media" ? project.assets.find((a) => a.id === c.assetId) : undefined;
  const onAudioTrack = track.kind === "audio";
  return {
    transform: !onAudioTrack && c.type !== "adjustment",
    adjust: c.type === "media" && !onAudioTrack && asset?.kind !== "audio",
    sound: c.type === "media" && c.speed !== 0 && (onAudioTrack || !!asset?.hasAudio),
    speed: c.type === "media" && c.speed !== 0 && !c.ramp?.length && asset?.kind !== "image",
    text: c.type === "text",
    kind: c.type === "text" ? (isCaptionTrack(track) ? "caption" : "text") : c.type === "adjustment" || c.type === "shape" || c.type === "graphic" ? c.type : onAudioTrack ? "audio" : (asset?.kind ?? "video"),
  };
}

/** The shared value, or mixed when the clips differ. */
function shared(values: number[]) {
  return { value: values[0] ?? 0, mixed: values.some((v) => Math.abs(v - values[0]) > 1e-4) };
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** Nouns for the selection summary: "2 videos · 3 captions · 1 audio clip". */
const KIND_NOUNS: Record<string, string> = { video: "video", image: "image", caption: "caption", text: "text clip", audio: "audio clip", adjustment: "adjustment layer", shape: "shape", graphic: "graphic" };

const KEYS = ["x", "y", "scale", "rotation", "opacity"] as const;

function TransformRows({ found, coalesce }: { found: Found[]; coalesce: string }) {
  const ids = found.map((f) => f.clip.id);
  // Plain numbers, so playback re-renders the rows only when a keyframed value moves.
  const flat = useEditor(
    useShallow((s) =>
      found.flatMap((f) => {
        const t = transformAtPlayhead(f.clip, readoutTime(s));
        return KEYS.map((k) => t[k]);
      }),
    ),
  );
  const field = (k: (typeof KEYS)[number]) => shared(found.map((_, i) => flat[i * KEYS.length + KEYS.indexOf(k)]));
  const keyed = found.filter((f) => f.clip.keyframes.length > 0).length;
  // One absolute value for every clip, keyframes included, so "110 % everywhere" really is everywhere.
  const set = (patch: Partial<Transform>, key: string) =>
    editClips(
      ids,
      (clip): EditCmd[] => {
        const cmds: EditCmd[] = [{ type: "updateClip", clipId: clip.id, transform: { ...ownTransform(clip), ...patch } }];
        if (clip.keyframes.length > 0) cmds.push({ type: "setKeyframes", clipId: clip.id, keyframes: clip.keyframes.map((k) => ({ ...k, transform: { ...k.transform, ...patch } })) });
        return cmds;
      },
      `${coalesce}:${key}`,
    );
  const reset = () =>
    editClips(ids, (clip, track) => [
      {
        type: "updateClip",
        clipId: clip.id,
        transform: { ...DEFAULT_TRANSFORM, y: isCaptionTrack(track) ? LIMITS.captionY : 0, ...cropAndMask(transformAtPlayhead(clip, useEditor.getState().timeUs)) },
      },
      { type: "setKeyframes", clipId: clip.id, keyframes: [] },
    ]);
  const scale = field("scale");
  const x = field("x");
  const y = field("y");
  const rotation = field("rotation");
  const opacity = field("opacity");
  return (
    <Section
      title="Transform"
      actions={
        <IconButton label="Reset transform of all selected clips" className={QUIET} onClick={reset}>
          <RotateCcw size={14} />
        </IconButton>
      }
    >
      {keyed > 0 && <p className="-mt-1 text-[12px] text-muted">{plural(keyed, "clip")} with keyframes: changes apply to every keyframe.</p>}
      <Slider label="Scale" mixed={scale.mixed} value={scale.value * 100} min={10} max={400} step={1} unit="%" format={(v) => String(Math.round(v))} onChange={(v) => set({ scale: v / 100 }, "scale")} />
      <Slider label="Position X" mixed={x.mixed} value={x.value * 100} min={-100} max={100} step={0.5} unit="%" format={(v) => v.toFixed(1)} onChange={(v) => set({ x: v / 100 }, "x")} />
      <Slider label="Position Y" mixed={y.mixed} value={y.value * 100} min={-100} max={100} step={0.5} unit="%" format={(v) => v.toFixed(1)} onChange={(v) => set({ y: v / 100 }, "y")} />
      <Slider label="Rotation" mixed={rotation.mixed} value={rotation.value} min={-180} max={180} step={1} unit="°" format={(v) => String(Math.round(v))} onChange={(v) => set({ rotation: v }, "rot")} />
      <Slider label="Opacity" mixed={opacity.mixed} value={opacity.value * 100} min={0} max={100} step={1} unit="%" format={(v) => String(Math.round(v))} onChange={(v) => set({ opacity: v / 100 }, "opacity")} />
    </Section>
  );
}

type Split = (typeof SPLIT_LAYOUTS)[number];
type Cell = Split["cells"][number];
const near = (a: number, b: number) => Math.abs(a - b) < 1e-3;
const isPip = (split: Split) => split.layout === "pictureInPicture";

/** The corner window of a picture in picture of a w × h picture, in 0..1 of the frame. */
function corner(canvas: Canvas, w: number, h: number): Cell {
  const box = pipBox(canvas, w, h);
  return [box.left / canvas.width, box.top / canvas.height, (box.left + box.width) / canvas.width, (box.top + box.height) / canvas.height];
}

/** The part of `split` the clip's centre is in the middle of, or -1. Picture in picture's part 1 is the clip's own corner window. */
function cellOf(split: Split, clip: Clip, project: Project) {
  const t = ownTransform(clip);
  const c = clip.content;
  const asset = c.type === "media" ? project.assets.find((a) => a.id === c.assetId) : undefined;
  return split.cells.findIndex((cell, i) => {
    const [l, top, r, b] = isPip(split) && i === 0 ? (asset ? corner(project.canvas, asset.width, asset.height) : [NaN, NaN, NaN, NaN]) : cell;
    return near(t.x, (l + r) / 2 - 0.5) && near(t.y, (top + b) / 2 - 0.5);
  });
}

/** The smallest a picture in picture's window is drawn, in px, so its number fits in it. */
const WINDOW_PX = 14;

/**
 * A layout's cells drawn in the frame's shape, numbered in the order clips fill them. Picture in picture draws its window
 * where a picture of the frame's shape goes, at least `WINDOW_PX` across, over the whole frame numbered below it.
 */
function SplitDiagram({ split, canvas }: { split: Split; canvas: Canvas }) {
  const aspect = canvas.width / canvas.height;
  // Inside the tile's 4:3 with room around it: a vertical frame fits its height, a wide one its width.
  const [w, h] = aspect >= 4 / 3 ? [80, 80 / aspect] : [44 * aspect, 44];
  const cells: Cell[] = split.cells.map(([l, t, r, b]) => [l * w, t * h, r * w, b * h]);
  const pip = isPip(split);
  if (pip) {
    const [l, t, r, b] = corner(canvas, canvas.width, canvas.height);
    cells[0] = [Math.min(l * w, r * w - WINDOW_PX), t * h, r * w, Math.max(b * h, t * h + WINDOW_PX)];
  }
  return (
    <svg aria-hidden className="absolute inset-0 m-auto" width={w} height={h} viewBox={`0 0 ${w} ${h}`}>
      {[...cells.keys()].reverse().map((i) => {
        const [l, t, r, b] = cells[i];
        const box = { x: l + 1, y: t + 1, width: r - l - 2, height: b - t - 2, rx: 2 };
        const window = pip && i === 0;
        const y = pip && i === 1 ? Math.max((t + b) / 2, cells[0][3] + 7) : (t + b) / 2;
        return (
          <g key={i}>
            {window && <rect {...box} strokeWidth={1.5} className="fill-bg stroke-bg" />}
            <rect {...box} className={window ? "fill-white/[.3]" : "fill-white/[.14]"} />
            <text x={(l + r) / 2} y={y} dominantBaseline="central" textAnchor="middle" className="fill-fg/80 text-[10px] font-semibold">
              {i + 1}
            </text>
          </g>
        );
      })}
    </svg>
  );
}

const UNDER_ALL = "a main-track clip shows under every other track, so it can't go in the corner window";

/**
 * 2 to 4 videos or images side by side: each layout puts them in its cells, the clip on the highest track in the first,
 * as the timeline lists them top down; the header's button moves each to the next cell.
 */
function SplitScreenRows({ found }: { found: Found[] }) {
  const project = useEditor((s) => s.snap!.project);
  const edit = useEditor((s) => s.edit);
  const track = (f: Found) => project.tracks.findIndex((t) => t.id === f.track.id);
  const ordered = [...found].sort((a, b) => track(b) - track(a) || a.clip.startUs - b.clip.startUs).map((f) => f.clip);
  const trackOf = (clip: Clip) => track(found.find((f) => f.clip.id === clip.id)!);
  const onMain = (clip: Clip) => found.some((f) => f.clip.id === clip.id && f.track.id === "main");
  const splits = SPLIT_LAYOUTS.filter((s) => s.cells.length === ordered.length);
  // The layout every clip sits in a cell of, one clip a cell, and the clips in the order of its cells. A picture in
  // picture's window under the other clip is hidden, so that is no layout.
  const placed = (split: Split) => {
    const byCell: (Clip | null)[] = split.cells.map(() => null);
    for (const clip of ordered) {
      const cell = cellOf(split, clip, project);
      if (cell < 0 || byCell[cell]) return null;
      byCell[cell] = clip;
    }
    const clips = byCell as Clip[];
    return isPip(split) && trackOf(clips[0]) < trackOf(clips[1]) ? null : clips;
  };
  const current = splits.find((s) => placed(s));
  const chosen = current && placed(current);
  const rotated = <T,>(all: T[]) => [all[all.length - 1], ...all.slice(0, -1)];
  const next = chosen && rotated(chosen);
  const under = (split: Split, clips: Clip[]) => isPip(split) && onMain(clips[0]);
  const layouts = useSavedLayouts((s) => s.layouts);
  const own = layouts.map((l) => ({ parts: l.parts, clips: byPart(project, ordered, l.parts) })).find((o) => o.clips);
  const ownSwaps = !!own && !overlapping(own.parts);
  const apply = (split: Split, clips: Clip[]) => edit({ type: "splitScreen", clipIds: clips.map((c) => c.id), layout: split.layout });
  const swap = ownSwaps
    ? null
    : current && next
      ? under(current, next)
        ? UNDER_ALL
        : null
      : own
        ? "the parts of this layout overlap, so the clip on the higher track has to stay in part 1"
        : "choose a layout first";
  return (
    <Section
      title="Split screen"
      actions={
        <IconButton
          label={swap ? `Move each clip to the next part: ${swap}` : "Move each clip to the next part"}
          className={QUIET}
          disabled={!!swap}
          onClick={() => {
            if (ownSwaps && own?.clips) placeIn(rotated(own.clips).map((c) => c.id), own.parts);
            else if (current && next) apply(current, next);
          }}
        >
          <Repeat2 size={14} />
        </IconButton>
      }
    >
      <div className="grid grid-cols-3 gap-2" data-split-screen>
        {splits.map((split) => {
          const clips = (split === current && chosen) || ordered;
          const off = under(split, clips);
          return (
            <PresetTile
              key={split.layout}
              label={split.label}
              title={off ? `${split.title ?? split.label}: ${UNDER_ALL}` : split.title}
              disabled={off}
              selected={split === current}
              checkLeft={isPip(split)}
              onClick={() => apply(split, clips)}
            >
              <SplitDiagram split={split} canvas={project.canvas} />
            </PresetTile>
          );
        })}
      </div>
      <MyLayouts ordered={ordered} />
    </Section>
  );
}

const adjustOf = (clip: Clip) => (clip.content.type === "media" ? clip.content.adjust : NO_ADJUST);

function AdjustRows({ found, coalesce }: { found: Found[]; coalesce: string }) {
  const ids = found.map((f) => f.clip.id);
  const set = (key: keyof Adjust, v: number) =>
    editClips(ids, (c) => (c.content.type === "media" ? { type: "updateClip", clipId: c.id, adjust: { ...c.content.adjust, [key]: v / 100 } } : null), `${coalesce}:adjust:${key}`);
  const untouched = found.every((f) => sameAdjust(adjustOf(f.clip), NO_ADJUST));
  return (
    <Section
      title="Adjust"
      actions={
        <IconButton label="Reset adjustments of all selected clips" className={QUIET} disabled={untouched} onClick={() => editClips(ids, (c) => ({ type: "updateClip", clipId: c.id, adjust: NO_ADJUST }))}>
          <RotateCcw size={14} />
        </IconButton>
      }
    >
      {ADJUST_ROWS.map((r) => {
        const s = shared(found.map((f) => adjustOf(f.clip)[r.key]));
        return <Slider key={r.key} label={r.label} mixed={s.mixed} value={s.value * 100} min={r.min} max={100} step={1} format={(v) => String(Math.round(v))} onChange={(v) => set(r.key, v)} />;
      })}
    </Section>
  );
}

const speedOf = (clip: Clip) => (clip.content.type === "media" ? clip.content.speed : 1);

function SpeedRows({ found, coalesce }: { found: Found[]; coalesce: string }) {
  // Main-track clips first: the clips over them follow their speed, then take the typed one.
  const ids = [...found].sort((a, b) => Number(b.track.id === "main") - Number(a.track.id === "main")).map((f) => f.clip.id);
  const s = shared(found.map((f) => speedOf(f.clip)));
  const edit = useEditor((st) => st.edit);
  const speed = (v: number) => Math.round(v * 100) / 100;
  const set = (v: number, key: string) =>
    edit((project) => {
      const now = ids.map((id) => findClip(project, id));
      return now.every((f) => f && facts(project, f).speed) ? ids.map((clipId): EditCmd => ({ type: "updateClip", clipId, speed: speed(v) })) : null;
    }, `${coalesce}:${key}`);
  return (
    <Section title="Speed">
      <Segmented
        label="Speed presets"
        value={s.mixed ? null : (SPEED_PRESETS.find((p) => Math.abs(p - s.value) < 0.005) ?? null)}
        onChange={(p) => set(p, `speed-preset:${Date.now()}`)}
        options={SPEED_PRESETS.map((p) => ({ id: p, label: `${p}x` }))}
      />
      <Slider label="Speed" mixed={s.mixed} value={Math.log10(s.value)} {...speedSlider} onChange={(v) => set(10 ** v, "speed")} />
    </Section>
  );
}

function VolumeRow({ found, coalesce }: { found: Found[]; coalesce: string }) {
  const ids = found.map((f) => f.clip.id);
  const s = shared(found.map((f) => (f.clip.content.type === "media" ? f.clip.content.volume : 0)));
  return (
    <Section title="Audio">
      <Slider
        label="Volume"
        mixed={s.mixed}
        value={s.value * 100}
        min={0}
        max={200}
        step={1}
        unit="%"
        format={(v) => String(Math.round(v))}
        onChange={(v) => editClips(ids, (c) => ({ type: "updateClip", clipId: c.id, volume: v / 100 }), `${coalesce}:volume`)}
      />
      <DuckingRow clips={found.map((f) => f.clip)} coalesce={coalesce} />
      <MonoRow clips={found.map((f) => f.clip)} />
    </Section>
  );
}

function StyleRows({ found, coalesce }: { found: Found[]; coalesce: string }) {
  const unit = useCanvasUnit();
  const ids = found.map((f) => f.clip.id);
  const texts = found.map((f) => f.clip).filter((c) => c.content.type === "text");
  const styles = texts.flatMap((c) => (c.content.type === "text" ? [c.content.style] : []));
  const scales = useTextScales(texts);
  const setStyle = (patch: StylePatch, key: string) => {
    const timeUs = useEditor.getState().timeUs;
    editClips(ids, (c) => (c.content.type === "text" ? { type: "updateClip", clipId: c.id, style: patched(c.content.style, patch, textScale(c, timeUs)) } : null), `${coalesce}:style:${key}`);
  };
  return <StyleSection style={styles[0]} styles={styles} setStyle={setStyle} unit={unit} scale={scales[0]} scales={scales} />;
}

/** Several clips: the controls they all share, each change applied to all of them as one undo step. */
export function MultiInspector({ ids }: { ids: string[] }) {
  const { withKey } = useKeyLabels();
  const project = useEditor((s) => s.snap!.project);
  const found = ids.map((id) => findClip(project, id)).filter((f): f is Found => !!f);
  const info = found.map((f) => facts(project, f));
  const all = (k: "transform" | "adjust" | "sound" | "speed" | "text") => found.length > 0 && info.every((i) => i[k]);
  const counts = new Map<string, number>();
  for (const i of info) counts.set(i.kind, (counts.get(i.kind) ?? 0) + 1);
  const detail = [...counts].map(([kind, n]) => plural(n, KIND_NOUNS[kind] ?? kind)).join(" · ");
  // Scoped to this selection, so a drag is one undo step and never merges with another selection's.
  const coalesce = `multi:${ids.join(",")}`;
  return (
    <>
      <InspectorHeader icon={Layers} title={`${found.length} clips selected`} detail={detail} />
      <div className="scroll-shown min-h-0 flex-1 overflow-y-auto">
        <div className="grid grid-cols-2 gap-2 border-b border-white/[.07] px-4 pb-4 pt-1">
          <Button onClick={duplicateSelection} title={withKey("Duplicate", "duplicate")}>
            <Copy size={14} /> Duplicate
          </Button>
          <Button variant="danger" onClick={deleteSelection} title={withKey("Delete", "delete")}>
            <Trash2 size={14} /> Delete
          </Button>
        </div>
        {found.length >= 2 && found.length <= 4 && all("adjust") && found.every((f) => f.track.kind === "video") && <SplitScreenRows found={found} />}
        {all("transform") && <TransformRows found={found} coalesce={coalesce} />}
        {all("text") && <StyleRows found={found} coalesce={coalesce} />}
        {all("adjust") && <BackgroundSection clips={found.map((f) => f.clip)} />}
        {all("adjust") && <ChromaKeySection clips={found.map((f) => f.clip)} />}
        {info.every((i) => i.kind === "video") && <EyeContactSection clips={found.map((f) => f.clip)} />}
        {all("adjust") && <AdjustRows found={found} coalesce={coalesce} />}
        {all("speed") && <SpeedRows found={found} coalesce={coalesce} />}
        {all("sound") && <VolumeRow found={found} coalesce={coalesce} />}
        {all("sound") && <VoiceSection clips={found.map((f) => f.clip)} coalesce={coalesce} />}
      </div>
    </>
  );
}
