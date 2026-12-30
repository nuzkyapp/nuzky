import { create } from "zustand";
import type { AgentId } from "./agent";
import { usedBefore } from "./launch";
import { useEditor } from "./store";
import { stored } from "./stored";

/**
 * Setup: one take of a snowboard jump that the person cuts, with one question in the gap at every cut
 * (src/components/welcome). It opens by itself once for everybody, new or not, over the home screen; Settings › General
 * runs it again. Each question shows the present answer and writes only what the person changed.
 */
export const WELCOME_STEPS = ["take", "editor", "keys", "ai", "account", "improve", "done"] as const;
export type WelcomeStep = (typeof WELCOME_STEPS)[number];

/** Who cuts with the person: the AI they chose, or nobody. */
export type WelcomeAi = AgentId | "me";

type Saved = {
  /** Finished or skipped, so it never opens by itself again. */
  seen: boolean;
  step: WelcomeStep;
  /** The furthest step reached; the clips before it carry their answers. */
  reached: WelcomeStep;
  /** The take played its opening. */
  played: boolean;
  ai: WelcomeAi | null;
  /** The profile was in use before setup existed, so the AI panel's agent is the one the person edits with. */
  veteran: boolean;
};

type Welcome = Saved & {
  open: boolean;
  /** Opened from Settings, so closing it goes back to where the person was. */
  again: boolean;
};

const KEY = "nuzky.welcome";
const START: Saved = { seen: false, step: "take", reached: "take", played: false, ai: null, veteran: false };
const isStep = (v: unknown): v is WelcomeStep => WELCOME_STEPS.includes(v as WelcomeStep);

function load(): Saved {
  const v = stored<Partial<Saved>>(KEY);
  if (!v || typeof v !== "object") return { ...START, veteran: usedBefore };
  return {
    seen: v.seen === true,
    step: isStep(v.step) ? v.step : "take",
    reached: isStep(v.reached) ? v.reached : "take",
    played: v.played === true,
    ai: typeof v.ai === "string" ? v.ai : null,
    veteran: v.veteran === true,
  };
}

export const useWelcome = create<Welcome>(() => ({ ...load(), open: false, again: false }));

/** Setup was finished or skipped in an earlier launch. */
export const welcomedBefore = useWelcome.getState().seen;

useWelcome.subscribe(({ seen, step, reached, played, ai, veteran }) => localStorage.setItem(KEY, JSON.stringify({ seen, step, reached, played, ai, veteran } satisfies Saved)));

export const stepIndex = (step: WelcomeStep) => WELCOME_STEPS.indexOf(step);

/** The home screen shows, with nothing on it to answer first: a recovered project, or a warning or an error not dismissed yet. */
const homeIsQuiet = () => {
  const { snap, view, toasts } = useEditor.getState();
  return view === "home" && !!snap && !snap.recovery && !toasts.some((t) => t.kind === "warning" || t.kind === "error");
};

let waits = false;

/** Opens setup where it was left, at every launch until it was finished or skipped, as soon as the home screen is quiet. */
export function startWelcome() {
  const open = () => {
    const { seen, open } = useWelcome.getState();
    if (!seen && !open && homeIsQuiet()) useWelcome.setState({ open: true, again: false });
    return seen || useWelcome.getState().open;
  };
  if (open() || waits) return;
  waits = true;
  const off = useEditor.subscribe(() => {
    if (!open()) return;
    waits = false;
    off();
  });
}

/** Runs setup from its first step again. */
export const welcomeAgain = () => useWelcome.setState((s) => ({ ...START, ai: s.ai, veteran: true, seen: true, open: true, again: true }));

export const showWelcomeStep = (step: WelcomeStep) =>
  useWelcome.setState((s) => ({ step, reached: stepIndex(step) > stepIndex(s.reached) ? step : s.reached }));

/** Finished or skipped; every answer not given stays as it was. */
export const closeWelcome = () => useWelcome.setState({ open: false, seen: true });

/** Resolves once setup is not open, for news that would show under it unseen. */
export const welcomeClosed = () =>
  new Promise<void>((resolve) => {
    if (!useWelcome.getState().open) return resolve();
    const off = useWelcome.subscribe((s) => {
      if (s.open) return;
      off();
      resolve();
    });
  });
