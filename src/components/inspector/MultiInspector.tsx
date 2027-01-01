import { useShallow } from "zustand/react/shallow";
import { Copy, Layers, Repeat2, RotateCcw, Trash2 } from "lucide-react";
import { cropAndMasks, transformEdits } from "../../lib/keyframes";
import { ADJUST_ROWS, DEFAULT_TRANSFORM, NO_ADJUST, SPEED_PRESETS, sameAdjust } from "../../lib/presets";
import { UNDER_ALL, corner, cornerUnder, isPip, placedIn, rotated, splitsFor, topDown, type Cell, type Split } from "../../lib/splitScreen";
import { captionPlace, clipFacts, deleteSelection, duplicateSelection, editClips, findClip, isCaptionTrack, patched, readoutTime, textScale, transformAtPlayhead, useAiLocked, useCanvasUnit, useEditor, useTextScales, type StylePatch } from "../../lib/store";
import type { Adjust, Canvas, Clip, EditCmd, Track, Transform } from "../../lib/types";
import { IconButton, PresetTile, Section, Segmented, Slider } from "../ui";
import { InspectorHeader, QUIET } from "./Header";
import { Pages, useChosen, type PageId } from "./Pages";
import { BackgroundSection } from "./BackgroundSection";
import { ChromaKeySection } from "./ChromaKeySection";
import { EnhanceSection } from "./EnhanceSection";
import { EyeContactSection } from "./EyeContactSection";
import { SoundEffectSections } from "./SoundEffectSections";
import { StabilizeSection } from "./StabilizeSection";
import { DuckingRow, MonoRow, VoiceSection, speedSlider } from "./MediaSections";
import { StyleSection } from "./TextSection";
import { PositionRow, RotateRow } from "./TransformSection";
import { useKeyLabels } from "../../lib/keys";
import { byPart, overlapping, placeIn, savedLayouts } from "../../lib/savedLayouts";
import { MyLayouts } from "./MyLayouts";
import { plural } from "../../lib/beatText";

type Found = { clip: Clip; track: Track };

/** The shared value, or mixed when the clips differ. */
function shared(values: number[]) {
  return { value: values[0] ?? 0, mixed: values.some((v) => Math.abs(v - values[0]) > 1e-4) };
}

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
      (clip) => transformEdits(clip, (t) => ({ ...t, ...patch })),
      `${coalesce}:${key}`,
    );
  const reset = () =>
    editClips(ids, (clip, track) => [
      {
        type: "updateClip",
        clipId: clip.id,
        transform: { ...DEFAULT_TRANSFORM, ...(isCaptionTrack(track) ? captionPlace(useEditor.getState().snap!.project.canvas) : {}), ...cropAndMasks(transformAtPlayhead(clip, useEditor.getState().timeUs)) },
      },
      { type: "setKeyframes", clipId: clip.id, keyframes: [] },
    ]);
  const scale = field("scale");
  const x = field("x");
  const y = field("y");
  const rotation = field("rotation");
  const opacity = field("opacity");
  return (
    <>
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
        <PositionRow x={x.value} y={y.value} mixed={{ x: x.mixed, y: y.mixed }} onChange={(axis, v) => set({ [axis]: v }, axis)} />
        <RotateRow value={rotation.value} mixed={rotation.mixed} onChange={(v) => set({ rotation: v }, "rot")} />
      </Section>
      <Section>
        <Slider label="Opacity" mixed={opacity.mixed} value={opacity.value * 100} min={0} max={100} step={1} unit="%" format={(v) => String(Math.round(v))} onChange={(v) => set({ opacity: v / 100 }, "opacity")} />
      </Section>
    </>
  );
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
    <svg aria-hidden className="absolute inset-0 m-auto max-w-[calc(100%-8px)]" width={w} height={h} viewBox={`0 0 ${w} ${h}`}>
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

/**
 * 2 to 4 videos or images side by side: each layout puts them in its cells, the clip on the highest track in the first,
 * as the timeline lists them top down; the header's button moves each to the next cell.
 */
