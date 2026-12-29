import { memo, useLayoutEffect, useRef, type KeyboardEvent, type ReactNode } from "react";
import { Captions, Clapperboard, Music2, Plus } from "lucide-react";
import { move as glide } from "../../lib/glide";
import { TURN_MS, toggleKept, type Step } from "../../lib/intro";
import { cutPause, pauseLabel, type Pause } from "../../lib/nextMove";
import { openLibrary, useEditor } from "../../lib/store";
import { useSounds } from "../../lib/sounds";
import { US } from "../../lib/time";
import { fitWords } from "../timeline/ClipView";
import type { CaptionGhost } from "../../lib/types";

/** What the timeline draws before anybody made it. Nothing here is part of the project (src/lib/nextMove.ts). */

/** A dashed outline drawn in SVG: CSS draws the dashes of a border differently in each webview. */
function Outline({ width, height, stroke, line, radius, dash = "5 4", className = "" }: { width: number; height: number; stroke: string; line: number; radius: number; dash?: string; className?: string }) {
  const inset = line / 2;
  return (
    <svg aria-hidden width={width} height={height} className={`pointer-events-none absolute inset-0 ${className}`}>
      <rect x={inset} y={inset} width={Math.max(0, width - line)} height={Math.max(0, height - line)} rx={radius - inset} fill="none" stroke={stroke} strokeWidth={line} strokeDasharray={dash} />
    </svg>
  );
}

/** Uncovers what is in it from the playhead's side when it first shows, by moving two boxes against each other. */
function Reveal({ from, delay, children }: { from: "left" | "right"; delay: number; children: ReactNode }) {
  const outer = useRef<HTMLSpanElement>(null);
  const inner = useRef<HTMLSpanElement>(null);
  const first = useRef({ from, delay });
  useLayoutEffect(() => {
    const side = first.current.from === "left" ? -101 : 101;
    const timing = { duration: 420, delay: first.current.delay };
    glide(outer.current, [{ transform: `translateX(${side}%)` }, { transform: "none" }], timing);
    glide(inner.current, [{ transform: `translateX(${-side}%)` }, { transform: "none" }], timing);
  }, []);
  return (
    <span ref={outer} className="absolute inset-0 overflow-hidden">
      <span ref={inner} className="absolute inset-0">
        {children}
      </span>
    </span>
  );
}

const SHUT = "\u2212";
const lengthOf = (p: Pause) => `${SHUT}${((p.endUs - p.startUs) / US).toFixed(1)} s`;

/** ←/→, Home and End move between the pauses, one of which is the stop for Tab; Space keeps one or marks it again. */
function onPauseKey(e: KeyboardEvent<HTMLElement>) {
  const all = [...e.currentTarget.querySelectorAll<HTMLElement>("[data-pause-button]")];
  const i = all.indexOf(e.target as HTMLElement);
  const to = { ArrowLeft: all[i - 1], ArrowRight: all[i + 1], Home: all[0], End: all[all.length - 1] }[e.key];
  if (i < 0 || !["ArrowLeft", "ArrowRight", "Home", "End", " "].includes(e.key)) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === " ") (e.target as HTMLElement).click();
  else if (to) {
    all.forEach((el) => (el.tabIndex = el === to ? 0 : -1));
    to.focus();
    to.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
}

/**
 * The pauses over the main track. In the intro (`step`) the one the next move is about is bright and breathes; once the rest
 * goes in one move all are bright and a click keeps one. Outside it each has a button that cuts it.
 */
