import { Fragment } from "react";
import Image from "next/image";
import {
  AlertTriangle,
  Aperture,
  ArrowUpFromLine,
  AudioLines,
  Blend,
  Captions,
  Check,
  ChevronDown,
  ChevronRight,
  ChevronsLeftRight,
  CircleSlash,
  Clapperboard,
  Copy,
  Crosshair,
  Diamond,
  Eye,
  Film,
  Folder,
  History,
  ImagePlus,
  Layers,
  Layers2,
  LayoutGrid,
  Link2,
  ListVideo,
  LockOpen,
  Magnet,
  Maximize2,
  MessageSquareHeart,
  Mic,
  MonitorDot,
  Music2,
  Palette,
  PanelLeftClose,
  PanelRightClose,
  Play,
  Plus,
  Puzzle,
  QrCode,
  Redo2,
  Repeat,
  RotateCcw,
  RotateCw,
  ScanFace,
  Scissors,
  ScrollText,
  Settings,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
  Snowflake,
  Sparkles,
  SquareDashed,
  SquarePlus,
  SquareSplitHorizontal,
  Trash,
  TrianglesCenterlineDashedHorizontal,
  TrianglesCenterlineDashedVertical,
  Type,
  Undo2,
  UnfoldHorizontal,
  Volume2,
  WandSparkles,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { fitSizes, viewSizes } from "@/lib/fit";

// The Nuzky editor as it looks in a 1440 × 900 window on macOS, drawn with the app's own sizes, tokens and materials
// (src/index.css, src/components) and shown at 5/6, so it takes MOCK_W × MOCK_H on the page. Every position the tour
// gives (Showcase.tsx) is in that page space. `focus` is the tour tab: Edit and Captions show the editor, Reels and
// Cover those modes of it, and Export the editor under its dialog (Showcase.tsx). `framed` says a phone shows one part
// of the editor enlarged (Fit's `view`), so its images load for that size.

export type EditorFocus = "edit" | "captions" | "reels" | "cover" | "export";

export const MOCK_W = 1200;
export const MOCK_H = 750;
const SCALE = MOCK_W / 1440;

type Sizes = (w: number) => string;

// The window: a 60 px top bar, then the panes 6 px apart and 8 px from its edges, with the timeline as tall as someone
// dragged it to show every track.
const TOP_H = 60;
const TIMELINE_H = 303;
const RAIL_W = 64;
const LIBRARY_W = 317;
const INSPECTOR_W = 324;

// The timeline fits the whole video: 42.27 px per second, from 7 px after the 146 px track headers.
const PX = 42.27;
const HEADER_W = 146;
const LANE_X = 7;
const PLAYHEAD = 10.86;
const COVER_AT = 8.2;

const clips = [
  { name: "IMG_2041.MOV", start: 0, length: 6.8, image: "tile-1" },
  { name: "IMG_2044.MOV", start: 6.8, length: 8.7, image: "reel-hike" },
  { name: "IMG_2047.MOV", start: 15.5, length: 6.2, image: "tile-3" },
  { name: "IMG_2052.MOV", start: 21.7, length: 6.9, image: "tile-4" },
];
const LENGTH = 28.6;

// The caption line under the playhead is the one the preview shows.
const captionLine = [
  [0.2, 3.4, "first light"],
  [3.6, 6.6, "on the ridge"],
  [9.4, 12.6, "we made it"],
  [12.8, 16.2, "to the top"],
  [17, 19.8, "worth it"],
  [21.4, 25.4, "see you up there"],
] as const;

const media = [
  ["tile-1", "2:05", "IMG_2041.MOV"],
  ["reel-hike", "48.0 s", "IMG_2044.MOV"],
  ["tile-3", "1:08", "IMG_2047.MOV"],
  ["tile-4", "21.0 s", "IMG_2052.MOV"],
  ["tile-6", "45.0 s", "IMG_2058.MOV"],
  ["tile-8", "Image", "coffee.jpg"],
] as const;

const x = (s: number) => Math.round(s * PX);
const timecode = (s: number) => `00:${String(Math.floor(s)).padStart(2, "0")}`;

// Bars every 3 px from the clip's start, as Waveform.tsx draws them; quiet sound is a 1 px floor.
const wave = (n: number, seed: number, peak: number) =>
  Array.from({ length: n }, (_, k) => Math.max(1, Math.round(peak * Math.abs(Math.sin((k + seed * 13) * 0.37) * Math.cos((k + seed * 7) * 0.11)))));

// A pane's scrolling content keeps its 6 px thumb in view (scroll-shown in the app), in a 10 px scrollbar.
function Scrolled({ thumb, className = "", children }: { thumb: [number, number]; className?: string; children: React.ReactNode }) {
  return (
    <div className={`relative min-h-0 flex-1 overflow-hidden pr-2.5 ${className}`}>
      {children}
      <span className="absolute right-0.5 w-1.5 rounded-full bg-white/[0.14]" style={{ top: thumb[0], height: thumb[1] }} />
    </div>
  );
}

function Icon({ i: I, size = 16, className = "" }: { i: typeof Film; size?: number; className?: string }) {
  return <I size={size} strokeWidth={2} className={`shrink-0 ${className}`} />;
}

function IconBtn({ i, size = 16, className = "size-8 text-muted", off = false }: { i: typeof Film; size?: number; className?: string; off?: boolean }) {
  return (
    <span className={`flex shrink-0 items-center justify-center rounded-full ${off ? "opacity-40" : ""} ${className}`}>
      <Icon i={i} size={size} />
    </span>
  );
}

// A segmented control splits evenly; a tab bar (`tabs`) sizes each tab to its label. `small` is the one in a property row.
function Seg({ items, on, className = "", icons, tabs = false, small = false }: { items: string[]; on: number; className?: string; icons?: (typeof Film | null)[]; tabs?: boolean; small?: boolean }) {
  return (
    <div className={`app-seg flex gap-0.5 p-0.5 ${small ? "rounded-lg" : "rounded-[9px]"} ${className}`}>
      {items.map((t, i) => (
        <span
          key={t}
          className={`flex min-w-0 items-center justify-center gap-1.5 whitespace-nowrap ${tabs ? "h-[30px] flex-auto px-1 text-[13px]" : `flex-1 px-2 text-[12px] ${small ? "h-6" : "h-7"}`} ${small ? "rounded-md" : "rounded-[7px]"} ${i === on ? "app-seg-on font-semibold text-fg" : "font-medium text-muted"}`}
        >
          {icons?.[i] && <Icon i={icons[i]!} size={14} />}
          {t}
        </span>
      ))}
    </div>
  );
}

// ---- Top bar ------------------------------------------------------------------------------------------------

const PILL = "flex h-[34px] shrink-0 items-center justify-center gap-[7px] rounded-full text-[13px]";
const PILL_EDGE = "bg-white/[0.075] shadow-[inset_0_1px_0_rgb(255_255_255/0.05),inset_0_0_0_1px_rgb(255_255_255/0.09)]";
const TOP_ICON = "size-[34px] text-muted";

const modes = ["Video", "Reels", "Cover"];

function TopBar({ focus }: { focus: EditorFocus }) {
  const cover = focus === "cover";
  const reels = focus === "reels";
  const mode = cover ? 2 : reels ? 1 : 0;
  return (
    <div className="relative grid shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-x-5 px-2" style={{ height: TOP_H }}>
      {/* macOS puts its window buttons in the bar. */}
      <div className="absolute left-[20px] top-1/2 flex -translate-y-1/2 gap-2">
        {["#ff5f57", "#febc2e", "#28c840"].map((c) => (
          <span key={c} className="size-3 rounded-full shadow-[inset_0_0_0_0.5px_rgb(0_0_0/0.25)]" style={{ background: c }} />
        ))}
      </div>
      <div className="flex items-center gap-1.5 pl-[84px]">
        <span className={`${PILL} ${PILL_EDGE} w-[98px] font-medium`}>
          <Icon i={LayoutGrid} size={15} />
          Projects
        </span>
        <span className="flex items-center gap-1">
          <IconBtn i={MessageSquareHeart} size={17} className={TOP_ICON} />
          <IconBtn i={QrCode} className={TOP_ICON} />
        </span>
      </div>
      <div className="flex items-center gap-2 whitespace-nowrap">
        {cover ? (
          <span className="text-[13px]">
            <span className="font-semibold">Cover</span> <span className="text-muted">· Morning run</span>
          </span>
        ) : (
          <span className="px-1.5 text-[13px] font-semibold">{reels ? "Summit vlog" : "Morning run"}</span>
        )}
        <span className="flex items-center gap-1.5 text-[12px] text-muted">
          <span className="size-1.5 rounded-full bg-ok" />
          Saved
        </span>
      </div>
      <div className="flex items-center justify-end gap-2">
        <span className={`${PILL} w-[94px] font-medium text-fg/[0.87] shadow-[inset_0_0_0_1px_rgb(255_255_255/0.08)]`}>
          <Icon i={Sparkles} className="text-muted" />
          Ask AI
        </span>
        <span className="flex items-center">
          {(cover || reels) && (
            <>
              <IconBtn i={Undo2} className={TOP_ICON} />
              <IconBtn i={Redo2} off className={TOP_ICON} />
            </>
          )}
          <IconBtn i={History} className={TOP_ICON} />
          <IconBtn i={Settings} className={TOP_ICON} />
        </span>
        {!cover && !reels && (
          <span className={`${PILL} ${PILL_EDGE} px-3.5 font-medium`}>
            FHD 30
            <Icon i={ChevronDown} size={13} className="text-muted" />
          </span>
        )}
        <span className="flex h-[34px] items-center gap-0.5 rounded-full bg-white/[0.043] p-0.5 shadow-[inset_0_0_0_1px_rgb(255_255_255/0.07)]">
          {modes.map((m, i) => (
            // Only a recording of 3 minutes or more has reels to choose.
            <span key={m} className={`flex h-[30px] items-center rounded-full px-3.5 text-[13px] ${i === mode ? "bg-white/15 font-semibold text-fg" : `font-medium text-muted ${i === 1 ? "opacity-40" : ""}`}`}>
              {m}
            </span>
          ))}
        </span>
        <span className={`${PILL} app-prominent w-[106px] font-semibold ${reels ? "opacity-40" : ""}`}>
          <Icon i={ArrowUpFromLine} />
          Export
        </span>
      </div>
    </div>
  );
}

// ---- Library --------------------------------------------------------------------------------------------------

const tabs = [
  [Clapperboard, "Media"],
  [Music2, "Audio"],
  [Type, "Text"],
  [Captions, "Captions"],
  [ScrollText, "Transcript"],
  [Blend, "Transitions"],
  [Aperture, "Effects"],
  [Palette, "Filters"],
  [Puzzle, "Plugins"],
  [WandSparkles, "Tools"],
] as const;

// The library's tabs, a rail at the window's left edge, with the steps for the whole video under Tools at its foot.
function Rail({ on }: { on: string }) {
  return (
    <div className="app-pane flex shrink-0 flex-col items-center gap-0.5 px-[2px] py-2" style={{ width: RAIL_W }}>
      {tabs.map(([I, t]) => (
        <Fragment key={t}>
          {t === "Tools" && <span className="h-px w-7 shrink-0 bg-white/10" />}
          <span className={`flex h-[47px] w-full shrink-0 flex-col items-center justify-center gap-[5px] rounded-[10px] text-[11px] font-medium leading-[13px] tracking-[-0.045em] ${t === on ? "bg-white/[0.12] text-fg" : "text-muted"}`}>
            <Icon i={I} size={18} className={t === on ? "text-white" : "text-fg/80"} />
            {t}
          </span>
        </Fragment>
      ))}
    </div>
  );
}

function Library({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <>
      <Rail on={title} />
      <div className="app-pane flex shrink-0 flex-col overflow-hidden" style={{ width: LIBRARY_W }}>
        <h2 className="flex h-10 shrink-0 items-center pl-3.5 text-[13px] font-semibold">{title}</h2>
        {children}
      </div>
    </>
  );
}

const SECONDARY = "bg-white/[0.09] shadow-[inset_0_1px_0_rgb(255_255_255/0.07),inset_0_0_0_1px_rgb(255_255_255/0.07)]";

const TILE = "flex h-9 shrink-0 items-center justify-center gap-2 rounded-[10px] bg-white/[0.055] text-[13px] font-semibold shadow-[inset_0_0_0_1px_rgb(255_255_255/0.07)]";

function YouTube() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden>
      <rect x="1" y="4" width="22" height="16" rx="4.5" fill="#ff0000" />
      <path d="M10 8.5v7l6-3.5z" fill="#fff" />
    </svg>
  );
}

