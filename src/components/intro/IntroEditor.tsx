import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { Sparkles } from "lucide-react";
import { useAgent } from "../../lib/agent";
import { DOCK_DEFAULT, DOCK_MIN, dockMax, useWindowSize } from "../../lib/dock";
import { fadeLeft, finishMotion, ease, GLIDE_MS, LEAVE_MS, lessMotion, move as glide, useGlide } from "../../lib/glide";
import { aiShows, cutRest, showIntroAi, skipIntro, useIntro, useMove } from "../../lib/intro";
import { GAP, MARGIN, RAIL, TOP_CAPSULE, paneLayout, topBar, usePanes } from "../../lib/layout";
import { projectDuration, useEditor } from "../../lib/store";
import { US, formatLength } from "../../lib/time";
import { useWindowButtons } from "../../lib/window";
import { AiPanel } from "../ai/AiPanel";
import { Button } from "../ui";

/** The narrowest preview of the intro while the panes beside it are not there yet. */
const PREVIEW = 560;

/** The places of the intro's panes: where the editor keeps them in this window, with the preview taking what is empty in a narrow one. */
export function introPanes(win: { w: number; h: number }, saved: ReturnType<typeof usePanes.getState>, { library, ai }: { library: boolean; ai: boolean }) {
  const panes = paneLayout(saved, win.w, win.h);
  const wide = dockMax(win.w) !== null;
  const aiW = ai ? (wide ? DOCK_DEFAULT : DOCK_MIN) : 0;
  let left = MARGIN + RAIL + GAP + panes.library + GAP;
  let right = ai ? GAP : MARGIN + panes.inspector + GAP;
  const editorW = win.w - (ai ? aiW + MARGIN : 0);
  const short = PREVIEW - (editorW - left - right);
  if (short > 0) {
    const give = library ? Infinity : short / 2;
    right = Math.max(ai ? GAP : MARGIN, right - give);
    if (!library) left = Math.max(MARGIN, left - Math.max(0, PREVIEW - (editorW - left - right)));
  }
  return { ...panes, left: Math.round(left), right: Math.round(right), aiW };
}

/** How far the sides of the preview are from their places in the whole editor, in px. */
type Settling = { left: number; right: number };

/** What the intro shows now, for the editor's layout; null outside it. `settling` is where it had the preview. */
export function useIntroLayout() {
  const win = useWindowSize();
  const saved = usePanes();
  const move = useMove();
  const s = useIntro();
  const talked = useAgent((a) => a.items.length > 0);
  const wide = dockMax(win.w) !== null;
  const captions = move?.step === "captions";
  const library = captions && s.stylesIn;
  const ai = !!move && aiShows(s, move.step, talked, wide);
  const panes = introPanes(win, saved, { library, ai });
  const on = move !== null;
  const left = useGlide(panes.left, on, true);
  const right = useGlide(panes.right, on, true);
  const aiW = useGlide(ai ? panes.aiW + MARGIN : 0, on, true);
  const settling = useRef<Settling>({ left: 0, right: 0 });
  const whole = paneLayout(saved, win.w, win.h);
  if (on) settling.current = { left: left - (MARGIN + RAIL + GAP + whole.library + GAP), right: right + aiW - (MARGIN + whole.inspector + GAP) };
  if (!move) return { intro: null, settling };
  const intro = { library, step: move.step, panes, left, right, ai, aiSlot: aiW, captions: captions || s.closing !== null, canAsk: s.aiReady === true && !s.alone && !ai && (move.step === "rest" || captions) };
  return { intro, settling };
}

