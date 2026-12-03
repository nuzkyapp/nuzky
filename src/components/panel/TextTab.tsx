import { useEffect, useMemo, useState } from "react";
import { TEXT_GROUPS, canvasUnit, scaleStyle } from "../../lib/presets";
import { addSticker, loadCatalog, loadThumbs, thumbKey, useStickers, type TextTab as Tab } from "../../lib/stickers";
import { api } from "../../lib/api";
import { SHAPES, aShape } from "../../lib/shapes";
import { addShape, aiLocked, endPreview, enqueue, previewHandlers, showPastEntry, useEditor } from "../../lib/store";
import { ADDED_CLIP, SAMPLE_CLIP, hasPicture, reducedMotion, usePausedPlayhead, type TileSource } from "../../lib/tiles";
import type { EditCmd, Project, ShapeKind, Snapshot, StickerItem, TextPreset } from "../../lib/types";
import { PictureGrid, TabBar, TabPanel, TilePicture, gridKeys, lockedProps, useLockReason } from "../ui";
import { EmojiPicker } from "./EmojiPicker";

const TABS: { id: Tab; label: string }[] = [
  { id: "text", label: "Text" },
  { id: "stickers", label: "Stickers" },
  { id: "emoji", label: "Emoji" },
  { id: "shapes", label: "Shapes" },
];

/** Sticker tiles are about 72 px; twice that keeps them sharp on a HiDPI screen. */
const STICKER_PX = 144;

/** The edit a text style's tile makes: its text at `startUs`, the playhead unless given, centred. */
function addCmds(p: TextPreset, project: Project, startUs = useEditor.getState().timeUs): EditCmd {
  return { type: "addText", startUs, text: p.text, style: scaleStyle(p.style, canvasUnit(project.canvas)) };
}

/** How long a new text is, as `TEXT_DURATION_US` in the engine. */
const TEXT_US = 3_000_000;

/**
 * What a style's tile shows: its text added at the playhead with its animations, as a click leaves the project, past
 * its entry as the click shows it, and playing from its start when pointed at; over the sample video while the project
 * has no picture to put it on.
 */
function useStyleSource() {
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const project = useEditor((s) => s.snap?.project);
  const sample = useMemo(() => !!project && !hasPicture(project), [project]);
  const playhead = usePausedPlayhead();
  const startUs = sample ? 0 : playhead;
  return (p: TextPreset): TileSource => ({
    key: `text ${epoch} ${revision} ${sample ? SAMPLE_CLIP : startUs} ${p.name}`,
    scene: () => {
      const animations: EditCmd[] = [
        { type: "setAnimation", clipId: ADDED_CLIP, slot: "in", animation: p.animIn ?? null },
        { type: "setAnimation", clipId: ADDED_CLIP, slot: "out", animation: p.animOut ?? null },
      ];
      const cmds = [addCmds(p, useEditor.getState().snap!.project, startUs), ...(p.animIn || p.animOut ? animations : [])];
      const shown = { cmds, atUs: startUs + (p.animIn?.durationUs ?? 0), fromUs: startUs, untilUs: startUs + TEXT_US };
      return sample ? { type: "sample", ...shown } : { type: "edits", ...shown };
    },
  });
}

/** A style's tile: its picture, playing while pointed at or focused, with its name under it. */
function StyleTile({ preset: p, source }: { preset: TextPreset; source: TileSource }) {
  const lock = useLockReason();
  const [playing, setPlaying] = useState(false);
  const shown = previewHandlers(lock ? null : (project: Project) => addCmds(p, project));
  const play = (on: boolean) => setPlaying(on && !reducedMotion.matches);
  return (
    <button
      type="button"
      title={lock ?? `Add "${p.name}" text at the playhead`}
      data-text-preset={p.name}
      onClick={() => void addStyled(p)}
      {...shown}
      onPointerEnter={() => {
        play(true);
        shown.onPointerEnter?.();
      }}
      onPointerLeave={() => {
        play(false);
        shown.onPointerLeave();
      }}
      onFocus={(e) => {
        if (e.currentTarget.matches(":focus-visible")) play(true);
        shown.onFocus?.();
      }}
      onBlur={() => {
        play(false);
        shown.onBlur();
      }}
      {...lockedProps(lock)}
      className="group flex min-w-0 flex-col gap-1.5 text-left aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
    >
      <span className="relative block w-full overflow-hidden rounded-[10px] border border-white/[.08] bg-bg transition-colors duration-[120ms] ease-out group-hover:border-white/30 group-aria-disabled:group-hover:border-white/[.08]">
        <TilePicture source={source} playing={playing && !lock} />
      </span>
      <span className="truncate text-[11px] text-muted">{p.name}</span>
    </button>
  );
}

let adds = 0;

/**
 * Adds the style's text and gives it the style's animations as one undo step, in one place in the edit queue, so a
 * second quick click never lands between the two. Each click has its own key, so two adds stay two steps.
 */
async function addStyled(p: TextPreset) {
  if (aiLocked()) return;
  const key = `text-style:${++adds}`;
  let added: Snapshot | null = null;
  const snap = await enqueue(async (epoch) => {
    const project = useEditor.getState().snap?.project;
    if (!project) return null;
    added = await api.applyEdits([addCmds(p, project)], key, epoch);
    const clipId = added.select[0];
    if (!clipId || (!p.animIn && !p.animOut)) return added;
    // Selects the new text now, as the animations' snapshot selects nothing.
    useEditor.getState().setSnap(added);
    return api.applyEdits(
      [
        { type: "setAnimation", clipId, slot: "in", animation: p.animIn ?? null },
        { type: "setAnimation", clipId, slot: "out", animation: p.animOut ?? null },
      ],
      key,
      epoch,
    );
  });
  const id = (added as Snapshot | null)?.select[0];
  const clip = snap?.project.tracks.flatMap((t) => t.clips).find((c) => c.id === id);
  if (clip) showPastEntry(clip.startUs, p.animIn);
}

