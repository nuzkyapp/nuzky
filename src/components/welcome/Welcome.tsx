import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import icon from "../../../src-tauri/icons/128x128.png";
import { useAccount } from "../../lib/account";
import { agentName, type AgentId } from "../../lib/agent";
import { useWindowSize } from "../../lib/dock";
import { startIntro } from "../../lib/intro";
import { PRESETS, keysOf, useKeys } from "../../lib/keys";
import { onlyPristine, refreshLibrary, showEditor, useLibrary } from "../../lib/library";
import { useEditor } from "../../lib/store";
import { useTelemetry } from "../../lib/telemetry";
import { WELCOME_STEPS, closeWelcome, showWelcomeStep, stepIndex, useWelcome, type WelcomeStep } from "../../lib/welcome";
import { trapTab } from "../ui";
import { AccountStep } from "./AccountStep";
import { AiStep } from "./AiStep";
import { DoneStep } from "./DoneStep";
import { EditorStep } from "./EditorStep";
import { ImproveStep } from "./ImproveStep";
import { KeysStep } from "./KeysStep";
import { CUT_OF, CUTS, EDGES, layoutOf, type Layout } from "./layout";
import { SPRING_SOFT, enter, finishMoves, play, playSampled, slowsDown, speedsUp, weight } from "./motion";
import { DEEP, KEY_DROPS, Opening } from "./Opening";
import { spoken } from "./parts";
import { loadTake } from "./scene";
import { startSnow, type Snow } from "./snow";
import { Strip } from "./Strip";
import { ROUND_AT_END, ROUND_FROM, Take } from "./Take";
import { reducedMotion } from "../../lib/tiles";
import "./welcome.css";

type Sharing = { problems: boolean; conversations: boolean };
export type StepProps = {
  l: Layout;
  next: () => void;
  back: () => void;
  /** When the gap has opened and the question comes in, in ms. */
  delay: number;
  /** What the switches of Help improve say now, for its clip; null once it is saved. */
  choose: (choice: Sharing | null) => void;
};

const PANELS: Partial<Record<WelcomeStep, (props: StepProps) => React.ReactNode>> = { editor: EditorStep, keys: KeysStep, ai: AiStep, account: AccountStep, improve: ImproveStep };
const PADDING: Record<string, { roomy: string; compact: string }> = {
  editor: { roomy: "gap-7 px-12 pt-14 pb-6 justify-center", compact: "gap-4 px-10 py-6 justify-center" },
  keys: { roomy: "gap-[26px] px-12 pt-14 pb-6 justify-center", compact: "gap-3.5 px-3 pt-11 pb-4 justify-center" },
  ai: { roomy: "gap-7 px-12 pt-[60px] pb-6", compact: "gap-6 px-7 py-6 justify-center" },
  account: { roomy: "gap-7 px-12 pt-14 pb-6 justify-center", compact: "gap-3.5 px-10 pt-6 pb-4 justify-center" },
  improve: { roomy: "gap-7 px-12 pt-14 pb-6 justify-center", compact: "gap-[18px] px-10 pt-11 pb-4 justify-center" },
};

const CLOSES_MS = 200;
const PARTS_MS = 500;
const PRESS_MS = 95;
const DOUBLE_CLICK_MS = 500;
/** Into the last piece: the letter and the marks go first, its left edge ends `past` px outside the window. */
const ZOOM = { takes: 380, marksGo: 120, past: 8 };
/** The crumbs of a cut fall in the gap, under the question's text. */
const BEHIND_THE_QUESTION = -1;
/** The question is gone before the pieces fly in over it at the end. */
const QUESTION_GOES_MS = 90;
const SPREADS_MS = 270;
const SNAP = { first: QUESTION_GOES_MS + SPREADS_MS + 60, every: 150, takes: 130 };
const TURNS_AT = SNAP.first + 4 * SNAP.every;
const LETTER = { apart: 35, sinks: 200, rises: 280, overlap: 80 };

const contentDelay = (from: WelcomeStep, to: WelcomeStep) => (CUT_OF[to] === undefined ? 0 : CUT_OF[from] === undefined ? 110 : CLOSES_MS + 40);
const shift = (x: number) => `translate3d(${x}px, 0, 0)`;