function MediaTab({ sizes }: { sizes: Sizes }) {
  const used = new Set(clips.map((c) => c.name));
  return (
    <Library title="Media">
      <div className="flex min-h-0 flex-1 flex-col gap-3.5 pt-3.5">
        <div className="mx-3.5 flex gap-2">
          <span className={`${TILE} flex-1`}>
            <Icon i={Plus} className="text-accent" />
            Import media
          </span>
          <span className={`${TILE} w-9`}>
            <YouTube />
          </span>
          <span className={`${TILE} w-9`}>
            <Icon i={MonitorDot} className="text-muted" />
          </span>
        </div>
        <Scrolled thumb={[2, 300]}>
          <div className="grid grid-cols-2 gap-x-2 gap-y-3 px-3.5">
            {media.map(([image, length, name]) => (
              <div key={name} className="flex flex-col gap-1.5">
                <div className="relative aspect-square overflow-hidden rounded-[10px] bg-window outline-1 -outline-offset-1 outline-white/[0.08]">
                  <Image src={`/media/${image}.jpg`} alt="" fill sizes={sizes(136)} className="object-cover" />
                  <span className="absolute bottom-1 right-1 rounded-[4px] bg-black/60 px-1 text-[11px] font-semibold leading-[15px] tabular-nums">{length}</span>
                  {used.has(name) && (
                    <span className="absolute left-1.5 top-1.5 flex size-4 items-center justify-center rounded-full bg-black/60 shadow-[inset_0_0_0_1px_rgb(255_255_255/0.2)]">
                      <Check size={10} strokeWidth={3} />
                    </span>
                  )}
                </div>
                <span className="text-[12px] leading-[15px] text-fg/85">{name}</span>
              </div>
            ))}
          </div>
        </Scrolled>
      </div>
    </Library>
  );
}

function CaptionsTab() {
  return (
    <Library title="Captions">
      <Scrolled thumb={[2, 318]}>
        <div className="flex flex-col gap-3.5 p-3.5 pr-3.5">
          <Labelled label="Languages">
            <span className="flex h-11 items-center gap-1 rounded-[10px] border border-accent bg-accent/[0.08] pl-3 pr-1 shadow-[0_0_0_1px_var(--color-accent)]">
              <span className="flex flex-1 flex-col">
                <span className="text-[13px] font-medium">English</span>
                <span className="text-[11px] text-muted">From speech · {captionLine.length} captions</span>
              </span>
              <IconBtn i={Eye} size={14} className="size-7 text-fg/80" />
            </span>
          </Labelled>
          <Labelled label="Spoken language">
            <Select value="English" />
          </Labelled>
          <Labelled label="Accuracy">
            <Select value="Most accurate (547 MB)" />
          </Labelled>
          <Labelled label="Words per caption">
            <Seg items={["Auto", "1", "2", "3", "Phrases"]} on={0} />
          </Labelled>
          <Labelled label="Lines">
            <Seg items={["Auto", "1", "2", "3"]} on={0} />
          </Labelled>
          <div className="flex flex-col gap-1.5">
            <span className="flex items-center justify-between text-[13px] font-semibold">
              Style <span className="text-[12px] font-normal text-muted">Karaoke</span>
            </span>
            <span className={`flex h-8 items-center justify-center gap-1.5 rounded-lg text-[13px] font-medium ${SECONDARY}`}>
              <Icon i={SlidersHorizontal} size={14} />
              Edit style in the inspector
            </span>
          </div>
        </div>
      </Scrolled>
      <div className="flex shrink-0 flex-col gap-2 border-t border-white/[0.1] bg-panel p-3.5">
        <span className={`flex h-8 items-center justify-center gap-1.5 rounded-lg text-[13px] font-medium ${SECONDARY}`}>
          <Icon i={Captions} size={15} />
          Regenerate captions
        </span>
        <span className="flex h-8 items-center justify-center gap-1.5 rounded-lg bg-white/[0.06] text-[12px] font-medium">
          <Icon i={ScanFace} size={14} />
          Find text over faces
        </span>
      </div>
    </Library>
  );
}