function TextStyles() {
  const source = useStyleSource();
  useEffect(() => endPreview, []);
  return (
    <div onKeyDown={gridKeys("[data-text-preset]")} className="scroll-shown flex flex-col gap-4 overflow-y-auto px-3.5 pt-1 pb-6">
      {TEXT_GROUPS.map((g) => (
        <section key={g.name} aria-label={g.name} className="flex flex-col gap-2">
          <h3 className="text-[13px] font-semibold text-fg">{g.name}</h3>
          <PictureGrid>
            {g.presets.map((p) => (
              <StyleTile key={p.name} preset={p} source={source(p)} />
            ))}
          </PictureGrid>
        </section>
      ))}
    </div>
  );
}

function StickerTile({ item, first }: { item: StickerItem; first: boolean }) {
  const url = useStickers((s) => s.thumbs[thumbKey(item.key, STICKER_PX)]);
  const adding = useStickers((s) => s.adding.includes(item.key));
  const lock = useLockReason();
  return (
    <button
      type="button"
      data-sticker={item.key}
      tabIndex={first ? 0 : -1}
      aria-label={`Add ${item.name}`}
      title={`Add ${item.name} at the playhead`}
      onClick={() => addSticker(item.key)}
      {...lockedProps(lock)}
      aria-busy={adding}
      className="flex aspect-square min-w-0 items-center justify-center rounded-[10px] border border-white/[.08] bg-white/[.06] transition-colors duration-[120ms] ease-out hover:border-white/30 aria-busy:cursor-progress aria-busy:opacity-60 aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:border-white/[.08]"
    >
      {url && <img src={url} alt="" draggable={false} className="max-h-[62%] max-w-[72%]" />}
    </button>
  );
}

function Stickers() {
  const group = useStickers((s) => s.catalog?.groups.find((g) => g.items.every((i) => i.emoji === null)));
  useEffect(() => {
    loadCatalog();
  }, []);
  useEffect(() => {
    if (group) loadThumbs(group.items.map((i) => i.key), STICKER_PX);
  }, [group]);
  return (
    <div onKeyDown={gridKeys("[data-sticker]")} className="grid grid-cols-[repeat(auto-fill,minmax(72px,1fr))] content-start gap-2 overflow-y-auto px-3.5 pt-1 pb-3.5">
      {group?.items.map((item, i) => (
        <StickerTile key={item.key} item={item} first={i === 0} />
      ))}
    </div>
  );
}

/** Each shape as a new one looks: the red of a new shape, outlined, in a 100 × 64 box. */
function ShapeDrawing({ kind }: { kind: ShapeKind }) {
  const line = { stroke: SHAPE_COLOR, strokeWidth: 4, fill: "none", strokeLinecap: "round" as const };
  return (
    <svg viewBox="0 0 100 64" className="w-[72%]" aria-hidden>
      {kind === "rectangle" && <rect x={14} y={12} width={72} height={40} {...line} strokeLinecap="butt" />}
      {kind === "roundedRectangle" && <rect x={14} y={12} width={72} height={40} rx={10} {...line} />}
      {kind === "ellipse" && <ellipse cx={50} cy={32} rx={34} ry={22} {...line} />}
      {kind === "arrow" && (
        <>
          <line x1={14} y1={32} x2={74} y2={32} {...line} />
          <path d="M70 22 L86 32 L70 42 Z" fill={SHAPE_COLOR} />
        </>
      )}
      {kind === "line" && <line x1={16} y1={32} x2={84} y2={32} {...line} />}
    </svg>
  );
}

/** The engine's `SHAPE_COLOR`, which a new shape is drawn in. */
const SHAPE_COLOR = "#ff453a";

function Shapes() {
  const lock = useLockReason();
  return (
    <div onKeyDown={gridKeys("[data-shape]")} className="grid grid-cols-[repeat(auto-fill,minmax(72px,1fr))] content-start gap-2 overflow-y-auto px-3.5 pt-1 pb-3.5">
      {SHAPES.map((s, i) => (
        <button
          key={s.kind}
          type="button"
          data-shape={s.kind}
          tabIndex={i === 0 ? 0 : -1}
          aria-label={`Add ${aShape(s.kind)}`}
          title={`Add ${aShape(s.kind)} at the playhead`}
          onClick={() => void addShape(s.kind)}
          {...lockedProps(lock)}
          className="flex aspect-square min-w-0 items-center justify-center rounded-[10px] border border-white/[.08] bg-white/[.06] transition-colors duration-[120ms] ease-out hover:border-white/30 aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:border-white/[.08]"
        >
          <ShapeDrawing kind={s.kind} />
        </button>
      ))}
    </div>
  );
}

export function TextTab() {
  const tab = useStickers((s) => s.tab);
  return (
    <div className="flex min-h-0 flex-1 flex-col pt-3">
      <TabBar group="text" label="Text" tabs={TABS} value={tab} onChange={(id) => useStickers.setState({ tab: id })} className="mx-3.5 mb-1" />
      <TabPanel group="text" id={tab} className="flex min-h-0 flex-1 flex-col pt-1.5">
        {tab === "text" && <TextStyles />}
        {tab === "stickers" && <Stickers />}
        {tab === "emoji" && <EmojiPicker />}
        {tab === "shapes" && <Shapes />}
      </TabPanel>
    </div>
  );
}
