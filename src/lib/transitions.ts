import { LIMITS } from "./limits";
import { TRANSITIONS } from "./presets";
import { mainClips, perProject } from "./project";
import { US } from "./time";
import type { Project, Transition, TransitionKind } from "./types";

/** Cuts between main-track clips; each belongs to the clip after it. */
export const mainCuts: (project: Project) => { clipId: string; atUs: number; transition: Transition | null }[] = perProject((project) =>
  mainClips(project)
    .slice(1)
    .map((c) => ({ clipId: c.id, atUs: c.startUs, transition: c.transitionIn })),
);

export type Cut = ReturnType<typeof mainCuts>[number];

export const transitionName = (kind: TransitionKind) => TRANSITIONS.find((t) => t.kind === kind)?.label ?? kind;

/** What a cut's transition is called: a plugin's by its own name, not by the plain one that stands in for it. */
export const transitionLabel = (t: Transition) => t.look?.name ?? transitionName(t.kind);

export const sameTransition = (a: Transition | null, b: Pick<Transition, "kind" | "look">) =>
  !!a && (a.look || b.look ? a.look?.plugin === b.look?.plugin && a.look?.effect === b.look?.effect : a.kind === b.kind);

const sameSettings = (a: Transition, b: Transition) => {
  const params = (t: Transition) => JSON.stringify(Object.entries(t.look?.params ?? {}).sort());
  return sameTransition(a, b) && params(a) === params(b);
};

/** The cuts that "Apply to all cuts" would change: every cut without this kind at this length, capped as the engine caps it. */
export function cutsToMatch(project: Project, clipId: string) {
  const clips = mainClips(project);
  const cuts = mainCuts(project);
  const t = cuts.find((c) => c.clipId === clipId)?.transition;
  if (!t) return { transition: null, cuts: [] };
  const frame = Math.ceil(US / project.canvas.fps);
  const differ = cuts.filter((c, i) => {
    // As SetTransition caps it, then the engine's timing pass again to the shorter clip, even below a frame.
    const shortest = Math.min(clips[i].durationUs, clips[i + 1].durationUs);
    const capped = Math.min(Math.max(frame, Math.min(t.durationUs, LIMITS.maxTransitionUs, shortest)), shortest);
    return !c.transition || !sameSettings(c.transition, t) || c.transition.durationUs !== capped;
  });
  return { transition: t, cuts: differ };
}

/** Why "Apply to all cuts" cannot change anything for the cut before `clipId`, or null. */
export function applyToAllBlocker(project: Project, clipId: string): string | null {
  if (mainCuts(project).length < 2) return "There is only one cut on the main track";
  const { transition, cuts } = cutsToMatch(project, clipId);
  if (!transition) return "Pick a transition for this cut first";
  return cuts.length ? null : `Every cut already has ${transitionLabel(transition)}`;
}

/** What Apply to all cuts says it did: "Dissolve on all 5 cuts". */
export function onAllCuts(project: Project, transition: Transition) {
  const count = mainCuts(project).length;
  return `${transitionLabel(transition)} on ${count === 2 ? "both" : `all ${count}`} cuts`;
}
