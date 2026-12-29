import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Loader2 } from "lucide-react";
import { useWindowSize } from "../../lib/dock";
import type { Attachment } from "../../lib/agent";
import { lookAround, openVideos, pickVideo, sendFromPhone, skipIntro, useIntro } from "../../lib/intro";
import { MARGIN, usePanes } from "../../lib/layout";
import { useWelcome } from "../../lib/welcome";
import { useWindowButtons } from "../../lib/window";
import { Button, trapTab } from "../ui";
import { SkipButton, introPanes } from "./IntroEditor";

/** The pieces of a finished edit, in seconds, for the empty timeline to show what will be there. */
const PIECES = [5.2, 5.4, 5.8, 4.9, 5.4, 4.5, 4.8];
const RULER_S = 48;

type Dragged = { name: string; x: number; y: number; preview: string | null };

/** The file dragged over the window, with its picture once it is read. */
function useDragged() {
  const [dragged, setDragged] = useState<Dragged | null>(null);
  useEffect(() => {
    let picture: string | null = null;
    let name = "";
    const off = getCurrentWebview().onDragDropEvent(({ payload: p }) => {
      const k = window.devicePixelRatio || 1;
      if (p.type === "leave") return setDragged(null);
      if (p.type === "drop") {
        setDragged(null);
        return openVideos(p.paths);
      }
      if (p.type === "enter") {
        const path = p.paths[0] ?? "";
        name = path.split(/[\\/]/).pop() ?? "";
        picture = null;
        const mine = name;
        invoke<Attachment>("agent_attach_file", { path }).then(
          (file) => {
            if (mine !== name) return;
            picture = file.preview ?? null;
            setDragged((d) => d && { ...d, preview: picture });
          },
          () => {},
        );
      }
      setDragged({ name, x: p.position.x / k, y: p.position.y / k, preview: picture });
    });
    return () => void off.then((unlisten) => unlisten());
  }, []);
  return dragged;
}

/** What the timeline will hold, dashed: captions over the pieces of the video, under a ruler. */
function EmptyTimeline({ width, height }: { width: number; height: number }) {
  const pps = Math.max(1, width - 14) / RULER_S;
  const mainH = Math.max(56, Math.min(170, height - 30 - 42 - 24));
  const starts = PIECES.map((_, i) => PIECES.slice(0, i).reduce((a, b) => a + b, 0));
  const dashed = (x: number, y: number, w: number, h: number, fill: string, stroke: string) => <rect key={`${x} ${y}`} x={x} y={y} width={w} height={h} rx={6} fill={fill} stroke={stroke} strokeWidth={1.25} strokeDasharray="5 5" />;
  return (
    <svg aria-hidden width={width + 20} height={Math.max(0, height)} className="absolute top-0 left-[133px]">
      {Array.from({ length: RULER_S / 5 + 1 }, (_, i) => i * 5)
        .filter((s) => s < RULER_S)
        .map((s) => (
          <g key={s} transform={`translate(${20 + s * pps} 0)`}>
            <text x={0} y={13} textAnchor="middle" className="timecode fill-muted text-[11px] font-medium">{`00:${String(s).padStart(2, "0")}`}</text>
            <rect x={0} y={18} width={1} height={8} fill="rgb(255 255 255 / .3)" />
            {[1, 2, 3, 4].map((n) => s + n <= RULER_S && <rect key={n} x={n * pps} y={22} width={1} height={4} fill="rgb(255 255 255 / .15)" />)}
          </g>
        ))}
      <rect x={13} y={30} width={width} height={36} rx={6} fill="#18181b" />
      <rect x={13} y={72} width={width} height={mainH} rx={6} fill="#18181b" />
      {PIECES.map((s, i) => dashed(20.6 + starts[i] * pps + (i ? 1 : 0), 30.6, s * pps - 3, 34.8, "rgb(75 58 128 / .25)", "#b9a3f0"))}
      {PIECES.map((s, i) => dashed(20.6 + starts[i] * pps + (i ? 1 : 0), 72.6, s * pps - 3, mainH - 1.2, "rgb(255 255 255 / .03)", "rgb(255 255 255 / .25)"))}
    </svg>
  );
}