/** Moves the pieces by one function of time. The corners at every cut follow the gap there: round, and square only over its last pixels. */
function movePieces(root: HTMLElement, ms: number, at: (piece: number, t: number) => number, endsAtJoints = false) {
  root.querySelectorAll<HTMLElement>("[data-piece]").forEach((piece, i) => playSampled(piece, ms, (t) => ({ transform: shift(at(i, t)) })));
  for (const c of CUTS) {
    const round = (t: number) => {
      const gap = Math.max(0, at(c + 1, t) - at(c, t));
      const least = endsAtJoints && t > SNAP.first ? ROUND_AT_END : 0;
      return Math.max(least, Math.min(1, gap / ROUND_FROM));
    };
    root.querySelectorAll(`[data-corner="${c}"]`).forEach((el) => playSampled(el, ms, (t) => ({ transform: `scale(${round(t).toFixed(3)})` })));
  }
}

/** Moves the pieces from one question to another: the gap closes, the playhead runs and the picture parts at the next cut. */
function partTake(root: HTMLElement, l: Layout, from: WelcomeStep, to: WelcomeStep, snow: Snow | null) {
  const [a, b] = [l.shifts(CUT_OF[from]), l.shifts(CUT_OF[to])];
  const cut = CUT_OF[to];
  const opensAt = CUT_OF[from] === undefined ? 0 : CLOSES_MS;
  if (cut === undefined) return movePieces(root, 380, (i, t) => a[i] * (1 - slowsDown(t / 380)));
  const at = (i: number, t: number) => (t < opensAt ? a[i] * (1 - speedsUp(t / opensAt)) : b[i] * weight((t - opensAt) / PARTS_MS));
  movePieces(root, opensAt + PARTS_MS, at);
  const edge = l.x + l.edges[cut + 1];
  const [breaksOff, holds, every] = [40, 250, 21];
  for (let t = breaksOff; t < holds; t += every)
    snow?.after(opensAt + t, () => {
      for (const piece of [cut, cut + 1]) snow.crumble(edge + at(piece, opensAt + t), l.stage, b[piece] - at(piece, opensAt + t), Math.ceil(5 * (1 - t / holds)));
    });
  const lean = (piece: number, x: number, y: number, turn: number) =>
    play(root.querySelector(`[data-rider="${piece}"]`), [{ transform: `translate3d(${x * l.z}px, ${y * l.z}px, 0) rotate(${turn}deg)` }, { transform: "none" }], { delay: opensAt, duration: 1100, easing: "cubic-bezier(0.16, 0.84, 0.3, 1)" });
  lean(cut, -10, 3, -2.5);
  lean(cut + 1, -18, cut < 2 ? 9 : -9, -4);
}

/** ONE TAKE sinks behind the mountains and NICE CUT rises from there, a letter at a time, as the letters came in the opening. What stands before the mountains dissolves on the way down and forms on the way up. */
function turnWord(root: HTMLElement, l: Layout) {
  const deep = `translate3d(0, ${DEEP * l.z}px, 0)`;
  const { apart, sinks, rises, overlap } = LETTER;
  const each = (layer: string, frames: Keyframe[], wait: number, duration: number, easing: string) =>
    root.querySelectorAll<HTMLElement>(`[data-take] [data-letter=${layer}]`).forEach((el) => play(el, frames, { delay: TURNS_AT + wait + Number(el.dataset.n) * apart, duration, easing }));
  const [down, up] = ["cubic-bezier(0.55, 0, 0.9, 0.55)", "cubic-bezier(0.16, 0.8, 0.3, 1)"];
  root.querySelectorAll<HTMLElement>("[data-take] [data-letter=old]").forEach((el) => {
    const goes = TURNS_AT + Number(el.dataset.n) * apart;
    play(el, [{ opacity: 1 }, { opacity: 1, offset: goes / (goes + 80) }, { opacity: 0 }], { duration: goes + 80, easing: "linear" });
  });
  each("old", [{ transform: "none" }, { transform: deep }], 0, sinks, down);
  each("old-behind", [{ transform: "none", opacity: 1 }, { transform: deep, opacity: 1 }], 0, sinks, down);
  each("new-behind", [{ transform: deep, opacity: 1 }, { transform: "none", opacity: 1 }], sinks - overlap, rises, up);
  each("word", [{ transform: deep }, { transform: "none" }], sinks - overlap, rises, up);
  each("word", [{ opacity: 0 }, { opacity: 0, offset: 0.2 }, { opacity: 1, offset: 0.55 }, { opacity: 1 }], sinks - overlap, rises, "linear");
}