// ---- Preview --------------------------------------------------------------------------------------------------

// The frame: 9:16 as tall as the preview box (the pane less 6 px above and the 65 px transport row).
const PANES_H = 900 - TOP_H - TIMELINE_H - 14;
const FRAME_H = PANES_H - 6 - 65;
const FRAME_W = Math.round((FRAME_H * 9) / 16);
// What the canvas's 1080 px are on screen.
const PT = FRAME_W / 1080;

// The preview's selection box: corner handles, and on a picture a bar along each edge for cropping, on a text the rotate
// handle above it.
function SelectionBox({ text = false }: { text?: boolean }) {
  const corner = "absolute size-[9px] rounded-[2px] border border-black/[0.67] bg-fg";
  const bar = "absolute rounded-full border border-black/60 bg-fg";
  const edge = text ? "4.5px" : "5px";
  return (
    <>
      <span className="pointer-events-none absolute inset-0 border border-fg" />
      {(["left", "right"] as const).flatMap((h) =>
        (["top", "bottom"] as const).map((v) => <span key={h + v} className={corner} style={{ [h]: "-4.5px", [v]: text ? "-4.5px" : "1px" }} />),
      )}
      {text ? (
        <>
          <span className="absolute -top-6 left-1/2 h-6 w-px bg-fg" />
          <span className="absolute left-1/2 top-[-29px] size-[11px] -translate-x-1/2 rounded-full border border-black/60 bg-fg" />
        </>
      ) : (
        <>
          <span className={`${bar} left-1/2 h-[5px] w-[18px] -translate-x-1/2`} style={{ top: 3 }} />
          <span className={`${bar} left-1/2 h-[5px] w-[18px] -translate-x-1/2`} style={{ bottom: 3 }} />
          <span className={`${bar} left-[-2.5px] top-1/2 h-[18px] -translate-y-1/2`} style={{ width: edge }} />
          <span className={`${bar} right-[-2.5px] top-1/2 h-[18px] -translate-y-1/2`} style={{ width: edge }} />
        </>
      )}
    </>
  );
}

// A caption as the engine draws it on the 1080 × 1920 canvas: 95 px Inter in white with a 7.5 px black outline, and in
// Karaoke the word being said in yellow.
const CAPTION_AT = 0.588;

function Caption({ words, said }: { words: string[]; said?: number }) {
  return (
    <div
      className="app-outline absolute inset-x-3 flex flex-wrap justify-center gap-x-[0.26em] leading-[1.2]"
      style={{ top: Math.round(FRAME_H * CAPTION_AT), fontSize: 95 * PT, ["--outline" as string]: `${7.5 * PT * 2}px` }}
    >
      {words.map((w, i) => (
        <span key={i} className={i === said ? "text-[#ffe14d]" : "text-white"}>
          {w}
        </span>
      ))}
    </div>
  );
}

// The preview pane: black around the 9:16 frame, and the bar under it. `over` sits over the frame's edges.
function Stage({ children, over, bar }: { children: React.ReactNode; over?: React.ReactNode; bar: React.ReactNode }) {
  return (
    <div className="flex min-w-0 flex-1 flex-col rounded-xl bg-stage">
      <div className="mt-1.5 flex min-h-0 flex-1 justify-center">
        <div className="relative shrink-0" style={{ width: FRAME_W, height: FRAME_H }}>
          <div className="absolute inset-0 overflow-hidden bg-black shadow-[0_0_0_1px_rgb(255_255_255/0.07)]">{children}</div>
          {over}
        </div>
      </div>
      <div className="flex shrink-0 justify-center px-2 pb-2.5 pt-[11px]">{bar}</div>
    </div>
  );
}

// The narrower bar of the Reels and Cover modes.
function ModeBar({ children }: { children: React.ReactNode }) {
  return <div className="app-bar grid h-11 w-full max-w-[620px] grid-cols-[1fr_auto_1fr] items-center gap-2 rounded-full pl-[18px] pr-1.5">{children}</div>;
}

function PlayButton({ size = 38 }: { size?: number }) {
  return (
    <span className="flex shrink-0 items-center justify-center rounded-full bg-fg text-well shadow-[0_1px_3px_rgb(0_0_0/0.4)]" style={{ width: size, height: size }}>
      <Play size={16} fill="currentColor" className="translate-x-px" />
    </span>
  );
}

function Preview({ focus, sizes }: { focus: EditorFocus; sizes: Sizes }) {
  const big = "size-9 text-fg";
  return (
    <Stage
      over={
        focus === "captions" ? (
          <div className="absolute inset-x-[67px]" style={{ top: Math.round(FRAME_H * CAPTION_AT) - 2, height: Math.round(95 * PT * 1.2) + 5 }}>
            <SelectionBox text />
          </div>
        ) : (
          <SelectionBox />
        )
      }
      bar={
        <div className="grid h-11 w-full grid-cols-[1fr_auto_1fr] items-center rounded-full bg-white/[0.045] shadow-[inset_0_0_0_1px_rgb(255_255_255/0.08)]">
          <span className="flex items-center justify-between pr-2.5">
            <span className="whitespace-nowrap pl-4 font-timecode text-[15px] font-semibold">
              00:10<span className="font-medium text-muted">.86</span>
              <span className="ml-2.5 text-[13px] font-medium text-muted">/ 00:28.60</span>
            </span>
            <span className="flex items-center gap-2">
              <IconBtn i={Repeat} size={18} className={big} />
              <IconBtn i={SkipBack} size={18} className={big} />
            </span>
          </span>
          <PlayButton />
          <span className="flex items-center justify-between pl-2.5 pr-2">
            <span className="flex items-center gap-1.5">
              <IconBtn i={SkipForward} size={18} className={big} />
              <span className="flex h-7 min-w-[46px] items-center justify-center rounded-full bg-white/[0.07] text-[13px] font-semibold shadow-[inset_0_1px_0_rgb(255_255_255/0.12)]">1×</span>
            </span>
            <span className="flex items-center">
              <IconBtn i={Volume2} size={18} className="size-8" />
              <IconBtn i={SquareDashed} size={18} className="size-8" />
              <span className="flex h-9 items-center gap-[3px] pl-2.5 pr-[7px] text-[13px] font-medium tabular-nums">
                9:16
                <Icon i={ChevronDown} size={14} className="text-muted" />
              </span>
              <IconBtn i={SquareSplitHorizontal} size={18} off />
              <span className="ml-0.5 mr-1.5 h-4 w-px bg-white/15" />
              <IconBtn i={Maximize2} size={18} className={big} />
            </span>
          </span>
        </div>
      }
    >
      <Image src="/media/reel-hike.jpg" alt="" fill sizes={sizes(FRAME_W)} className="object-cover" />
      <Caption words={["we", "made", "it"]} said={1} />
    </Stage>
  );
}

// ---- Inspector ------------------------------------------------------------------------------------------------

// `picture` is the clip's own thumbnail; a caption or a text shows its icon instead.
function InspectorHeader({ i, picture, title, detail, actions }: { i?: typeof Film; picture?: React.ReactNode; title: string; detail: string; actions: (typeof Film)[] }) {
  return (
    <div className="mt-2.5 flex h-9 shrink-0 items-center gap-2 px-2.5">
      {i ? (
        <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-white/[0.08] shadow-[inset_0_0_0_1px_rgb(255_255_255/0.08)]">
          <Icon i={i} />
        </span>
      ) : (
        <span className="relative size-9 shrink-0 overflow-hidden rounded-lg bg-stage outline-1 -outline-offset-1 outline-white/[0.12]">{picture}</span>
      )}
      <div className="min-w-0 flex-1">
        <div className="truncate text-[14px] font-semibold leading-[18px] tracking-[-0.015em]">{title}</div>
        <div className="mt-0.5 truncate text-[12px] leading-4 tabular-nums text-muted">{detail}</div>
      </div>
      <div className="-mr-1 flex items-center gap-0.5">
        {actions.map((a, k) => (
          <IconBtn key={k} i={a} className="size-7 text-muted" />
        ))}
      </div>
    </div>
  );
}