/** The first step: a video of the person talking, dropped anywhere, opened or sent from the phone. */
export default function IntroStart() {
  const win = useWindowSize();
  const saved = usePanes();
  const panes = introPanes(win, saved, { library: false, ai: false });
  const opening = useIntro((s) => s.opening);
  const dragged = useDragged();
  const buttonsInBar = useWindowButtons((s) => s.inBar);
  const root = useRef<HTMLDivElement>(null);
  const [wait] = useState(() => (useWelcome.getState().open ? 420 : 0));
  useEffect(() => {
    root.current?.focus({ preventScroll: true });
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.querySelector("dialog[open], [aria-modal='true']:not([data-intro-start]), [role=menu]")) return;
      e.preventDefault();
      e.stopPropagation();
      skipIntro();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const short = win.h <= 720;
  const toolbar = short ? 44 : 56;
  const area = { left: panes.left, top: 60, width: win.w - panes.left - panes.right, height: win.h - 60 - 6 - panes.timeline - MARGIN };
  return (
    <div ref={root} tabIndex={-1} data-exit data-intro-start role="dialog" aria-modal="true" aria-labelledby="intro-start" onKeyDown={trapTab} className="fixed inset-0 z-[65] bg-bg outline-none">
      <header data-tauri-drag-region="deep" className={`flex h-[60px] items-center justify-end px-2 ${buttonsInBar ? "pl-[92px]" : ""}`}>
        <SkipButton />
      </header>
      <div className={`absolute flex flex-col justify-center gap-7 rounded-2xl px-[52px] transition-colors duration-200 ease-out ${dragged ? "bg-accent/[.08]" : ""}`} style={area}>
        <svg aria-hidden className="pointer-events-none absolute inset-0 h-full w-full">
          <rect x={1} y={1} width={area.width - 2} height={area.height - 2} rx={16} fill="none" strokeWidth={2} strokeDasharray="9 7" className={`transition-[stroke] duration-200 ease-out ${dragged ? "stroke-accent" : "stroke-white/20"}`} />
        </svg>
        <div className="flex flex-col gap-3">
          <h1 id="intro-start" style={{ animationDelay: `${wait}ms` }} className={`intro-rise max-w-[10.3em] font-bold text-fg ${area.width < 640 ? "text-[34px] leading-[1.08] tracking-[-1.3px]" : "text-[42px] leading-[1.06] tracking-[-1.8px]"}`}>
            Start with a video of you talking
          </h1>
          <p style={{ animationDelay: `${wait + 40}ms` }} className="intro-rise max-w-[400px] text-[16px] leading-6 text-muted max-[1100px]:text-[14px] max-[1100px]:leading-[21px]">Drop it anywhere. A minute from your phone is enough, and the original file is never changed.</p>
        </div>
        <div style={{ animationDelay: `${wait + 80}ms` }} className="intro-rise flex flex-wrap gap-2.5">
          <Button variant="primary" pill disabled={opening} disabledReason="Your video is opening" onClick={() => void pickVideo()} className="h-11 px-[22px] text-[15px] font-semibold!">
            {opening && <Loader2 size={16} className="animate-spin" />}
            {opening ? "Opening your video" : "Open a video"}
          </Button>
          <Button pill disabled={opening} disabledReason="Your video is opening" onClick={sendFromPhone} className="h-11 px-[18px] text-[15px]">
            Send from your phone
          </Button>
        </div>
      </div>
      <section aria-label="Timeline" className="pane absolute right-2 bottom-2 left-2 overflow-hidden bg-well!" style={{ height: panes.timeline }}>
        <div className="flex items-center justify-between border-b border-white/[.07] pr-[11px] pl-[30px]" style={{ height: toolbar }}>
          <p className="text-[18px] font-bold tracking-[-0.5px] text-fg">Your edit will appear here</p>
          <Button pill disabled={opening} disabledReason="Your video is opening" onClick={lookAround} className={`${short ? "h-8" : "h-9"} px-4 text-[13px]`}>
            No video yet? Look around
          </Button>
        </div>
        <div className="relative mt-1 h-full">
          <EmptyTimeline width={win.w - 16 - 147 - 12} height={panes.timeline - toolbar - 5} />
        </div>
      </section>
      {dragged && (
        <div aria-hidden className="pointer-events-none fixed top-0 left-0 z-10" style={{ transform: `translate(${dragged.x - 230}px, ${dragged.y - 124}px) rotate(5deg)` }}>
          <div className="scrim-in relative flex h-[169px] w-[300px] items-end overflow-hidden rounded-xl border-2 border-white bg-panel p-2.5 shadow-[0_22px_44px_rgb(0_0_0/.7)]">
            {dragged.preview && <img src={dragged.preview} alt="" className="absolute inset-0 h-full w-full object-cover" />}
            <span className="relative max-w-full truncate rounded-[7px] bg-black/70 px-[9px] py-[5px] text-[13px] font-semibold text-white">{dragged.name}</span>
          </div>
        </div>
      )}
    </div>
  );
}
