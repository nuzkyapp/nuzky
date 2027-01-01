import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { create } from "zustand";
import { AudioLines, CirclePlay, Columns2, Crop, Gauge, Layers, Move, Palette, UserRound, SlidersVertical, Type, Wrench, ZoomIn, type LucideIcon } from "lucide-react";
import { isKeyed } from "../../lib/chromaKey";
import { cornersOf, isCropped } from "../../lib/crop";
import { cutoutOf } from "../../lib/cutout";
import { isEnhanced } from "../../lib/enhance";
import { masksOf, motionOf, ownTransform } from "../../lib/keyframes";
import { NO_ADJUST, sameAdjust } from "../../lib/presets";
import { equalizerOf, roomOf, voiceOf } from "../../lib/soundEffects";
import { stabilizeOf } from "../../lib/stabilize";
import { useEditor } from "../../lib/store";
import type { Canvas, Clip } from "../../lib/types";
import { SegThumb, TabPanel, tabIds, tabListKeys } from "../ui";
import { BODY } from "./Header";

export type Kind = "video" | "image" | "audio" | "text" | "caption" | "adjustment" | "shape" | "graphic";
export type PageId = "basic" | "split" | "text" | "shape" | "graphic" | "cutout" | "motion" | "animation" | "transform" | "fix" | "audio" | "effects" | "speed" | "color";

/**
 * The page last chosen for each kind of clip, and for several clips, so picking another clip keeps it. Kept outside the
 * inspector, which the AI panel replaces while it is open in its place.
 */
export const useChosen = create<Partial<Record<Kind | "several", PageId>>>(() => ({}));

const PAGES: Record<PageId, { label: string; icon: LucideIcon }> = {
  basic: { label: "Basic", icon: Move },
  split: { label: "Split", icon: Columns2 },
  text: { label: "Text", icon: Type },
  shape: { label: "Shape", icon: Crop },
  graphic: { label: "Graphic", icon: Layers },
  cutout: { label: "Cutout", icon: UserRound },
  motion: { label: "Motion", icon: ZoomIn },
  animation: { label: "Animation", icon: CirclePlay },
  transform: { label: "Transform", icon: Move },
  fix: { label: "Fix", icon: Wrench },
  audio: { label: "Audio", icon: AudioLines },
  effects: { label: "Effects", icon: SlidersVertical },
  speed: { label: "Speed", icon: Gauge },
  color: { label: "Color", icon: Palette },
};

const named = (parts: [unknown, string][]) => parts.flatMap(([on, name]) => (on ? [name] : []));

/** What is set on a clip's page by its sections' names, for the page's dot and tooltip. Places and texts always differ, so they have none. */
function setOn(clip: Clip, page: PageId, canvas: Canvas): string[] {
  const c = clip.content;
  if (page === "basic" || page === "transform") return named([[clip.keyframes.length, "Keyframes"]]);
  if (page === "animation" || page === "motion") return named([[page === "motion" && motionOf(clip, canvas), "Motion"], [clip.animIn || clip.animOut || clip.animLoop, "Animation"]]);
  if (page === "color" && (c.type === "media" || c.type === "adjustment")) return named([[c.type === "media" && c.log && c.log !== "none", "Log"], [c.lut, "LUT"], [!sameAdjust(c.adjust, NO_ADJUST), "Adjust"], [clip.effects?.length, "Effects"]]);
  if (c.type !== "media") return [];
  if (page === "shape") {
    const s = c.shape;
    return named([[isCropped(clip) || (s && (cornersOf(s.radius) !== "rectangle" || s.borderWidth > 0 || s.shadow > 0)), "Crop and shape"], [masksOf(clip.keyframes[0]?.transform ?? ownTransform(clip)).length, "Mask"]]);
  }
  if (page === "cutout") return named([[(c.background?.type ?? "none") !== "none", "Background"], [cutoutOf(clip), "Cut out object"], [isKeyed(clip), "Chroma key"]]);
  if (page === "fix") return named([[stabilizeOf(clip).type !== "none", "Stabilization"], [isEnhanced(clip), "Enhance"], [c.eyeContact, "Eye contact"]]);
  if (page === "speed") return named([[c.ramp?.length, "Ramp"], [!c.ramp?.length && c.speed !== 1 && c.speed !== 0, `${Math.round(c.speed * 100) / 100}×`], [c.reverse, "Backwards"]]);
  if (page === "effects") {
    const band = equalizerOf(clip);
    return named([[voiceOf(clip).kind !== "none", "Voice changer"], [band.bassDb || band.midDb || band.trebleDb, "Equalizer"], [roomOf(clip).kind !== "none", "Echo and rooms"]]);
  }
  if (page === "audio") return named([[c.volume !== 1, "Volume"], [c.fadeInUs || c.fadeOutUs, "Fade"], [c.duckDb, "Lower under speech"], [c.mono && c.mono !== "off", "Mono"], [c.cleanVoice || c.dereverb || c.normalize || c.leveler, "Voice"]]);
  return [];
}

