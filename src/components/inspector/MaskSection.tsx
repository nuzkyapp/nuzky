import { flipTransform, flipsOf } from "../../lib/flip";
import { useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { ChevronDown, GripVertical, Minus, Plus, X } from "lucide-react";
import { followPointer } from "../../lib/drag";
import { MASK_SHAPES, hasHeight, hasWidth, isSubtracted, maskInvert, maskMode, maskName, maskSides, maskValues, moveMask, removeMask, tooManyMasks } from "../../lib/mask";
import { addShape, changeShape, chooseMask, releaseMask, useChosenMask, useHeldMask, useMaskSection, useMaskUi } from "../../lib/maskUi";
import { masksOf } from "../../lib/keyframes";
import { editClip, readoutTime, setClipTransform, transformAtPlayhead, useEditor } from "../../lib/store";
import type { Asset, Clip, Mask } from "../../lib/types";
import { MaskGlyph } from "../MaskGlyph";
import { Button, Checkbox, IconButton, Menu, PresetTile, Section, Segmented, Slider, gridKeys, lockedProps, useLockReason } from "../ui";
import { summaryOf, useFold } from "./folds";
import { QUIET } from "./Header";

type Value = "x" | "y" | "width" | "height" | "rotation" | "feather";

const ROW = 32;
const pct = (v: number) => String(Math.round(v));
const shapeKeys = gridKeys("button");

const said = (masks: Mask[]) =>
  masks.length > 1
    ? summaryOf([`${masks.length} masks`])
    : summaryOf(masks.flatMap((m) => [maskName(m.kind).toLowerCase(), ...(isSubtracted(m) ? ["subtracted"] : []), ...(m.feather > 0 ? [`feather ${pct(m.feather * 100)} %`] : []), ...(m.invert ? ["inverted"] : [])]));

/** The clip's masks from the first to the last, each a row to choose, move and remove it. */
function MaskList({ clip, masks, chosen }: { clip: Clip; masks: Mask[]; chosen: number }) {
  const lock = useLockReason();
  const held = useHeldMask(clip.id, masks.length);
  const ref = useRef<HTMLUListElement>(null);
  const [drag, setDrag] = useState<{ from: number; to: number } | null>(null);
  const move = (from: number, to: number) => {
    if (to === from || to < 0 || to >= masks.length) return;
    void editClip(clip.id, (c) => moveMask(c, from, to));
    chooseMask(clip.id, to);
  };
  const startDrag = (from: number) => (e: React.PointerEvent) => {
    if (e.button !== 0 || lock) return;
    const top = ref.current!.getBoundingClientRect().top;
    let to = from;
    followPointer({
      move: (ev) => {
        to = Math.max(0, Math.min(masks.length - 1, Math.floor((ev.clientY - top) / ROW)));
        setDrag({ from, to });
      },
      up: () => {
        setDrag(null);
        move(from, to);
      },
      cancel: () => setDrag(null),
    });
  };
  const onGripKey = (from: number) => (e: KeyboardEvent<HTMLButtonElement>) => {
    const to = from + ({ ArrowUp: -1, ArrowDown: 1 }[e.key] ?? 0);
    if (to === from || lock) return;
    e.preventDefault();
    e.stopPropagation();
    if (to < 0 || to >= masks.length) return;
    move(from, to);
    ref.current?.querySelectorAll<HTMLElement>("[data-mask-grip]")[to]?.focus();
  };
  const remove = (index: number) => {
    void editClip(clip.id, (c) => removeMask(c, index));
    if (index < chosen) chooseMask(clip.id, chosen - 1);
  };
  return (
    <ul ref={ref} aria-label="Masks" className="relative -mx-1.5 flex flex-col">
      {masks.map((mask, i) => {
        const name = maskName(mask.kind);
        const on = i === chosen;
        return (
          <li
            key={i}
            data-mask-row={mask.kind}
            className={`flex h-8 items-center gap-0.5 rounded-[7px] pr-1 ${drag?.from === i ? "opacity-50" : ""} ${on ? (held === i ? "bg-accent/[.18] shadow-[inset_0_0_0_1px_rgb(41_151_255/.5)]" : "bg-white/[.08]") : "hover:bg-white/[.05]"}`}
          >
            {masks.length > 1 && (
              <button
                type="button"
                data-mask-grip
                aria-label={`Move ${name}, mask ${i + 1} of ${masks.length}`}
                title={lock ?? "Drag, or press ↑ or ↓, to change the order. Masks apply from the top down"}
                {...lockedProps(lock)}
                onPointerDown={startDrag(i)}
                onKeyDown={onGripKey(i)}
                className="flex h-8 w-6 shrink-0 cursor-grab touch-none items-center justify-center rounded-md text-muted hover:text-fg aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
              >
                <GripVertical size={14} />
              </button>
            )}
            <button
              type="button"
              aria-pressed={on}
              title={held === i ? "Give the preview's handles back to the clip (Esc)" : "Show its settings and its handles in the preview"}
              onClick={() => (held === i ? releaseMask() : chooseMask(clip.id, i))}
              className={`flex h-8 min-w-0 flex-1 items-center gap-2 rounded-md text-left text-[12px] ${masks.length > 1 ? "pl-0.5" : "pl-2"} ${on ? "text-fg" : "text-fg/80"}`}
            >
              <span className="flex w-3 shrink-0 justify-center text-muted">{isSubtracted(mask) ? <Minus size={12} strokeWidth={3} /> : i > 0 && <Plus size={12} strokeWidth={3} />}</span>
              <MaskGlyph kind={mask.kind} size={16} outside={isSubtracted(mask) !== !!mask.invert} />
              <span className="truncate font-medium">{name}</span>
              {(isSubtracted(mask) || mask.invert) && <span className="truncate text-[11px] text-muted">{[isSubtracted(mask) && "Subtract", mask.invert && "Inverted"].filter(Boolean).join(" · ")}</span>}
            </button>
            <IconButton label={`Remove ${name}`} className={QUIET} onClick={() => remove(i)}>
              <X size={14} />
            </IconButton>
          </li>
        );
      })}
      {drag && drag.from !== drag.to && <li aria-hidden className="pointer-events-none absolute inset-x-1 h-0.5 rounded-full bg-accent" style={{ top: (drag.to > drag.from ? drag.to + 1 : drag.to) * ROW - 1 }} />}
    </ul>
  );
}

/**
 * Masks (videos and images): shapes that show only part of the picture, applied from the first to the last, each adding
 * to what shows or taking away from it. While the section is open the preview's handles are the chosen mask's. Width and
 * height read in shares of the picture's shorter side, so equal values are round or square; the project keeps them in
 * shares of its width and height.
 */
export function MaskSection({ clip, asset }: { clip: Clip; asset: Asset }) {
  const flips = flipsOf(clip);
  const shown = useEditor((s) => JSON.stringify(masksOf(flipTransform(transformAtPlayhead(clip, readoutTime(s)), flips))));
  const masks = useMemo(() => JSON.parse(shown) as Mask[], [shown]);
  const drawing = useMaskUi((s) => (s.drawing?.clipId === clip.id ? s.drawing : null));
  const picked = useChosenMask(clip.id, masks.length);
  const chosen = drawing?.index === null ? -1 : picked;
  const mask = masks[chosen] as Mask | undefined;
  const fold = useFold("mask", said(masks), masks.length > 0);
  useMaskSection(clip.id, fold.open);
  const [menu, setMenu] = useState<{ x: number; y: number; keyboard: boolean; change: boolean } | null>(null);
  const full = tooManyMasks(masks.length);
  const side = maskSides(asset);

  const showMenu = (e: MouseEvent<HTMLButtonElement>, change = false) => {
    const r = e.currentTarget.getBoundingClientRect();
    setMenu({ x: r.right, y: r.bottom + 4, keyboard: e.detail === 0, change });
  };
  const set = (key: Value, value: number) => setClipTransform(clip.id, (t) => maskValues(t, chosen, { [key]: value }, flips), `${clip.id}:mask:${chosen}:${key}`);

  return (
    <Section
      title="Mask"
      fold={fold}
      actions={
        masks.length > 0 && (
          <Button
            variant="ghost"
            aria-label={full ? `Add mask: ${full}` : "Add mask"}
            disabled={!!full}
            disabledReason={full ? `Add mask: ${full}` : undefined}
            className="h-6 gap-1 px-1.5 text-[12px] text-accent! hover:text-accent!"
            onClick={(e) => showMenu(e)}
          >
            <Plus size={13} /> Add mask
          </Button>
        )
      }
    >
      {masks.length > 0 && <MaskList clip={clip} masks={masks} chosen={chosen} />}
      {masks.length === 0 && (
        <div role="group" aria-label="Mask shape" className="grid grid-cols-4 gap-2" onKeyDown={shapeKeys}>
          {MASK_SHAPES.map(({ kind, label, title }) => (
            <PresetTile key={kind} short label={label} title={title} mark={kind} selected={!!drawing && kind === "path"} onClick={() => addShape(clip.id, kind, asset)}>
              <span className="absolute inset-0 flex items-center justify-center text-fg">
                <MaskGlyph kind={kind} size={20} />
              </span>
            </PresetTile>
          ))}
        </div>
      )}
      {mask && (
        <div role="group" aria-label={`${maskName(mask.kind)} settings`} className="mt-2 flex flex-col gap-2">
          <Segmented
            label="What the mask does"
            value={mask.mode ?? "add"}
            onChange={(mode) => void editClip(clip.id, (c) => maskMode(c, chosen, mode))}
            options={[
              { id: "add", label: "Add", title: "Show what is inside it, with what the masks above it show" },
              { id: "subtract", label: "Subtract", title: chosen === 0 ? "Show the whole picture but what is inside it" : "Take what is inside it out of what the masks above it show" },
            ]}
          />
          <div className="flex min-h-7 items-center gap-2">
            <span className="w-20 shrink-0 text-[12px] text-muted">Shape</span>
            <Button variant="plain" aria-haspopup="menu" aria-label={`Shape: ${maskName(mask.kind)}`} data-mask-shape className="h-7 flex-1 justify-start gap-2 px-2 text-[12px]" onClick={(e) => showMenu(e, true)}>
              <MaskGlyph kind={mask.kind} size={16} />
              <span className="flex-1 text-left">{maskName(mask.kind)}</span>
              <ChevronDown size={14} className="text-muted" />
            </Button>
          </div>
          {clip.keyframes.length > 0 && <p className="text-[12px] text-muted">The mask follows the transform keyframes</p>}
          <Slider label="Position X" name="Mask position X" neutral={0} value={mask.x * 100} min={-100} max={100} step={0.5} unit="%" format={(v) => v.toFixed(1)} onChange={(v) => set("x", v / 100)} />
          <Slider label="Position Y" name="Mask position Y" neutral={0} value={mask.y * 100} min={-100} max={100} step={0.5} unit="%" format={(v) => v.toFixed(1)} onChange={(v) => set("y", v / 100)} />
          {hasWidth(mask.kind) && <Slider label="Width" name="Mask width" value={mask.width * side.width * 100} min={1} max={400} step={1} unit="%" format={pct} onChange={(v) => set("width", v / 100 / side.width)} />}
          {hasHeight(mask.kind) && (
            <Slider label={hasWidth(mask.kind) ? "Height" : "Thickness"} name={hasWidth(mask.kind) ? "Mask height" : "Mask thickness"} value={mask.height * side.height * 100} min={1} max={400} step={1} unit="%" format={pct} onChange={(v) => set("height", v / 100 / side.height)} />
          )}
          <Slider label="Rotation" name="Mask rotation" neutral={0} value={mask.rotation} min={-180} max={180} step={1} unit="°" format={pct} onChange={(v) => set("rotation", v)} />
          <Slider label="Feather" name="Mask feather" neutral={0} value={mask.feather * 100} min={0} max={100} step={1} unit="%" format={pct} onChange={(v) => set("feather", v / 100)} />
          <Checkbox toggle label="Invert" checked={!!mask.invert} title="Swap the inside of the shape and the outside" onChange={(invert) => void editClip(clip.id, (c) => maskInvert(c, chosen, invert))} />
        </div>
      )}
      {menu && (
        <Menu
          items={MASK_SHAPES.map(({ kind, label }) => ({
            label: menu.change && kind === "path" && mask?.kind === "path" ? "Draw again" : label,
            icon: <MaskGlyph kind={kind} size={16} />,
            ...(menu.change ? { checked: mask?.kind === kind } : {}),
            run: () => (menu.change ? (kind !== mask?.kind || kind === "path") && changeShape(clip.id, chosen, kind) : addShape(clip.id, kind, asset)),
          }))}
          at={{ x: menu.x, y: menu.y, align: "end" }}
          label={menu.change ? "Shape" : "Add mask"}
          keyboard={menu.keyboard}
          minWidth={160}
          onClose={() => setMenu(null)}
        />
      )}
    </Section>
  );
}