// A box of settings. Its title folds it.
function Section({ title, actions, children }: { title?: string; actions?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className={`flex shrink-0 flex-col gap-3 rounded-[10px] border border-white/[0.04] bg-white/[0.025] px-3 pb-3 ${title ? "pt-2.5" : "pt-3"}`}>
      {title && (
        <div className="flex min-h-4 items-center justify-between gap-2">
          <h3 className="text-[13px] font-semibold">{title}</h3>
          <div className="-my-1.5 -mr-1 flex items-center gap-0.5">
            {actions}
            <span className="flex size-6 items-center justify-center">
              <Icon i={ChevronDown} size={14} className="text-muted" />
            </span>
          </div>
        </div>
      )}
      {children}
    </section>
  );
}

// What is used less, behind one row at the inspector's foot.
function More({ title, inside }: { title: string; inside: string }) {
  return (
    <div className="mx-2.5 flex h-[43px] shrink-0 items-center gap-2 border-t border-white/[0.07] px-2">
      <span className="shrink-0 text-[13px] font-semibold">{title}</span>
      <span className="truncate text-[12px] text-muted">{inside}</span>
      <Icon i={ChevronRight} size={14} className="ml-auto text-muted" />
    </div>
  );
}

function Track({ at }: { at: number }) {
  return (
    <div className="relative h-4 min-w-0 flex-1">
      <div className="absolute inset-x-0 top-1.5 h-1 rounded-full bg-white/[0.13]" />
      <div className="absolute left-0 top-1.5 h-1 rounded-l-full bg-accent" style={{ width: `${at * 100}%` }} />
      <div
        className="absolute top-px h-3.5 w-[22px] rounded-[7px] bg-[#f7f7f9] shadow-[0_0_0_0.5px_rgb(0_0_0/0.35),0_1px_3px_rgb(0_0_0/0.5)]"
        style={{ left: `calc(${at * 100}% - ${at * 22}px)` }}
      />
    </div>
  );
}

function Value({ children, axis, className = "w-16" }: { children: React.ReactNode; axis?: string; className?: string }) {
  return (
    <span className={`flex h-[26px] shrink-0 items-center justify-end rounded-md border border-white/[0.08] bg-white/[0.055] px-2 text-[12px] font-medium tabular-nums ${className}`}>
      {axis && <span className="mr-auto text-[#7c7c84]">{axis}</span>}
      {children}
    </span>
  );
}

// A label in the 63 px column of a property row, and its control.
function FieldRow({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex min-h-[26px] items-center gap-2">
      <span className="w-[63px] shrink-0 truncate text-[13px] leading-4 text-muted">{label}</span>
      {children}
    </div>
  );
}

function VideoInspector({ sizes }: { sizes: Sizes }) {
  const flip = "size-auto h-[26px] w-[30px] rounded-[6px]! bg-white/[0.043] text-[#d4d4da]";
  return (
    <>
      <InspectorHeader picture={<Image src="/media/reel-hike.jpg" alt="" fill sizes={sizes(36)} className="object-cover" />} title="IMG_2044.MOV" detail="Video · 00:08.70 · 4K · 30 fps" actions={[RotateCcw]} />
      <Seg items={["Video", "Audio", "Speed", "Color"]} on={0} tabs className="mx-2.5 mt-2.5" />
      <div className="flex min-h-0 flex-1 flex-col gap-2.5 p-2.5">
        <Section title="Transform" actions={<IconBtn i={Diamond} size={13} className="size-6 text-fg/80" />}>
          <FieldRow label="Scale">
            <Track at={0.23} />
            <Value>100%</Value>
          </FieldRow>
          <FieldRow label="Position">
            <Value axis="X" className="flex-1">0</Value>
            <Value axis="Y" className="flex-1">0</Value>
          </FieldRow>
          <FieldRow label="Rotate">
            <Value>0°</Value>
            <span className="flex-1" />
            <IconBtn i={TrianglesCenterlineDashedVertical} size={14} className={flip} />
            <IconBtn i={TrianglesCenterlineDashedHorizontal} size={14} className={flip} />
          </FieldRow>
          <FieldRow label="Frame">
            <Seg small items={["Fit", "Fill", "Crop…"]} on={0} className="flex-1" />
          </FieldRow>
          <span className={`flex h-8 items-center justify-center gap-1.5 rounded-lg text-[13px] font-medium ${SECONDARY}`}>
            <Icon i={Crosshair} size={14} />
            Choose what to follow
          </span>
        </Section>
        <Section>
          <FieldRow label="Opacity">
            <Track at={1} />
            <Value>100%</Value>
          </FieldRow>
        </Section>
      </div>
      <More title="More" inside="Crop, mask, background, motion" />
    </>
  );
}

// A label over its control, as a row whose label is long or whose control is wide has it.
function Labelled({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-[12px] text-muted">{label}</span>
      {children}
    </div>
  );
}

function Select({ value }: { value: string }) {
  return (
    <span className={`flex h-8 min-w-0 items-center justify-between gap-2 rounded-lg px-2.5 text-[13px] ${SECONDARY}`}>
      <span className="truncate">{value}</span>
      <Icon i={ChevronDown} size={14} className="text-muted" />
    </span>
  );
}

function Font({ value, face = "" }: { value: string; face?: string }) {
  return (
    <span className="flex h-7 items-center gap-1.5 rounded-lg bg-white/[0.05] pl-2.5 pr-2">
      <span className={`flex-1 truncate text-[13px] ${face}`}>{value}</span>
      <Icon i={ChevronDown} size={14} className="text-muted" />
    </span>
  );
}

function ColorRow() {
  return (
    <FieldRow label="Color">
      <span className="ml-auto h-5 w-8 rounded-[5px] bg-white shadow-[inset_0_0_0_1px_rgb(255_255_255/0.18)]" />
      <span className="text-[12px] font-medium tabular-nums text-muted">#FFFFFF</span>
      <Icon i={ChevronDown} size={14} className="mr-1 text-muted" />
    </FieldRow>
  );
}

function CaseRow() {
  return (
    <FieldRow label="Case">
      <Seg small items={["", "AB", "ab", "Ab"]} icons={[CircleSlash, null, null, null]} on={0} className="flex-1" />
    </FieldRow>
  );
}

function SizeRow({ at, value }: { at: number; value: string }) {
  return (
    <Labelled label="Size">
      <div className="flex items-center gap-2">
        <Track at={at} />
        <Value>{value}</Value>
      </div>
    </Labelled>
  );
}

// Four of the caption styles (assets/presets/captions.json), each shown on the video's own frame as the inspector shows it: a
// karaoke style lights the word being said.
const captionStyles: { name: string; bold?: boolean; outline?: number; box?: boolean; color?: string; lit?: string }[] = [
  { name: "Reel", outline: 1.9 },
  { name: "Karaoke", outline: 1.9, lit: "#ffe14d" },
  { name: "Outline", bold: true, outline: 1.8 },
  { name: "Yellow", bold: true, outline: 1.8, color: "#ffe14d" },
];

function StyleCard({ s, sizes }: { s: (typeof captionStyles)[number]; sizes: Sizes }) {
  const on = s.name === "Karaoke";
  return (
    <span className="flex min-w-0 flex-col gap-1.5">
      <span className={`relative block aspect-[9/16] overflow-hidden rounded-[10px] border ${on ? "border-accent shadow-[0_0_0_1px_var(--color-accent)]" : "border-white/[0.08]"}`}>
        <Image src="/media/reel-hike.jpg" alt="" fill sizes={sizes(134)} className="object-cover" />
        <span className="absolute inset-x-0 top-[58%] flex justify-center">
          <span
            className={`app-outline rounded px-1 text-[12px] leading-[15px] ${s.bold ? "font-bold" : ""} ${s.box ? "bg-black/70" : ""}`}
            style={{ color: s.color ?? "#ffffff", ["--outline" as string]: `${s.outline ?? 0}px` }}
          >
            we <span style={{ color: s.lit }}>made</span> it
          </span>
        </span>
        {on && (
          <span className="absolute right-1 top-1 flex size-4 items-center justify-center rounded-full bg-accent-strong shadow-[0_1px_2px_rgb(0_0_0/0.5)]">
            <Check size={10} strokeWidth={3} />
          </span>
        )}
      </span>
      <span className={`text-center text-[11px] leading-[14px] ${on ? "text-fg" : "text-muted"}`}>{s.name}</span>
    </span>
  );
}