export const PauseGhosts = memo(function PauseGhosts({ pauses, kept, next, step, zoom, height, sound, visible, locked, playheadUs }: { pauses: Pause[]; kept: string[]; next: string | null; step: Step | null; zoom: number; height: number; /** Height of the clips' sound strip. */ sound: number; visible: [number, number]; locked: string | null; /** Where the outlines uncover from. */ playheadUs: number }) {
  const choosing = step === "rest" && !locked;
  const shown = pauses.filter((p) => (p.endUs / US) * zoom >= visible[0] && (p.startUs / US) * zoom <= visible[1]);
  const stop = shown.find((p) => !kept.includes(p.key))?.key ?? shown[0]?.key;
  return (
    <div role={choosing ? "group" : "list"} aria-label="Pauses Nuzky would cut" onKeyDown={choosing || !step ? onPauseKey : undefined} className="pointer-events-none absolute inset-0 z-[12]">
      {shown.map((p, i) => {
        const x = (p.startUs / US) * zoom + 1;
        const width = Math.max(3, ((p.endUs - p.startUs) / US) * zoom - 2);
        const keeps = kept.includes(p.key);
        const bright = step === null ? false : step === "rest" || step === "trim" || step === "split" ? step === "rest" || p.key === next : i === 0;
        const label = pauseLabel(p, keeps ? "stays" : "will be cut");
        const [near, line] = keeps ? [false, null] : bright ? [true, { line: 2, stroke: "#ffffff" }] : [false, { line: 1.25, stroke: "rgb(255 255 255 / 0.5)" }];
        return (
          <div
            key={p.key}
            role={choosing ? "checkbox" : "listitem"}
            aria-checked={choosing ? !keeps : undefined}
            aria-label={label}
            title={choosing ? (keeps ? "Cut this pause too" : "Keep this pause") : undefined}
            data-pause={p.key}
            data-pause-button={choosing || undefined}
            data-kept={keeps || undefined}
            tabIndex={choosing ? (p.key === stop ? 0 : -1) : undefined}
            onPointerDown={choosing ? (e) => e.stopPropagation() : undefined}
            onClick={choosing ? () => toggleKept(p.key) : undefined}
            className={`absolute inset-y-0 rounded-[4px] outline-offset-2 ${choosing ? "pointer-events-auto cursor-pointer" : ""}`}
            style={{ left: x, width }}
          >
            <Reveal from={p.startUs >= playheadUs ? "left" : "right"} delay={Math.min(i, 8) * 70}>
              <span className={`absolute inset-0 rounded-[4px] transition-colors duration-200 ease-out ${keeps ? "bg-transparent" : near ? "bg-[#060607]/85" : "bg-[#060607]/70"}`} />
              {line && <Outline width={width} height={height} radius={4} {...line} className={step === "split" && p.key === next ? "intro-breathe" : ""} />}
              {!keeps && step !== null && width > 40 && height > 40 && (
                <span className={`tabular absolute inset-0 flex items-center justify-center text-[12px] font-semibold whitespace-nowrap ${bright ? "text-white" : "text-[#c9c9cf]"}`}>{lengthOf(p)}</span>
              )}
            </Reveal>
            {keeps && (
              <span className="menu-in absolute left-1/2 -ml-5 flex h-[22px] w-10 items-center justify-center rounded-[6px] bg-raised text-[12px] font-semibold text-fg" style={{ bottom: Math.max(2, sound / 2 - 11) }}>
                Kept
              </span>
            )}
            {step === null && !locked && (
              <button
                type="button"
                aria-label={`Cut the ${label.toLowerCase().replace(/, will be cut$/, "")}`}
                title={`Cut this pause (${((p.endUs - p.startUs) / US).toFixed(1)} s)`}
                data-pause-button
                tabIndex={p.key === stop ? 0 : -1}
                onPointerDown={(e) => e.stopPropagation()}
                onClick={() => void cutPause(p)}
                className="tabular pointer-events-auto absolute top-1/2 left-1/2 flex h-[22px] min-w-[22px] -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-[6px] bg-black/75 px-1.5 text-[11px] font-semibold whitespace-nowrap text-fg transition-colors duration-[120ms] hover:bg-raised"
              >
                {width > 52 ? lengthOf(p) : SHUT}
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
});

/** The part of the main track Nuzky has not listened to yet. */
export function Unheard({ x, width }: { x: number; width: number }) {
  if (width < 2) return null;
  return <div aria-hidden className="pointer-events-none absolute inset-y-0 z-[11] rounded-r-[6px] bg-[#060607]/65" style={{ left: x, width }} />;
}

/** How much shorter the video got, where the rest of it was. */
export function Shorter({ x, width, height, us }: { x: number; width: number; height: number; us: number }) {
  if (width < 8 || us < 50_000) return null;
  const s = us / US;
  return (
    <div data-shorter className="pointer-events-none absolute inset-y-0 flex origin-right items-center justify-center" style={{ left: x, width }}>
      <Outline width={width} height={height} radius={6} line={1.25} dash="5 5" stroke="rgb(255 255 255 / 0.22)" />
      {width > 90 && <span className="tabular truncate px-2 text-[13px] font-semibold text-muted">{`${s >= 100 ? Math.round(s) : Number(s.toFixed(1))} s shorter`}</span>}
    </div>
  );
}

/** A track's name in the intro, without the switches it gets in the whole editor. */
export function PlainHeader({ kind, width }: { kind: "main" | "captions" | "music"; width: number }) {
  const [Icon, name] = { main: [Clapperboard, "Main"], captions: [Captions, "Captions"], music: [Music2, "Music"] }[kind] as [typeof Clapperboard, string];
  return (
    <div className="sticky left-0 z-[47] flex shrink-0 items-center gap-[9px] bg-well pr-2 pl-[13px] text-[13px] font-medium text-fg" style={{ width }}>
      <Icon size={16} aria-hidden className="shrink-0 text-[#c4c4ca]" /> {name}
    </div>
  );
}

/** The narrowest a waiting caption is drawn, in px, so its words can be read. */
const READABLE = 48;
/** Around the words of one. */
const TEXT_PAD = 10;

/** Captions too narrow to read, or for their first word, are drawn as one with the nearer neighbour; the ones made later stay as they are. */
function readable(captions: CaptionGhost[], zoom: number): CaptionGhost[] {
  const wide = (c: CaptionGhost) => {
    const width = ((c.endUs - c.startUs) / US) * zoom - 2;
    return width >= READABLE && fitWords(c.text, width - TEXT_PAD) !== null;
  };
  const joined = (a: CaptionGhost, b: CaptionGhost) => ({ startUs: a.startUs, endUs: b.endUs, text: `${a.text} ${b.text}`.trim() });
  const out: CaptionGhost[] = [];
  let open: CaptionGhost | null = null;
  captions.forEach((c, i) => {
    const now: CaptionGhost = open ? joined(open, c) : c;
    open = null;
    if (wide(now)) return void out.push(now);
    const [before, next] = [out.at(-1), captions[i + 1]];
    if (next && (!before || next.startUs - now.endUs <= now.startUs - before.endUs)) open = now;
    else if (before) out[out.length - 1] = joined(before, now);
    else out.push(now);
  });
  return out;
}

/** The captions the words would get, over the main track; without words yet, one for each piece of the video. */
export const CaptionGhosts = memo(function CaptionGhosts({ captions, pieces, zoom, height, visible, turning }: { captions: CaptionGhost[] | null; pieces: { startUs: number; endUs: number }[]; zoom: number; height: number; visible: [number, number]; /** They turn into real ones. */ turning: boolean }) {
  const list: CaptionGhost[] = captions ? readable(captions, zoom) : pieces.map((p) => ({ ...p, text: "" }));
  const words = list.reduce((n, c) => n + Math.max(1, c.text.split(" ").length), 0);
  let said = 0;
  return (
    <div role="list" aria-label={captions ? "Captions waiting for a style" : "Captions on their way"} className="pointer-events-none absolute inset-0">
      {list.map((c, i) => {
        const x = (c.startUs / US) * zoom + 1;
        const width = Math.max(3, ((c.endUs - c.startUs) / US) * zoom - 2);
        const first = said;
        said += Math.max(1, c.text ? c.text.split(" ").length : 0);
        if (x + width < visible[0] || x > visible[1]) return null;
        const parts = (fitWords(c.text, width - TEXT_PAD) ?? "").split(" ").filter(Boolean);
        const when = (n: number) => (turning ? { animation: `intro-word 160ms ease-out ${Math.round((n / Math.max(1, words)) * (TURN_MS - 200))}ms forwards` } : undefined);
        return (
          <div key={i} role="listitem" aria-label={c.text || "Caption"} className="absolute inset-y-0" style={{ left: x, width }}>
            <Reveal from="left" delay={Math.min(i, 12) * 35}>
              <span className="absolute inset-0 rounded-[6px] bg-clip-captions/25" />
              {turning && <span className="absolute inset-0 rounded-[6px] bg-clip-captions opacity-0" style={when(first)} />}
              <Outline width={width} height={height} radius={6} line={1.25} stroke="#b9a3f0" />
              <span className="absolute inset-0 flex items-center overflow-hidden px-[5px] text-[11px] whitespace-pre text-[#d8ccf7]">
                {parts.map((word, n) => (
                  <span key={n} style={turning ? { ...when(first + n), "--to": "#ffffff" } as React.CSSProperties : undefined} className={turning ? "[animation-name:intro-word-said]!" : undefined}>
                    {n > 0 ? ` ${word}` : word}
                  </span>
                ))}
              </span>
            </Reveal>
          </div>
        );
      })}
    </div>
  );
});

/** The empty lane for a song, which a click fills from the free music. */
export function SongLane({ width, height, locked }: { width: number; height: number; locked: string | null }) {
  return (
    <button
      type="button"
      data-song-lane
      aria-label="Add a song. It gets quieter whenever you talk."
      title={locked ?? "Open free music in Audio"}
      aria-disabled={!!locked || undefined}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={() => {
        if (locked) return;
        useEditor.getState().seek(0);
        useSounds.setState({ tab: "music" });
        openLibrary("audio");
      }}
      className="group absolute inset-y-0 left-0 rounded-[7px] text-left aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
      style={{ width }}
    >
      <span className="absolute inset-0 rounded-[7px] bg-clip-audio/55 transition-colors duration-[120ms] group-hover:bg-clip-audio" />
      <Outline width={width} height={height} radius={7} line={1.25} stroke="#8fd9b4" />
      <span className="sticky left-[153px] inline-flex h-full max-w-full items-center gap-3 px-3.5 text-[13px] font-semibold text-clip-audio-fg">
        <Plus size={15} aria-hidden className="shrink-0 text-clip-audio-icon" />
        {width > 380 && <span className="truncate">A song goes here. It gets quieter whenever you talk.</span>}
        {width <= 380 && width > 90 && <span className="truncate">Song</span>}
      </span>
    </button>
  );
}