/** Slides what it holds to its place from the edge it belongs to, when it first shows and `plays`; hidden while it `waits`. */
export function Arrive({ from, plays = true, waits = false, delay = 0, className, style, children }: { from: "left" | "right" | "bottom"; plays?: boolean; waits?: boolean; delay?: number; className?: string; style?: React.CSSProperties; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const first = useRef({ from, plays, delay });
  useLayoutEffect(() => {
    const el = ref.current;
    const { from, plays, delay } = first.current;
    if (!el || !plays || waits) return;
    const far = { left: `translateX(-${el.offsetWidth + 16}px)`, right: `translateX(${el.offsetWidth + 16}px)`, bottom: "translateY(12px)" }[from];
    glide(el, [{ transform: far, opacity: from === "bottom" ? 0 : 0.4 }, { transform: "none", opacity: 1 }], { delay });
  }, [waits]);
  return (
    <div ref={ref} className={className} style={waits ? { ...style, visibility: "hidden" } : style}>
      {children}
    </div>
  );
}

/** A length that counts to its new value along `curve` instead of jumping, as the video gets shorter. */
export function useCounted(us: number, ms = GLIDE_MS + 120, curve = ease): number {
  const [shown, setShown] = useState(us);
  const at = useRef(us);
  useEffect(() => {
    const from = at.current;
    if (from === us) return;
    const put = (v: number) => {
      at.current = v;
      setShown(v);
    };
    if (lessMotion()) return put(us);
    let began = 0;
    let frame = requestAnimationFrame(function step(now) {
      began ||= now;
      const t = (now - began) / ms;
      put(t >= 1 ? us : from + (us - from) * curve(t));
      if (t < 1) frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  }, [us, ms, curve]);
  return shown;
}

/** 0:48, and 0:45.6 once cuts took it off a whole second. */
export function lengthText(us: number, places: boolean) {
  if (!places || us >= 600 * US) return formatLength(us);
  const tenths = Math.round(us / 100_000);
  const [m, s, d] = [Math.floor(tenths / 600), Math.floor((tenths % 600) / 10), tenths % 10];
  return `${m}:${String(s).padStart(2, "0")}${d ? `.${d}` : ""}`;
}

export function SkipButton() {
  return (
    <button type="button" onClick={skipIntro} title="Skip intro (Esc)" className={`flex shrink-0 items-center gap-[9px] rounded-full bg-[#1c1c20] pr-[7px] pl-3.5 text-[13px] font-semibold text-fg transition-colors duration-[120ms] hover:bg-raised ${TOP_CAPSULE}`}>
      Skip intro
      <kbd aria-hidden className="flex h-5 items-center rounded-[6px] bg-white/[.12] px-1.5 font-sans text-[12px] font-semibold text-secondary">
        esc
      </kbd>
    </button>
  );
}

/** The top bar of the intro: the project with its length, which counts down with each cut, and Skip. */
export function IntroTopBar({ canAsk }: { canAsk: boolean }) {
  const name = useEditor((s) => s.snap?.project.name ?? "");
  const duration = useEditor((s) => (s.snap ? projectDuration(s.snap.project) : 0));
  const saveState = useEditor((s) => s.saveState);
  const edited = useEditor((s) => !!s.snap?.canUndo);
  const buttonsInBar = useWindowButtons((s) => s.inBar);
  const shown = useCounted(duration);
  return (
    <header data-tauri-drag-region="deep" className="grid shrink-0 grid-cols-[1fr_minmax(0,auto)_1fr] items-center gap-x-5 px-2" style={{ height: topBar(useWindowSize().h) }}>
      <div className={buttonsInBar ? "pl-[84px]" : ""} />
      <div className="flex min-w-0 items-center gap-2 text-[13px]">
        <span className="truncate font-semibold text-fg">{name}</span>
        <span role="status" className="flex shrink-0 items-center gap-2 text-muted">
          <span aria-hidden className={`h-1.5 w-1.5 rounded-full ${saveState === "error" ? "bg-danger" : saveState === "saving" ? "bg-muted" : "bg-ok"}`} />
          {saveState === "error" ? "Not saved, trying again" : saveState === "saving" ? "Saving" : "Saved"}
        </span>
        <span data-intro-length className="tabular shrink-0 text-muted">
          {lengthText(shown, edited)}
        </span>
      </div>
      <div data-leaves className="flex items-center justify-end gap-2">
        {canAsk && (
          <Button variant="ghost" pill onClick={() => showIntroAi(true)} className="h-[34px] w-[94px] gap-[7px] px-0 font-medium! text-fg/[.87]! shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)] hover:text-fg!">
            <Sparkles size={16} className="text-muted" /> Ask AI
          </Button>
        )}
        <SkipButton />
      </div>
    </header>
  );
}

/**
 * The AI panel's column at the right edge; it slides in as the preview and the timeline make room. When the intro ends with
 * it open (`leaves`), it slides out over the panes that take its place.
 */
export function IntroAi({ width, slot, shown, leaves }: { width: number; slot: number; shown: boolean; leaves: boolean }) {
  const panel = useRef<HTMLElement>(null);
  const column = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(shown);
  const was = useRef(width);
  if (width) was.current = width;
  if (shown && !open) setOpen(true);
  if (!shown && !leaves && open) setOpen(false);
  const leaving = leaves && open;
  useLayoutEffect(() => {
    if (!leaving) return;
    const out = glide(column.current, [{ transform: "none" }, { transform: `translateX(${was.current + MARGIN}px)` }], { duration: LEAVE_MS, fill: "forwards" });
    if (!out) return setOpen(false);
    out.finished.then(() => setOpen(false), () => {});
    return () => out.cancel();
  }, [leaving]);
  if (!leaving && slot < 1 && !shown) return null;
  return (
    <div ref={column} inert={leaving} className={leaving ? "absolute inset-y-0 right-0 z-[60]" : "relative shrink-0 overflow-hidden"} style={{ width: leaving ? was.current + MARGIN : slot }}>
      <div className="absolute top-0 bottom-2 left-0 flex" style={{ width: was.current || DOCK_DEFAULT }}>
        {(shown || leaving || slot > 1) && <AiPanel panelRef={panel} fixed className="min-h-0 flex-1" onClose={() => showIntroAi(false)} />}
      </div>
    </div>
  );
}

/**
 * What the whole editor has more than the intro comes in once the intro ends: marked `data-arrives` it fades in at its place,
 * marked `ground` only its background does, and marked `inside` what it holds does. Panes the intro had already keep still and fade in what they hold now, and the
 * preview goes from where it was to its place.
 */
export function useArrivals(root: RefObject<HTMLElement | null>, intro: boolean, hadStyles: boolean, settling: RefObject<Settling>, settles: boolean) {
  const was = useRef({ intro, hadStyles });
  useLayoutEffect(() => {
    const before = was.current;
    was.current = { intro, hadStyles };
    if (intro || !before.intro) return;
    fadeLeft();
    const fade = (el: Element) => glide(el, [{ opacity: 0 }, { opacity: 1 }]);
    for (const el of root.current?.querySelectorAll<HTMLElement>("[data-arrives]") ?? [])
      if (el.dataset.arrives === "ground") glide(el, [{ offset: 0, backgroundColor: "transparent", boxShadow: "none" }]);
      else if (el.dataset.arrives === "inside") for (const child of el.children) fade(child);
      else fade(el);
    const { left, right } = settling.current;
    if (settles) glide(root.current?.querySelector("[data-settles]"), [{ marginLeft: `${left}px`, marginRight: `${right}px` }, { marginLeft: "0px", marginRight: "0px" }]);
    if (before.hadStyles) for (const el of root.current?.querySelectorAll('[data-spot="library"] [role="tablist"] > *, [data-library-pane] > *') ?? []) fade(el);
  });
}

/** The keys of the intro beside the editor's own: Enter makes the last move, and any key or click ends a movement. */
export function IntroKeys() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      finishMotion();
      if (e.key !== "Enter" || e.repeat || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || e.defaultPrevented) return;
      if (document.querySelector("dialog[open], [aria-modal='true'], [role=menu]")) return;
      const on = e.target as HTMLElement | null;
      if (on?.closest("button, a, input, textarea, select, [contenteditable]") && !on.closest("[data-pause-button]")) return;
      e.preventDefault();
      e.stopPropagation();
      void cutRest();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", finishMotion, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", finishMotion, true);
    };
  }, []);
  return null;
}