// The selected caption, scrolled to the styles of its Style box (inspector/TextSection.tsx).
function CaptionInspector({ sizes }: { sizes: Sizes }) {
  return (
    <>
      <InspectorHeader i={Captions} title="we made it" detail="Caption · 00:03.20" actions={[RotateCcw]} />
      <Seg items={["Text", "Animation", "Transform"]} on={0} tabs className="mx-2.5 mt-2.5" />
      <Scrolled thumb={[34, 40]} className="mt-2.5 pl-2.5">
        <div className="flex flex-col gap-3 rounded-b-[10px] border border-t-0 border-white/[0.04] bg-white/[0.025] px-3 pt-1">
          <ColorRow />
          <CaseRow />
          <div className="grid grid-cols-2 gap-2">
            {captionStyles.map((s) => (
              <StyleCard key={s.name} s={s} sizes={sizes} />
            ))}
          </div>
        </div>
      </Scrolled>
      <More title="More style" inside="Outline, box, shadow, spacing" />
    </>
  );
}

// ---- Timeline -------------------------------------------------------------------------------------------------

function Divider() {
  return <span className="mx-1 h-[18px] w-px shrink-0 bg-white/[0.08]" />;
}

function Tool({ i, label, on = false }: { i: typeof Film; label: string; on?: boolean }) {
  return (
    <span className={`flex h-7 items-center gap-[7px] rounded-full px-2.5 text-[13px] font-medium ${on ? "bg-accent/[0.18] shadow-[inset_0_0_0_1px_rgb(41_151_255/0.35)]" : ""}`}>
      <Icon i={i} className={on ? "text-[#64b5ff]" : "text-fg/80"} />
      <span className="whitespace-nowrap text-fg/90">{label}</span>
    </span>
  );
}

function TimelineTools({ cover = false }: { cover?: boolean }) {
  const tool = "h-7 w-[35px] text-muted";
  const right = "size-8 text-muted";
  const zoom = "size-7 text-muted";
  return (
    <div className="flex h-14 shrink-0 items-center border-b border-white/[0.09] px-3">
      {cover ? (
        <p className="truncate pl-1.5 text-[12px] text-muted">Click or drag on the timeline to choose the cover&apos;s frame.</p>
      ) : (
        <div className="flex h-9 items-center gap-1 rounded-full bg-white/[0.045] pl-2 pr-1 shadow-[inset_0_0_0_1px_rgb(255_255_255/0.07)]">
          <IconBtn i={Undo2} className={tool} />
          <IconBtn i={Redo2} off className={tool} />
          <Divider />
          <Tool i={Scissors} label="Split" />
          <Tool i={PanelLeftClose} label="Trim left" />
          <Tool i={PanelRightClose} label="Trim right" />
          <IconBtn i={Snowflake} className={tool} />
          <IconBtn i={Trash} className={tool} />
          <Divider />
          <IconBtn i={Copy} className={tool} />
          <IconBtn i={Music2} className={tool} />
          <IconBtn i={RotateCw} className={tool} />
          <Divider />
          <Tool i={Magnet} label="Snap" on />
        </div>
      )}
      <div className="flex-1" />
      <div className="flex items-center gap-1">
        {!cover && (
          <>
            <IconBtn i={Link2} className={right} />
            <IconBtn i={SquarePlus} className={right} />
            <IconBtn i={ListVideo} className={right} />
            <IconBtn i={Mic} className={right} />
          </>
        )}
        <IconBtn i={ZoomOut} size={17} className={zoom} />
        <div className="relative mx-0.5 h-4 w-[119px]">
          <div className="absolute inset-x-0 top-1.5 h-1 rounded-full bg-white/[0.12]" />
          <div className="absolute left-0 top-1.5 h-1 w-[68%] rounded-l-full bg-fg/80" />
          <div className="absolute left-[62%] top-px size-3.5 rounded-full bg-[#f6f8ff]" />
        </div>
        <IconBtn i={ZoomIn} size={17} className={zoom} />
        <IconBtn i={UnfoldHorizontal} className={zoom} />
      </div>
    </div>
  );
}

function Toggles({ icons }: { icons: (typeof Film)[] }) {
  return (
    <span className="flex shrink-0 items-center gap-0.5 text-subtle">
      {icons.map((i, k) => (
        <span key={k} className="flex size-5 items-center justify-center">
          <Icon i={i} size={i === LockOpen ? 14 : 16} />
        </span>
      ))}
    </span>
  );
}

// A track's row: its header pinned left and its lane, 6 px apart from the next row. `band` is the lane's plate.
function Row({ h, header, children, band = true }: { h: number; header: React.ReactNode; children?: React.ReactNode; band?: boolean }) {
  return (
    <div className="relative flex shrink-0" style={{ height: h }}>
      <div className="flex shrink-0 items-center gap-1 pl-[9px] pr-[7px]" style={{ width: HEADER_W }}>
        {header}
      </div>
      <div className="relative my-[3px] flex-1">
        {band && <div className="absolute inset-y-0 left-0 right-3 rounded-[6px] bg-panel" />}
        <div className="absolute inset-y-0 right-0" style={{ left: LANE_X }}>
          {children}
        </div>
      </div>
    </div>
  );
}

function TrackName({ i, name, toggles }: { i: typeof Film; name: string; toggles: (typeof Film)[] }) {
  return (
    <>
      <span className="flex min-w-0 flex-1 items-center gap-1.5">
        <Icon i={i} className="text-fg/75" />
        <span className="truncate text-[13px] font-medium text-fg/95">{name}</span>
      </span>
      <Toggles icons={toggles} />
    </>
  );
}

function ClipBox({ from, to, className = "", selected = false, children }: { from: number; to: number; className?: string; selected?: boolean; children?: React.ReactNode }) {
  return (
    <div className={`absolute inset-y-0 overflow-hidden rounded-[7px] ${className}`} style={{ left: x(from) + 1.5, width: x(to) - x(from) - 3 }}>
      {children}
      <span className={`pointer-events-none absolute inset-0 rounded-[7px] ${selected ? "border-2 border-white" : "border border-white/[0.08]"}`} />
    </div>
  );
}

// A picture clip's frames, 9:16 at the clip's height, cut from its picture.
function Frames({ image, n, sizes }: { image: string; n: number; sizes: Sizes }) {
  return (
    <div className="absolute inset-0 flex">
      {Array.from({ length: n }, (_, k) => (
        <span key={k} className="relative h-full w-[39.67px] shrink-0">
          <Image src={`/media/${image}.jpg`} alt="" fill sizes={sizes(40)} className="object-cover" />
        </span>
      ))}
    </div>
  );
}

function Bars({ n, seed, peak, color }: { n: number; seed: number; peak: number; color: string }) {
  return (
    <div className="absolute inset-x-0 bottom-0 flex h-full items-end gap-px">
      {wave(n, seed, peak).map((h, k) => (
        <span key={k} className="w-[2px] shrink-0" style={{ height: h, background: color }} />
      ))}
    </div>
  );
}

function Trim({ side }: { side: "left" | "right" }) {
  return (
    <span className={`absolute inset-y-0 flex w-[9px] items-center justify-center bg-white ${side === "left" ? "left-0" : "right-0"}`}>
      <span className="h-3 w-0.5 rounded-full bg-black/80" />
    </span>
  );
}