/** The least height of an item whose icon and label stand clear of the next one; in less both draw closer. */
const ROOMY = 46;
/** The least height of an item that still fits its label; in less, as with the timeline dragged up, the rail narrows to its icons and tooltips name them. */
const LABELLED = 38;

/** The pages as a rail of icons over labels, as the library's: ↑/↓ move along it and show the page. */
function PageRail<T extends PageId>({ pages, value, clips, onChange }: { pages: T[]; value: T; clips: Clip[]; onChange: (id: T) => void }) {
  const list = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState<"roomy" | "tight" | "bare">("roomy");
  const bare = room === "bare";
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const count = pages.length;
  useLayoutEffect(() => {
    const el = list.current!;
    const measure = () => setRoom(el.clientHeight < count * LABELLED ? "bare" : el.clientHeight < count * ROOMY ? "tight" : "roomy");
    measure();
    const resized = new ResizeObserver(measure);
    resized.observe(el);
    return () => resized.disconnect();
  }, [count]);
  return (
    <div
      ref={list}
      role="tablist"
      aria-label="Clip settings"
      aria-orientation="vertical"
      onKeyDown={tabListKeys(pages, value, onChange, { vertical: true })}
      className={`no-scrollbar relative flex shrink-0 ${bare ? "w-10" : pages.some((p) => p === "transform") ? "w-16" : "w-[58px]"} flex-col items-center gap-0.5 overflow-x-hidden overflow-y-auto border-l border-white/[.07] px-[2px] pt-2.5 pb-2`}
    >
      <SegThumb value={value} className="rounded-[10px] bg-white/[.12]" />
      {pages.map((id) => {
        const { label, icon: Icon } = PAGES[id];
        const on = id === value;
        // A video has its sound effects on Audio.
        const shown: PageId[] = id === "audio" && !pages.some((p) => p === "effects") ? [id, "effects"] : [id];
        const set = [...new Set(clips.flatMap((c) => shown.flatMap((p) => setOn(c, p, canvas))))].join(", ");
        return (
          <button
            key={id}
            type="button"
            role="tab"
            id={tabIds("clip", id).tab}
            data-tab={id}
            data-seg={id}
            aria-selected={on}
            aria-label={set ? `${label}, set: ${set}` : label}
            aria-controls={on ? tabIds("clip", id).panel : undefined}
            tabIndex={on ? 0 : -1}
            title={set ? `${label}: ${set}` : bare ? label : undefined}
            onClick={() => onChange(id)}
            className={`group relative flex min-h-7 w-full flex-[0_1_47px] flex-col items-center justify-center ${room === "tight" ? "gap-px" : "gap-1"} rounded-[10px] text-[11px] leading-[13px] font-medium tracking-[-0.045em] whitespace-nowrap transition-colors duration-[120ms] ease-out ${on ? "text-fg" : "text-muted hover:text-fg"}`}
          >
            <span className="relative">
              <Icon size={room === "tight" ? 16 : 18} className={`transition-colors duration-[120ms] ease-out ${on ? "text-white" : "text-fg/80 group-hover:text-fg"}`} />
              {set && <span aria-hidden className="absolute -top-0.5 -right-2 size-[5px] rounded-full bg-accent" />}
            </span>
            {!bare && <span>{label}</span>}
          </button>
        );
      })}
    </div>
  );
}

/** The page chosen of `pages` beside the rail that chooses it, which Tab leaves for the page; a clip with one page shows it without the rail. */
export function Pages<T extends PageId>({ pages, value, clips, onChange, children }: { pages: T[]; value: T; clips: Clip[]; onChange: (id: T) => void; children: ReactNode }) {
  if (pages.length < 2) return <div className={`${BODY} min-w-0`}>{children}</div>;
  return (
    <div className="mt-2.5 flex min-h-0 flex-1 flex-row-reverse border-t border-white/[.07]">
      <PageRail pages={pages} value={value} clips={clips} onChange={onChange} />
      <TabPanel key={value} group="clip" id={value} className={`${BODY} min-w-0`}>
        {children}
      </TabPanel>
    </div>
  );
}