/** The end: the pieces snap shut one after another, the word turns on the last of them and the landing throws snow. */
function closeTake(root: HTMLElement, l: Layout, from: WelcomeStep, snow: Snow | null) {
  const apart = 38 * l.z;
  const a = l.shifts(CUT_OF[from]);
  const at = (i: number, t: number) => {
    if (t < SNAP.first) return a[i] + (i * apart - a[i]) * slowsDown((t - QUESTION_GOES_MS) / SPREADS_MS);
    const closed = CUTS.filter((c) => c < i).reduce((sum, c) => sum + weight((t - SNAP.first - c * SNAP.every) / SNAP.takes), 0);
    return (i - closed) * apart;
  };
  movePieces(root, TURNS_AT + SNAP.takes, at, true);
  for (const c of CUTS) {
    const meets = SNAP.first + c * SNAP.every + SNAP.takes * 0.7;
    play(root.querySelector(`[data-snap="${c}"] [data-joint]`), [{ opacity: 0 }, { opacity: 1 }], { delay: meets, duration: 40, easing: "linear" });
    const marker = root.querySelector(`[data-snap="${c}"] .wel-marker`);
    play(marker, [{ opacity: 0 }, { opacity: 1 }], { delay: meets, duration: 60, easing: "linear" });
    play(marker, [{ transform: "scale(.4)" }, { transform: "none" }], { delay: meets, duration: 320, easing: SPRING_SOFT });
    play(root.querySelector(`[data-clip]:nth-of-type(${c + 1}) .wel-label`), [{ transform: "none" }, { transform: "translateY(-3px)", offset: 0.35 }, { transform: "none" }], { delay: meets, duration: 240, fill: "none" });
  }
  turnWord(root, l);
  play(root.querySelector('[data-rider="5"]'), [{ transform: `translate3d(0, ${12 * l.z}px, 0) rotate(3deg) scale(1.01, .96)` }, { transform: "none" }], { delay: TURNS_AT, duration: 620, easing: SPRING_SOFT });
  snow?.after(TURNS_AT, () => snow.powder(l.x + 1322 * l.z, l.y + 676 * l.z, 640 * l.z, 0.1, 1.5));
  root.querySelectorAll("[data-last]").forEach((el, i) => play(el, [{ opacity: 0, transform: "translate3d(0, 12px, 0)" }, { opacity: 1, transform: "none" }], { delay: TURNS_AT + 320 + i * 60, duration: 360 }));
}

/** After setup: a person with projects of their own is on the home screen; a new one gets an empty project in the full editor. */
async function land() {
  if (useWelcome.getState().again) return;
  if (!useLibrary.getState().projects) await refreshLibrary();
  if (onlyPristine(useLibrary.getState().projects, useEditor.getState().snap)) showEditor();
}

const shareLabel = (s: Sharing | null | undefined) => (s?.problems && s.conversations ? "Shares both" : s?.problems ? "Shares problems" : s?.conversations ? "Shares conversations" : "Shares nothing");