function Lanes({ focus, sizes }: { focus: EditorFocus; sizes: Sizes }) {
  const cover = focus === "cover";
  const editOn = focus === "edit" || focus === "export";
  return (
    <>
      <Row h={42} header={<TrackName i={Captions} name="Captions" toggles={[LockOpen, Eye]} />}>
        {captionLine.map(([from, to, text]) => {
          const selected = focus === "captions" && text === "we made it";
          return (
            <ClipBox key={text} from={from} to={to} selected={selected} className={selected ? "bg-clip-captions" : "bg-clip-captions/55 shadow-[inset_0_0_0_1px_var(--color-clip-captions)]"}>
              <span className="absolute inset-0 flex items-center whitespace-nowrap px-1 text-[11px] text-fg/90">{text}</span>
            </ClipBox>
          );
        })}
      </Row>
      {/* The blank lane over the video, where a picture dragged in goes. */}
      {!cover && (
        <Row
          h={26}
          band={false}
          header={
            <span className="-ml-px flex items-center gap-1.5 text-[13px] font-medium text-muted">
              <Icon i={Layers2} />
              Overlay
            </span>
          }
        />
      )}
      <Row
        h={76}
        header={
          <>
            <CoverTile on={cover} sizes={sizes} />
            <span className="flex flex-col gap-1 pl-0.5">
              <span className="text-[13px] font-medium text-fg/95">Main</span>
              <span className="-ml-[3px]">
                <Toggles icons={[LockOpen, Eye, Volume2]} />
              </span>
            </span>
          </>
        }
      >
        {clips.map((c, n) => {
          const selected = editOn && n === 1;
          const w = x(c.length);
          return (
            <ClipBox key={c.name} from={c.start} to={c.start + c.length} selected={selected} className="bg-clip-video">
              <Frames image={c.image} n={Math.ceil(w / 39.67)} sizes={sizes} />
              <div className="absolute inset-x-0 bottom-0 h-3.5 overflow-hidden bg-[#141416]">
                <Bars n={Math.floor(w / 3)} seed={n + 1} peak={11} color="#a1a1a9" />
              </div>
              <span className={`absolute top-[5px] flex h-5 items-center rounded-[5px] bg-black/65 px-1.5 text-[12px] font-semibold ${selected ? "left-3.5" : "left-[5px]"}`}>{c.name}</span>
              {selected && (
                <>
                  <Trim side="left" />
                  <Trim side="right" />
                </>
              )}
            </ClipBox>
          );
        })}
        {/* A cut takes a transition, but not beside the selected clip. */}
        {clips.slice(1).map((c, n) => (editOn && n < 2 ? null : (
          <span key={c.name} className="absolute top-1/2 flex size-4 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-[5px] border border-white/30 bg-panel" style={{ left: x(c.start) }}>
            <ChevronsLeftRight size={10} strokeWidth={2.5} />
          </span>
        )))}
      </Row>
      <Row h={64} header={<TrackName i={Music2} name="Music" toggles={[LockOpen, Volume2]} />}>
        <ClipBox from={0} to={LENGTH} className="bg-clip-audio">
          <span className="absolute left-[9px] top-[3px] flex h-[15px] items-center gap-1.5 text-[12px] font-medium text-[#d6efe3]">
            <Icon i={Music2} size={13} className="text-[#8fd9b4]" />
            Sunrise.m4a
          </span>
          <div className="absolute inset-x-0 bottom-[3px] top-[18px]">
            <Bars n={Math.floor(x(LENGTH) / 3)} seed={9} peak={32} color="#46b083" />
          </div>
        </ClipBox>
      </Row>
    </>
  );
}

function CoverTile({ on, sizes }: { on: boolean; sizes: Sizes }) {
  return (
    <span className={`relative h-12 w-9 shrink-0 overflow-hidden rounded-[6px] bg-white/[0.05] ${on ? "shadow-[0_0_0_2px_var(--color-accent)]" : "shadow-[inset_0_0_0_1px_rgb(255_255_255/0.1)]"}`}>
      {on ? (
        <>
          <Image src="/media/reel-hike.jpg" alt="" fill sizes={sizes(36)} className="object-cover" />
          <span className="app-outline absolute inset-x-0 top-[26px] text-center font-anton text-[6px] leading-none text-white" style={{ ["--outline" as string]: "1px" }}>
            MORNING RUN
          </span>
        </>
      ) : (
        <ImagePlus size={15} className="absolute left-1/2 top-[11px] -translate-x-1/2 text-muted" />
      )}
      <span className="absolute inset-x-0.5 bottom-0.5 rounded-[4px] bg-black/60 text-center text-[10px] font-semibold leading-[13px]">Cover</span>
    </span>
  );
}

function Ruler({ at, found = [] }: { at: number; found?: readonly number[] }) {
  const marks = Array.from({ length: 15 }, (_, k) => k * 2);
  return (
    <div className="relative flex h-[37px] shrink-0">
      <span className="flex shrink-0 items-center gap-[7px] pl-2.5 text-[12px] font-medium text-muted" style={{ width: HEADER_W }}>
        <Icon i={Layers} className="text-subtle" />3 tracks
      </span>
      <div className="relative flex-1" style={{ marginLeft: LANE_X }}>
        {marks.map((t) => (
          <div key={t} className="absolute inset-y-0" style={{ left: x(t) }}>
            {/* The playhead's own time covers the label under it. */}
            {Math.abs(t - at) * PX > 42 && (
              <span className={`absolute top-[5px] whitespace-nowrap font-timecode text-[11px] font-medium leading-[13px] text-muted ${t ? "-translate-x-1/2" : "-left-[7px]"}`}>{timecode(t)}</span>
            )}
            <span className="absolute bottom-1 h-2.5 w-px bg-white/30" />
            {Array.from({ length: 9 }, (_, i) => (
              <span key={i} className={`absolute bottom-1 w-px ${i === 4 ? "h-1.5 bg-white/30" : "h-[3px] bg-white/[0.12]"}`} style={{ left: ((i + 1) * 2 * PX) / 10 }} />
            ))}
          </div>
        ))}
        {found.map((t) => (
          <span key={t} className="absolute bottom-0.5 size-1.5 -translate-x-1/2 rounded-full bg-fg/60 shadow-[0_0_0_1px_rgb(0_0_0/0.5)]" style={{ left: x(t) }} />
        ))}
      </div>
    </div>
  );
}

function Timeline({ focus, sizes }: { focus: EditorFocus; sizes: Sizes }) {
  const cover = focus === "cover";
  const at = cover ? COVER_AT : PLAYHEAD;
  return (
    <div className="app-pane flex shrink-0 flex-col overflow-hidden bg-well!" style={{ height: TIMELINE_H }}>
      <TimelineTools cover={cover} />
      <div className="relative mx-px mb-px flex min-h-0 flex-1 flex-col overflow-hidden">
        <Ruler at={at} found={cover ? frames.map(([, t]) => Number(t.slice(3))) : []} />
        <Lanes focus={focus} sizes={sizes} />
        {/* The playhead carries its time in the ruler and runs to the pane's bottom edge. */}
        <div className="pointer-events-none absolute inset-y-0" style={{ left: HEADER_W + LANE_X + x(at) }}>
          <div className="absolute -left-px bottom-0 top-[33px] w-0.5 bg-playhead shadow-[0_0_2px_rgb(0_0_0/0.7)]" />
          <div className="absolute top-[3px] flex w-0 flex-col items-center">
            <span className="flex h-5 min-w-[54px] shrink-0 items-center justify-center rounded-[5px] bg-[#ff694d] font-timecode text-[12px] font-bold leading-none text-[#21120f]">{timecode(at)}</span>
            <span className="-mt-px h-3 w-3.5 shrink-0 bg-[#ff694d] [clip-path:polygon(0_0,100%_0,100%_30%,50%_100%,0_30%)]" />
          </div>
        </div>
      </div>
    </div>
  );
}

// ---- Reels from a long video --------------------------------------------------------------------------------

// What is said around the reel; the reel's words are lit (Reels from a long video, Trimming).
const said = [
  ["06:01", "So we left at five, the car was freezing and honestly I almost turned back.", 0],
  ["06:07", "Nobody tells you the last hour is the best part.", 1],
  ["06:12", "You stop thinking about your legs and you just |look| up, and the whole ridge is lit.", 1],
  ["06:21", "That's when it clicks, why you get up at four for this.", 1],
  ["06:29", "Anyway, the coffee at the top was terrible.", 0],
  ["06:34", "Next time I'm bringing a better stove.", 0],
] as const;

function ReelTrim() {
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 flex-col gap-0.5 border-b border-white/[0.07] px-3.5 py-3">
        <h2 className="text-[13px] font-semibold">The last hour</h2>
        <p className="text-[12px] tabular-nums text-muted">38.4 s once cut · 06:07–06:29</p>
      </div>
      <div className="min-h-0 flex-1 overflow-hidden px-3.5 pb-1 pt-3">
        {said.map(([at, text, inReel]) => (
          <p key={at} className="mb-3 grid grid-cols-[40px_1fr] text-[13px] leading-[22px]">
            <span className="text-[11px] tabular-nums text-muted">{at}</span>
            <span>
              {inReel ? (
                <span className="rounded-sm bg-accent/30 box-decoration-clone">
                  {text.split("|").map((part, i) => (i === 1 ? <span key={i} className="bg-accent text-black">{part}</span> : part))}
                </span>
              ) : (
                <span className="text-muted">{text}</span>
              )}
            </span>
          </p>
        ))}
      </div>
      <p className="shrink-0 border-t border-white/[0.07] px-3.5 py-2 text-[12px] text-muted">Shift-click a word to start or end the reel there.</p>
    </div>
  );
}