function SplitScreenRows({ found }: { found: Found[] }) {
  const project = useEditor((s) => s.snap!.project);
  const edit = useEditor((s) => s.edit);
  const ordered = topDown(project, found.map((f) => f.clip));
  const splits = splitsFor(ordered.length);
  const placed = (split: Split) => placedIn(project, split, ordered);
  const current = splits.find((s) => placed(s));
  const chosen = current && placed(current);
  const next = chosen && rotated(chosen);
  const under = (split: Split, clips: Clip[]) => cornerUnder(project, split, clips);
  const layouts = savedLayouts.useItems();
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
      <div className={`grid gap-2 ${project.canvas.width >= project.canvas.height * (4 / 3) ? "grid-cols-2" : "grid-cols-3"}`} data-split-screen>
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
      return now.every((f) => f && clipFacts(project, f).speed) ? ids.map((clipId): EditCmd => ({ type: "updateClip", clipId, speed: speed(v) })) : null;
    }, `${coalesce}:${key}`);
  return (
    <Section title="Speed">
      <Segmented
        label="Speed presets"
        value={s.mixed ? null : (SPEED_PRESETS.find((p) => Math.abs(p - s.value) < 0.005) ?? null)}
        onChange={(p) => set(p, `speed-preset:${Date.now()}`)}
        options={SPEED_PRESETS.map((p) => ({ id: p, label: `${p}×` }))}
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

/** Several clips: the pages they all share as one clip has them, each change applied to all of them as one undo step. */
export function MultiInspector({ ids }: { ids: string[] }) {
  const { withKey } = useKeyLabels();
  const project = useEditor((s) => s.snap!.project);
  const found = ids.map((id) => findClip(project, id)).filter((f): f is Found => !!f);
  const info = found.map((f) => clipFacts(project, f));
  const all = (k: "transform" | "adjust" | "sound" | "speed" | "text") => found.length > 0 && info.every((i) => i[k]);
  const counts = new Map<string, number>();
  for (const i of info) counts.set(i.kind, (counts.get(i.kind) ?? 0) + 1);
  const detail = [...counts].map(([kind, n]) => plural(n, KIND_NOUNS[kind] ?? kind)).join(" · ");
  const clips = found.map((f) => f.clip);
  const videos = info.every((i) => i.kind === "video");
  const pages: PageId[] = [
    ...(all("text") ? (["text", "transform"] as const) : all("transform") ? (["basic"] as const) : []),
    ...(found.length >= 2 && found.length <= 4 && all("adjust") && found.every((f) => f.track.kind === "video") ? (["split"] as const) : []),
    ...(all("adjust") ? (["cutout", "fix"] as const) : []),
    ...(all("sound") ? (["audio"] as const) : []),
    ...(all("speed") ? (["speed"] as const) : []),
    ...(all("adjust") ? (["color"] as const) : []),
  ];
  const chosen = useChosen((s) => s.several);
  const page = pages.find((p) => p === chosen) ?? pages[0];
  // Scoped to this selection, so a drag is one undo step and never merges with another selection's.
  const coalesce = `multi:${ids.join(",")}`;
  const locked = useAiLocked();
  return (
    <>
      <InspectorHeader
        icon={Layers}
        title={`${found.length} clips selected`}
        detail={detail}
        actions={
          <>
            <IconButton label={withKey("Duplicate", "duplicate")} className="size-7 rounded-md" quiet onClick={duplicateSelection}>
              <Copy size={16} />
            </IconButton>
            <IconButton label={withKey("Delete", "delete")} className="size-7 rounded-md" quiet onClick={deleteSelection}>
              <Trash2 size={16} />
            </IconButton>
          </>
        }
      />
      <div data-ai-dim={locked || undefined} className="flex min-h-0 flex-1 flex-col">
        {page ? (
          <Pages pages={pages} value={page} clips={clips} onChange={(id) => useChosen.setState({ several: id })}>
            {(page === "basic" || page === "transform") && <TransformRows found={found} coalesce={coalesce} />}
            {page === "split" && <SplitScreenRows found={found} />}
            {page === "text" && <StyleRows found={found} coalesce={coalesce} />}
            {page === "cutout" && (
              <>
                <BackgroundSection clips={clips} />
                <ChromaKeySection clips={clips} />
              </>
            )}
            {page === "fix" && (
              <>
                {videos && <StabilizeSection clips={clips} />}
                <EnhanceSection clips={clips} />
                {videos && <EyeContactSection clips={clips} />}
              </>
            )}
            {page === "audio" && (
              <>
                <VolumeRow found={found} coalesce={coalesce} />
                {clips.every((c) => c.content.type !== "media" || c.content.stem !== "background") && <VoiceSection clips={clips} coalesce={coalesce} />}
                <SoundEffectSections clips={clips} coalesce={coalesce} />
              </>
            )}
            {page === "speed" && <SpeedRows found={found} coalesce={coalesce} />}
            {page === "color" && <AdjustRows found={found} coalesce={coalesce} />}
          </Pages>
        ) : (
          <p className="px-2.5 pt-3.5 text-[12px] text-muted">These clips have no settings in common.</p>
        )}
      </div>
    </>
  );
}