/** Setup, over the whole window. It is modal: no key it gets reaches the home screen or the editor behind it. */
export default function Welcome() {
  const { step, reached, played, ai, again } = useWelcome();
  const win = useWindowSize();
  const l = useMemo(() => layoutOf(win.w, win.h), [win.w, win.h]);
  const [loaded, setLoaded] = useState(false);
  const [leaving, setLeaving] = useState<WelcomeStep | null>(null);
  const [current, setCurrent] = useState(step);
  const [came, setCame] = useState<WelcomeStep | null>(null);
  const [splitting, setSplitting] = useState(false);
  const [sharing, setSharing] = useState<Sharing | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const take = useRef<HTMLDivElement>(null);
  const playhead = useRef<HTMLDivElement>(null);
  const strip = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const snow = useRef<Snow | null>(null);
  const cutting = useRef(false);
  const closing = useRef(false);

  if (step !== current) {
    setLeaving(PANELS[current] ? current : null);
    setSplitting(CUT_OF[current] !== undefined && step === reached && stepIndex(step) > stepIndex(current) && CUT_OF[step] !== undefined);
    setCame(current);
    setCurrent(step);
  }

  const opening = loaded && step === "take" && !played && !reducedMotion.matches;
  const openingNow = useRef(opening);
  openingNow.current = opening;
  const layout = useRef(l);
  layout.current = l;

  useEffect(() => {
    let live = true;
    void loadTake().then(() => live && setLoaded(true));
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    if (!canvas.current || reducedMotion.matches) return;
    const s = startSnow(canvas.current);
    snow.current = s;
    return () => {
      s.stop();
      snow.current = null;
    };
  }, []);
  useEffect(() => snow.current?.resize(l.w, l.stage), [l]);
  const waits = loaded && (step === "done" || (step === "take" && played));
  useEffect(() => snow.current?.fall(waits), [waits]);

  useLayoutEffect(() => {
    const el = root.current;
    if (!el || !loaded || !came) return;
    const now = layout.current;
    if (reducedMotion.matches) take.current?.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 160, easing: "ease-out" });
    else if (current === "done") closeTake(el, now, came, snow.current);
    else partTake(el, now, came, current, snow.current);
    const [from, to] = [CUT_OF[came], CUT_OF[current]].map((c) => shift(now.stripX(EDGES[(c ?? (current === "done" || came === "done" ? 4 : 0)) + 1])));
    if (from !== to) play(playhead.current, [{ transform: from }, { transform: to }], { duration: 420, delay: 40 });
    enter(el.querySelector(`[data-panel="${current}"]`), contentDelay(came, current));
    play(el.querySelector(`[data-panel="${came}"]`), [{ opacity: 1 }, { opacity: 0 }], { duration: QUESTION_GOES_MS, easing: "linear", fill: "forwards" });
    const id = window.setTimeout(() => {
      setLeaving(null);
      setSplitting(false);
    }, CLOSES_MS);
    return () => window.clearTimeout(id);
  }, [came, current, loaded]);

  useLayoutEffect(() => {
    if (loaded && !came) enter(root.current?.querySelector(`[data-panel="${useWelcome.getState().step}"]`) ?? null, 60);
  }, [loaded, came]);

  useEffect(() => {
    root.current?.focus({ preventScroll: true });
  }, [step]);

  const settle = useCallback(() => {
    if (!root.current) return;
    snow.current?.settle();
    finishMoves(root.current);
    if (openingNow.current) useWelcome.setState({ played: true });
    setLeaving(null);
    setSplitting(false);
  }, []);

  const turned = useRef(0);
  const go = useCallback((to: WelcomeStep) => {
    turned.current = performance.now();
    setSharing(null);
    showWelcomeStep(to);
  }, []);
  const next = useCallback(() => go(WELCOME_STEPS[stepIndex(useWelcome.getState().step) + 1]), [go]);
  const back = useCallback(() => go(WELCOME_STEPS[stepIndex(useWelcome.getState().step) - 1]), [go]);

  const leave = useCallback(async (into: "video" | "app") => {
    if (closing.current) return;
    closing.current = true;
    if (into === "video") void startIntro();
    else await land();
    const el = root.current;
    const { x, w, h, edges, stage } = layout.current;
    const zooms = into === "video" && !reducedMotion.matches;
    if (el && zooms) {
      el.querySelectorAll(".wel-word, [data-last], [data-snap]").forEach((mark) => mark.animate([{ opacity: 1 }, { opacity: 0 }], { duration: ZOOM.marksGo, fill: "forwards" }));
      const left = x + edges[5] + 2;
      const grow = (w + 2 * ZOOM.past) / (w - left);
      el.style.transformOrigin = "0 0";
      const intoTheLastPiece = `translate3d(${-left * grow - ZOOM.past}px, ${h / 2 - stage * 0.62 * grow}px, 0) scale(${grow})`;
      await el.animate([{ transform: "none" }, { transform: intoTheLastPiece }], { duration: ZOOM.takes, easing: "cubic-bezier(0.6, 0, 0.2, 1)", fill: "forwards" }).finished.catch(() => {});
    }
    const out = el?.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 200, easing: zooms ? "linear" : "ease-out", fill: "forwards" });
    await out?.finished.catch(() => {});
    closeWelcome();
  }, []);

  const cut = useCallback(() => {
    if (cutting.current || useWelcome.getState().step !== "take") return;
    const el = root.current;
    const made = () => {
      cutting.current = false;
      if (useWelcome.getState().step === "take") go("editor");
    };
    if (!el || reducedMotion.matches) return made();
    cutting.current = true;
    play(el.querySelector("[data-keycap]"), [{ transform: "none" }, { transform: "translate3d(0, 7px, 0)" }], { duration: 70, fill: "forwards", easing: "ease-out" });
    play(el.querySelector("[data-keyshadow]"), [{ transform: "none", opacity: 1 }, { transform: "translate3d(0, -5px, 0) scale(.94, .8)", opacity: 0.75 }], { duration: 70, fill: "forwards", easing: "ease-out" });
    play(el.querySelector("[data-blade]"), [{ transform: "scaleY(0)", opacity: 1 }, { transform: "none", opacity: 1 }], { duration: 80, delay: PRESS_MS - 80, easing: "ease-in" });
    window.setTimeout(made, PRESS_MS);
  }, [go]);

  useEffect(() => {
    const first = (e: Event) => {
      const alone = e instanceof KeyboardEvent && ["Shift", "Control", "Alt", "Meta"].includes(e.key);
      if (!alone && !closing.current) settle();
    };
    const onKey = (e: KeyboardEvent) => {
      e.stopPropagation();
      if (closing.current) return;
      const now = useWelcome.getState().step;
      const plain = !(e.ctrlKey || e.metaKey || e.altKey);
      if (e.key === "Escape") {
        e.preventDefault();
        void leave("app");
      } else if (now === "take" && plain && (e.key.toLowerCase() === "s" || e.code === "KeyS")) {
        e.preventDefault();
        if (!e.repeat) cut();
      } else if (e.key === "Enter" && !e.repeat && (document.activeElement === root.current || document.activeElement === document.body)) {
        e.preventDefault();
        if (now === "take") cut();
        else root.current?.querySelector<HTMLElement>(`[data-panel="${now}"] [data-continue]`)?.click();
      }
    };
    window.addEventListener("pointerdown", first, true);
    window.addEventListener("keydown", first, true);
    document.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointerdown", first, true);
      window.removeEventListener("keydown", first, true);
      document.removeEventListener("keydown", onKey);
    };
  }, [settle, leave, cut]);

  /** The second click of a double click belongs to the question that just left, never to the one that came. */
  const lateClick = (e: MouseEvent) => {
    if (e.detail < 2 || performance.now() - turned.current > DOUBLE_CLICK_MS) return;
    e.preventDefault();
    e.stopPropagation();
  };

  const lean = useRef(0);
  const follow = (e: PointerEvent) => {
    if (lean.current || reducedMotion.matches || e.pointerType === "touch") return;
    const { clientX, clientY } = e;
    lean.current = requestAnimationFrame(() => {
      lean.current = 0;
      take.current?.style.setProperty("--lean-x", String(0.5 - clientX / window.innerWidth));
      take.current?.style.setProperty("--lean-y", String(0.5 - clientY / window.innerHeight));
    });
  };

  const account = useAccount((s) => s.status?.state === "signedIn");
  const telemetry = useTelemetry((s) => s.status);
  const keys = useKeys();
  const split = keysOf("split", keys)[0];
  const answers = [
    `${PRESETS[keys.preset].name} keys`,
    split ? `Split on ${spoken(split)}` : "Split has no key",
    ai && ai !== "me" ? agentName(ai as AgentId) : "Just me",
    account ? "Signed in" : "No account",
    shareLabel(sharing ?? telemetry),
  ];
  const far = stepIndex(reached);
  const labels = [...answers.map((label, i) => (i < far - 1 || (i === 4 && step === "improve" && sharing) ? label : null)), step === "done" ? "Your first video" : null];
  const openCut = CUT_OF[step];
  const lineX = l.x + l.edges[1];
  const delay = came ? contentDelay(came, step) : 60;
  const panels = [leaving !== step ? leaving : null, step].filter((s): s is WelcomeStep => !!s && !!PANELS[s]);

  return (
    <div
      ref={root}
      role="dialog"
      aria-modal="true"
      aria-label={step === "take" ? "Welcome to Nuzky" : undefined}
      aria-labelledby={step === "take" ? undefined : "welcome-question"}
      tabIndex={-1}
      data-welcome={step}
      data-reached={reached}
      onKeyDown={trapTab}
      onClickCapture={lateClick}
      onPointerMove={follow}
      className="fixed inset-0 z-[110] overflow-hidden bg-bg text-fg outline-none"
    >
      {panels.map((s) => {
        const Panel = PANELS[s]!;
        const { left, width } = l.gap(CUT_OF[s]!);
        const gone = s !== step;
        return (
          <section key={s} data-panel={s} inert={gone} className={`absolute top-0 flex flex-col overflow-x-hidden overflow-y-auto ${PADDING[s][l.compact ? "compact" : "roomy"]}`} style={{ left, width, height: l.stage }}>
            <Panel l={l} next={next} back={back} delay={delay} choose={setSharing} />
          </section>
        );
      })}
      {loaded && <Take ref={take} l={l} cut={openCut} word={step === "done" ? "NICE CUT" : "ONE TAKE"} turning={step === "done" && !!came && !reducedMotion.matches} atEnd={step === "done"} hidden={opening} />}
      {opening && <Opening l={l} snow={snow} done={settle} />}
      <canvas ref={canvas} aria-hidden data-snow className="pointer-events-none absolute top-0 left-0" style={{ width: l.w, height: l.stage, zIndex: openCut === undefined ? undefined : BEHIND_THE_QUESTION }} />
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-[60px]" />
      {loaded && (
        <Strip ref={strip} l={l} playhead={playhead} cuts={Math.min(CUTS.length, splitting ? far - 1 : far)} cut={openCut ?? (step === "done" ? 4 : 0)} labels={labels} opening={opening} goTo={go} />
      )}
      {loaded && step === "take" && <FirstCut l={l} x={lineX} opening={opening} cut={cut} />}
      {step === "done" && loaded && <DoneStep l={l} open={() => void leave("video")} look={() => void leave("app")} />}
      {loaded && step !== "done" && (
        <button type="button" data-skip onClick={() => void leave("app")} className="wel-skip absolute top-[13px] right-4 flex h-[34px] items-center gap-[9px] rounded-full pr-[7px] pl-3.5 text-[13px] font-semibold text-fg">
          {again ? "Close setup" : "Skip setup"}
          <span aria-hidden className="flex h-5 items-center rounded-[6px] bg-white/[.12] px-1.5 text-[12px] text-secondary">
            esc
          </span>
        </button>
      )}
    </div>
  );
}