// The long vlog, playing the reel shown.
function ReelPreview({ sizes }: { sizes: Sizes }) {
  return (
    <Stage
      bar={
        <ModeBar>
          <span className="text-[13px] font-medium tabular-nums">06:12.40</span>
          <span className="flex items-center gap-2.5">
            <IconBtn i={SkipBack} className="size-8 text-fg/80" />
            <PlayButton size={36} />
            <IconBtn i={SkipForward} className="size-8 text-fg/80" />
          </span>
          <span />
        </ModeBar>
      }
    >
      <Image src="/media/reel-hike.jpg" alt="" fill sizes={sizes(FRAME_W)} className="object-cover" />
      <Caption words={["you", "just", "look", "up"]} />
    </Stage>
  );
}

const reels = [
  { title: "The last hour", length: "38.4 s", hook: "Nobody tells you the last hour is the best part.", why: "Opens on a strong line and ends on the payoff.", score: 92, checked: true },
  { title: "Turning back", length: "24.1 s", hook: "Honestly, I almost turned back.", why: "Honest and short, it works without the rest.", score: 84, checked: true },
  { title: "Coffee at the top", length: "31.0 s", hook: "Anyway, the coffee at the top was terrible.", why: "Funny, and it ends on a laugh.", score: 71, checked: false },
  { title: "What's in the bag", length: "1:12", hook: "People always ask what I carry up there.", why: "Useful, but over a minute once cut.", score: 58, checked: false, long: true },
];

function Checkbox({ on }: { on: boolean }) {
  return (
    <span className={`flex size-4 shrink-0 items-center justify-center rounded-[4px] ${on ? "bg-accent-strong" : "border border-white/25 bg-white/[0.07]"}`}>
      {on && (<Check size={10} strokeWidth={3} />
      )}
    </span>
  );
}

function ScoreBars({ lit }: { lit: number }) {
  return (
    <span className="flex h-3 shrink-0 items-end gap-[2px]">
      {[5, 8, 11].map((h, i) => (
        <span key={h} className={`w-[3px] rounded-[1px] ${i < lit ? "bg-fg/85" : "bg-white/20"}`} style={{ height: h }} />
      ))}
    </span>
  );
}

function ReelList() {
  return (
    <div className="app-pane flex flex-col overflow-hidden" style={{ height: TIMELINE_H }}>
      <div className="flex min-h-11 shrink-0 items-center gap-x-2 px-3 py-2">
        <h2 className="text-[13px] font-semibold">Reels</h2>
        <span className="text-[13px] tabular-nums text-muted">4 · 2 checked</span>
        <span className="flex h-7 items-center gap-1.5 px-2 text-[12px] font-medium text-accent">
          <Icon i={Sparkles} size={14} />
          Find again
        </span>
        <div className="ml-auto flex items-center gap-2">
          <span className={`flex h-7 items-center gap-1.5 rounded-full px-3 text-[12px] font-medium ${SECONDARY}`}>
            Each reel gets <span className="text-muted">all</span>
            <Icon i={ChevronDown} size={14} className="text-muted" />
          </span>
          <span className="text-[12px] text-muted">9:16</span>
          <Seg items={["Center crop", "Blurred background"]} on={0} className="w-[248px]" />
          <span className="app-prominent flex h-8 items-center rounded-full px-3.5 text-[13px] font-medium">Make 2 reels</span>
        </div>
      </div>
      <div className="grid min-h-0 flex-1 auto-rows-min grid-cols-4 gap-2 p-2 pt-0">
        {reels.map((r, i) => (
          <div
            key={r.title}
            className={`flex gap-3 rounded-xl p-2.5 ${i === 0 ? "bg-raised shadow-[inset_0_0_0_2px_var(--color-accent)]" : "bg-white/[0.055] shadow-[inset_0_0_0_1px_rgb(255_255_255/0.06)]"}`}
          >
            <span className="flex h-[100px] w-14 shrink-0 items-center justify-center rounded-[7px] border border-dashed border-white/15 text-muted">
              <Icon i={Film} size={14} />
            </span>
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <div className="flex items-center gap-2">
                <Checkbox on={r.checked} />
                <span className="min-w-0 flex-1 truncate text-[13px] font-semibold">{r.title}</span>
                <span className={`flex shrink-0 items-center gap-1 text-[12px] tabular-nums ${r.long ? "text-warn" : "text-muted"}`}>
                  {r.long && <Icon i={AlertTriangle} size={12} />}
                  {r.length}
                </span>
              </div>
              <p className="line-clamp-2 text-[13px] leading-[18px] text-fg/90">“{r.hook}”</p>
              <p className="line-clamp-2 text-[12px] leading-4 text-muted">{r.why}</p>
              <div className="mt-auto flex items-center gap-2 pt-1">
                <span className="flex flex-1 items-center gap-1.5 text-[12px] tabular-nums text-muted">
                  <ScoreBars lit={r.score >= 75 ? 3 : r.score >= 50 ? 2 : 1} />
                  {r.score}
                </span>
                <span className="flex h-6 items-center px-2 text-[12px] font-medium text-muted">Reject</span>
              </div>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

// ---- Cover ----------------------------------------------------------------------------------------------------

const frames = [
  ["reel-hike", "00:08.2", "Sharp, well lit"],
  ["tile-3", "00:17.0", "Sharp, well lit"],
  ["tile-1", "00:01.6", "Sharp, well lit"],
  ["tile-4", "00:24.6", "Sharp, well framed"],
  ["reel-hike", "00:11.4", "Well lit"],
  ["tile-3", "00:19.6", "Well lit"],
] as const;

function CoverFrames({ sizes }: { sizes: Sizes }) {
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-white/[0.07] pl-4 pr-2">
        <h2 className="text-[13px] font-semibold">Frames</h2>
        <span className="flex h-7 items-center gap-1 px-2 text-[12px] font-medium text-accent">
          <Icon i={Sparkles} size={13} />
          Make it with AI
        </span>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-hidden pl-4 pr-[26px] pt-3">
        <span className={`flex h-8 shrink-0 items-center justify-center gap-1.5 rounded-lg text-[13px] font-medium ${SECONDARY}`}>
          <Icon i={ScanFace} size={15} />
          Pick again
        </span>
        <div className="grid grid-cols-3 gap-x-2 gap-y-3">
          {frames.map(([image, at, why], i) => (
            <div key={at} className="flex min-w-0 flex-col gap-1">
              <div className={`relative aspect-[9/16] overflow-hidden rounded-[10px] border ${i === 0 ? "border-accent shadow-[0_0_0_1px_var(--color-accent)]" : "border-white/[0.08]"}`}>
                <Image src={`/media/${image}.jpg`} alt="" fill sizes={sizes(110)} className="object-cover" />
                <span className="absolute bottom-1 right-1 rounded bg-black/60 px-1 text-[11px] leading-4 tabular-nums">{at}</span>
                {i === 0 && (
                  <span className="absolute right-1 top-1 flex size-4 items-center justify-center rounded-full bg-accent-strong shadow-[0_1px_2px_rgb(0_0_0/0.5)]">
                    <Check size={10} strokeWidth={3} />
                  </span>
                )}
              </div>
              <span className={`truncate text-[11px] leading-[14px] ${i === 0 ? "text-fg" : "text-muted"}`}>{why}</span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

// The cover as it exports: the hook in Outlined, 170 px Anton with a 14 px black outline, behind the hikers.
const COVER_TOP = Math.round(FRAME_H * 0.575);

function CoverPreview({ sizes }: { sizes: Sizes }) {
  return (
    <Stage
      over={
        <div className="absolute inset-x-[24px]" style={{ top: COVER_TOP - 8, height: Math.round(170 * PT) + 14 }}>
          <SelectionBox text />
        </div>
      }
      bar={
        <ModeBar>
          <span className="text-[13px] tabular-nums">
            <span className="text-muted">Frame </span>
            <span className="font-medium">00:08.20</span>
          </span>
          <Seg items={["9:16 Cover", "16:9 YouTube"]} on={0} className="w-[200px]" />
          <span />
        </ModeBar>
      }
    >
      <Image src="/media/reel-hike.jpg" alt="" fill sizes={sizes(FRAME_W)} className="object-cover" />
      <div className="app-outline absolute inset-x-0 text-center font-anton leading-none text-white" style={{ top: COVER_TOP, fontSize: 170 * PT, ["--outline" as string]: `${14 * PT * 2}px` }}>
        MORNING RUN
      </div>
    </Stage>
  );
}

// The cover's hook, selected: its words, the three cover looks, Behind person and its style (cover/CoverInspector.tsx).
const coverLooks = [
  ["Big", "font-anton text-[26px] text-white", "0px"],
  ["Yellow box", "rounded px-1 bg-[#ffe14d] text-[16px] font-bold text-[#111]", "0px"],
  ["Outlined", "app-outline font-anton text-[20px] text-white", "2px"],
] as const;

function CoverInspector() {
  return (
    <>
      <InspectorHeader i={Type} title="Text" detail="On the 9:16 cover" actions={[Copy, Trash]} />
      <div className="flex min-h-0 flex-1 flex-col gap-2.5 overflow-hidden p-2.5 pb-0">
        <Section>
          <span className="h-[52px] rounded-lg border border-white/[0.08] bg-white/[0.055] px-2.5 py-2 text-[13px] leading-[18px]">MORNING RUN</span>
          <div className="grid grid-cols-3 gap-2">
            {coverLooks.map(([name, look, outline]) => (
              <div key={name} className="flex flex-col gap-1.5">
                <span className="flex aspect-[4/3] items-center justify-center overflow-hidden rounded-[10px] border border-white/[0.08] bg-[#5c5c63]">
                  <span className={`leading-6 ${look}`} style={{ ["--outline" as string]: outline }}>
                    Aa
                  </span>
                </span>
                <span className="text-[11px] text-muted">{name}</span>
              </div>
            ))}
          </div>
          <div className="flex min-h-6 items-center justify-between gap-2 text-[13px]">
            Behind person
            <span className="relative h-5 w-[34px] shrink-0 rounded-full bg-accent-strong">
              <span className="absolute right-0.5 top-0.5 size-4 rounded-full bg-white shadow-[0_1px_2px_rgb(0_0_0/0.28)]" />
            </span>
          </div>
        </Section>
        <Section>
          <Labelled label="Font">
            <Font value="Anton Regular" face="font-anton" />
          </Labelled>
          <SizeRow at={0.55} value="170" />
          <ColorRow />
          <CaseRow />
        </Section>
      </div>
      <More title="More style" inside="Outline, box, shadow, spacing" />
    </>
  );
}

// ---- Export ---------------------------------------------------------------------------------------------------

const FIELD = "flex h-8 items-center rounded-lg border border-white/[0.08] bg-white/[0.045] px-2.5 text-[13px]";

function ExportSelect({ value }: { value: string }) {
  return (
    <span className={`${FIELD} justify-between`}>
      {value}
      <Icon i={ChevronDown} size={14} className="text-muted" />
    </span>
  );
}

// The Export dialog on the Reels & TikTok preset. About 16 MB is the app's estimate for 28.6 s at 1080 × 1920, 30 fps,
// Balanced.
function ExportDialog({ sizes }: { sizes: Sizes }) {
  const rows: [string, React.ReactNode][] = [
    [
      "File name",
      <span key="n" className={FIELD}>
        Morning run<span className="text-muted">.mp4</span>
      </span>,
    ],
    [
      "Save to",
      <span key="s" className="flex gap-4">
        <span className={`${FIELD} flex-1 gap-2`}>
          <Icon i={Folder} className="text-muted" />
          Movies
          <span className="font-timecode text-[12px] text-muted">~/Movies</span>
        </span>
        <span className={`flex h-8 items-center rounded-lg px-3 text-[13px] font-medium ${SECONDARY}`}>Change…</span>
      </span>,
    ],
    ["Range", <Seg key="g" items={["Whole video", "Part"]} on={0} />],
    ["Preset", <ExportSelect key="p" value="Reels & TikTok" />],
    ["Resolution", <Seg key="r" items={["720p", "1080p", "1440p", "4K"]} on={1} />],
    ["Frame rate", <Seg key="f" items={["24", "25", "30", "50", "60"]} on={2} />],
    ["Format", <ExportSelect key="m" value="MP4 · H.264 · AAC" />],
    ["Quality", <Seg key="q" items={["Smaller", "Balanced", "Best"]} on={1} />],
  ];
  return (
    <div className="absolute inset-0 flex items-center justify-center bg-black/70">
      <div className="app-dialog w-[600px] rounded-[16px]">
        <div className="flex items-center justify-between pb-3 pl-5 pr-4 pt-4">
          <span className="text-[16px] font-semibold tracking-[-0.015em]">Export video</span>
          <IconBtn i={X} className="size-7 text-fg" />
        </div>
        <div className="flex items-center gap-3.5 px-5">
          <span className="relative h-[63px] w-28 shrink-0 overflow-hidden rounded-lg">
            <Image src="/media/reel-hike.jpg" alt="" fill sizes={sizes(112)} className="object-cover object-[50%_58%]" />
          </span>
          <span className="flex flex-col gap-1">
            <span className="text-[14px] font-semibold">Morning run</span>
            <span className="text-[12px] tabular-nums text-muted">00:28.60 · 9:16 · 4 clips, captions, audio</span>
          </span>
        </div>
        <Seg items={["Video", "Audio", "Timeline", "Cover", "Recap"]} on={0} className="mx-5 mb-4 mt-4" />
        <div className="grid grid-cols-[112px_minmax(0,1fr)] items-center gap-y-3.5 border-t border-white/[0.08] px-5 py-5">
          {rows.map(([label, control]) => (
            <Fragment key={label}>
              <span className="text-[13px] text-muted">{label}</span>
              {control}
              {label === "Preset" && (
                <span className="col-start-2 -my-1 flex items-center gap-1.5 text-[12px] text-muted">
                  <Icon i={AudioLines} size={14} />
                  Loudness up to −14 LUFS; music stays as far under speech
                </span>
              )}
            </Fragment>
          ))}
        </div>
        <div className="flex items-center justify-between gap-3 border-t border-white/[0.08] px-5 py-3">
          <span className="flex flex-col gap-0.5 tabular-nums">
            <span className="text-[13px] font-semibold">About 16 MB</span>
            <span className="text-[12px] text-muted">1080 × 1920 · 28.6 s video</span>
          </span>
          <div className="flex gap-2">
            <span className={`${PILL} px-4 font-medium ${SECONDARY}`}>Cancel</span>
            <span className={`${PILL} app-prominent px-[18px] font-semibold`}>
              <Icon i={ArrowUpFromLine} size={15} />
              Export
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}

// ---- The window -----------------------------------------------------------------------------------------------

export function EditorMock({ focus = "edit", framed = false }: { focus?: EditorFocus; framed?: boolean }) {
  // Image sizes in the page's space, where the window is drawn at SCALE.
  const sizes: Sizes = (w) => (framed ? viewSizes : fitSizes)(Math.ceil(w * SCALE), MOCK_W);
  const reels = focus === "reels";
  const cover = focus === "cover";

  return (
    <div className="relative overflow-hidden rounded-[14px] text-left text-fg ring-1 ring-white/10" style={{ width: MOCK_W, height: MOCK_H }}>
      <div className="relative flex origin-top-left flex-col bg-window text-[13px] leading-[1.25] [font-feature-settings:normal]" style={{ width: 1440, height: 900, transform: `scale(${SCALE})` }}>
        <TopBar focus={focus} />
        <div className="flex min-h-0 flex-1 gap-1.5 px-2">
          {reels || cover ? (
            <div className="app-pane flex shrink-0 flex-col overflow-hidden" style={{ width: RAIL_W + 6 + LIBRARY_W }}>
              {reels ? <ReelTrim /> : <CoverFrames sizes={sizes} />}
            </div>
          ) : focus === "captions" ? (
            <CaptionsTab />
          ) : (
            <MediaTab sizes={sizes} />
          )}
          {reels ? <ReelPreview sizes={sizes} /> : cover ? <CoverPreview sizes={sizes} /> : <Preview focus={focus} sizes={sizes} />}
          {!reels && (
            <div className="app-pane flex shrink-0 flex-col overflow-hidden" style={{ width: INSPECTOR_W }}>
              {cover ? <CoverInspector /> : focus === "captions" ? <CaptionInspector sizes={sizes} /> : <VideoInspector sizes={sizes} />}
            </div>
          )}
        </div>
        <div className="shrink-0 px-2 pb-2 pt-1.5">{reels ? <ReelList /> : <Timeline focus={focus} sizes={sizes} />}</div>
        {focus === "export" && <ExportDialog sizes={sizes} />}
      </div>
    </div>
  );
}