/** The uncut take: the line at the first cut, the key to press and what it does. */
function FirstCut({ l, x, opening, cut }: { l: Layout; x: number; opening: boolean; cut: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const size = l.compact ? 54 : 64;
  const says = l.compact ? 20 : 24;
  const middle = Math.min(l.stage - size / 2 + 2, l.y + 724 * l.z);
  useLayoutEffect(() => {
    if (!opening || !box.current) return;
    const at = (name: string) => box.current?.querySelector(`[data-${name}]`);
    play(at("line"), [{ transform: "scaleY(0)" }, { transform: "none" }], { delay: KEY_DROPS - 20, duration: 220 });
    play(at("key"), [{ opacity: 0 }, { opacity: 1 }], { delay: KEY_DROPS, duration: 90, easing: "linear" });
    play(at("key"), [{ transform: "translate3d(0, -46px, 0) scale(1.06)" }, { transform: "none" }], { delay: KEY_DROPS, duration: 420, easing: SPRING_SOFT });
    play(at("says"), [{ opacity: 0, transform: "translate3d(-10px, 0, 0)" }, { opacity: 1, transform: "none" }], { delay: KEY_DROPS + 170, duration: 320 });
    play(at("hello"), [{ opacity: 0 }, { opacity: 1 }], { delay: 1500, duration: 500, easing: "ease-out" });
  }, [opening]);
  return (
    <div ref={box}>
      <div data-hello className="pointer-events-none absolute inset-x-0 top-3.5 flex h-[34px] items-center justify-center gap-2.5 text-[15px] font-semibold tracking-[-.2px] text-white">
        <img src={icon} alt="" className="size-[26px] rounded-[6px]" />
        <h1>Welcome to Nuzky</h1>
      </div>
      <span data-line aria-hidden className="wel-line pointer-events-none absolute top-0 w-0.5 origin-bottom bg-playhead" style={{ left: x - 1, height: l.strip + 6 }} />
      <span data-blade aria-hidden className="pointer-events-none absolute top-0 w-[3px] origin-top bg-white opacity-0" style={{ left: x - 1.5, height: l.stage }} />
      <button data-key type="button" aria-label="Make the first cut" aria-keyshortcuts="S" onClick={cut} className="wel-first absolute rounded-[16px]" style={{ left: x - size / 2, top: middle - size / 2 - 2, width: size, height: size }}>
        <span data-keyshadow aria-hidden className="wel-first-shadow absolute inset-0" />
        <span data-keycap aria-hidden className="wel-first-cap absolute inset-0 flex items-center justify-center rounded-[16px] font-bold text-[#0a1d45]" style={{ fontSize: size / 2 }}>
          <span>S</span>
        </span>
      </button>
      <p data-says className="wel-ink pointer-events-none absolute leading-none font-bold tracking-[-.03em] whitespace-nowrap" style={{ left: x + size / 2 + 24, top: middle - 0.5 * says, fontSize: says }}>
        Press S to make your first cut
      </p>
    </div>
  );
}
