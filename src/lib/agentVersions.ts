import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { putLook, stopMember, useAgent, type ChatItem } from "./agent";
import { AT_WORK, type Look, type LooksItem, type TeamItem } from "./agentTeam";
import { api, errorText, plainError } from "./api";
import { useDock } from "./dock";
import { COMPARING, takenBack, useEditor } from "./store";
import type { Snapshot } from "./types";

/**
 * What several agents make, in the editor in place of the project: the copy of the agent whose tab is open while they work, and
 * the versions they made once they are done. The preview and the timeline show it at the same moment, playing or not. The project
 * stays as it is, and locked.
 */
interface VersionsState {
  /** The versions being compared. */
  looks: Look[];
  /** A telling frame of each agent's copy (`memberKey`) and version (`lookKey`), null for one that could not be drawn. */
  stills: Record<string, string | null>;
  using: boolean;
}

export const useLooks = create<VersionsState>(() => ({ looks: [], stills: {}, using: false }));
export const memberKey = (member: number) => `member ${member}`;
export const lookKey = (version: number) => `version ${version}`;

type Instead = { member: number } | { version: number };

const epoch = () => useEditor.getState().snap?.sessionEpoch;
const pause = (ms: number) => new Promise((done) => window.setTimeout(done, ms));

/** The latest thing asked for; what was asked before it and has not begun is left out. */
let asked = 0;
let line: Promise<unknown> = Promise.resolve();

/** Has the editor show `instead`, or the project again, one after another. Null when something else was asked for meanwhile. */
function ask(instead: Instead | null): Promise<Snapshot | null> {
  const mine = ++asked;
  const expectedEpoch = epoch();
  const answer = line.then(() => (mine === asked ? invoke<Snapshot>("agent_show", { instead, expectedEpoch }) : null)).then((snap) => (mine === asked ? snap : null));
  line = answer.catch(() => null);
  return answer;
}

async function show(instead: Instead): Promise<boolean> {
  const snap = await ask(instead);
  if (!snap || snap.sessionEpoch !== epoch()) return false;
  if (!("member" in instead && takenBack()) && useEditor.getState().showInstead(snap, instead)) return true;
  showProject();
  return false;
}

function showProject() {
  useEditor.getState().showOwn();
  void ask(null).catch((e) => console.error("agent_show", e));
}

const drawStill = (instead: Instead) =>
  invoke<string>("agent_still", { instead, expectedEpoch: epoch() }).catch((e) => {
    console.error("agent_still", e);
    return null;
  });

/** The team of the message the agents answer now; kept after they end for as long as the editor shows one's copy. */
export function teamShown(items: ChatItem[], working: boolean, watching: boolean): TeamItem | null {
  const team = items.findLast((it) => it.kind === "team");
  return team?.kind === "team" && (watching || (working && team.endedAt === null)) ? team : null;
}

let followed = "";

async function follow(team: TeamItem) {
  if (useEditor.getState().aiRun === null || takenBack()) return;
  const member = Math.min(useAgent.getState().member, team.members.length - 1);
  const now = `${team.at} ${member} ${team.members[member].changes ?? 0}`;
  if (now === followed) return;
  followed = now;
  // An agent that just ended has nothing more to show; its version comes in a moment.
  await show({ member }).catch((e) => console.error("agent_show", e));
}

let drawing = false;

/** Draws the copies that changed, one at a time as each starts a renderer, the one drawn longest ago first. While the video plays they wait. */
async function drawMembers(at: number) {
  if (drawing) return;
  drawing = true;
  const drawn = new Map<number, { changes: number; when: number }>();
  useLooks.setState({ stills: {} });
  try {
    for (;;) {
      const s = useAgent.getState();
      const team = teamShown(s.items, s.status !== "idle", false);
      if (team?.at !== at) return;
      const due = team.members
        .map((m, member) => ({ member, changes: m.changes ?? 0, last: drawn.get(member) }))
        .filter((m) => m.last?.changes !== m.changes)
        .sort((a, b) => (a.last?.when ?? 0) - (b.last?.when ?? 0))[0];
      if (due && !useEditor.getState().playing) {
        drawn.set(due.member, { changes: due.changes, when: performance.now() });
        const still = await drawStill({ member: due.member });
        if (still) useLooks.setState((l) => ({ stills: { ...l.stills, [memberKey(due.member)]: still } }));
      }
      await pause(due ? 250 : 500);
    }
  } finally {
    drawing = false;
  }
}

/** Goes on with one agent: the others stop, and its version goes into the project once it is done. */
export function goWith(member: number) {
  const s = useAgent.getState();
  const team = teamShown(s.items, s.status === "working", false);
  if (!team) return;
  useAgent.setState({ goingWith: { member, asIs: !AT_WORK.has(team.members[member].state) }, member });
  team.members.forEach((m, i) => i !== member && AT_WORK.has(m.state) && stopMember(i));
}

/** The agents ended: the version the user chose goes into the project, or they compare them, beginning with the one they watched. */
async function agentsEnded(items: ChatItem[], watched: number) {
  const { goingWith } = useAgent.getState();
  useAgent.setState({ goingWith: null });
  if (takenBack()) return showProject();
  const made = items.slice(items.findLastIndex((it) => it.kind === "team")).find((it): it is LooksItem => it.kind === "looks");
  const looks = made?.looks ?? [];
  const chosen = goingWith && looks.find((l) => l.member === goingWith.member);
  if (chosen && (chosen.finished || goingWith.asIs) && (await putLook(chosen))) return showProject();
  const first = looks.find((l) => l.member === watched) ?? looks[0];
  if (!first || !useDock.getState().open || useEditor.getState().view !== "editor") return showProject();
  const { stills } = useLooks.getState();
  useLooks.setState({ stills: { ...stills, ...Object.fromEntries(looks.map((l) => [lookKey(l.version), stills[memberKey(l.member)]])) } });
  if (!(await openLooks(looks, first.version))) showProject();
}

let ending = false;

// The lock of the agents' run can come just after their team.
useEditor.subscribe((s, prev) => {
  const agent = useAgent.getState();
  const team = s.aiRun !== null && prev.aiRun === null ? teamShown(agent.items, agent.status !== "idle", false) : null;
  if (team) void follow(team);
});

useAgent.subscribe((s, prev) => {
  if (s.items === prev.items && s.member === prev.member && s.status === prev.status) return;
  const team = teamShown(s.items, s.status !== "idle", false);
  if (team) {
    void follow(team);
    void drawMembers(team.at);
    return;
  }
  const { watching } = useEditor.getState();
  const shown = watching ?? s.goingWith?.member ?? null;
  if (s.status !== "idle" || shown === null || ending) return;
  ending = true;
  void agentsEnded(s.items, shown).finally(() => (ending = false));
});

/** Why the versions cannot be compared now, or null. */
export function compareBlocked(): string | null {
  if (useAgent.getState().status !== "idle") return "Wait for the answer, or stop it";
  if (useEditor.getState().comparing !== null) return "The versions are open at the top of the chat";
  if (useEditor.getState().aiRun) return "Another agent is editing. Wait for it, or stop it in the top bar";
  return null;
}

export async function openLooks(looks: Look[], first = looks[0].version): Promise<boolean> {
  if (compareBlocked()) return false;
  useLooks.setState({ looks, using: false });
  if (!(await showLook(first))) return false;
  void drawLooks(looks);
  return true;
}

async function drawLooks(looks: Look[]) {
  const at = epoch();
  // One after another, as each starts a renderer.
  for (const { version } of looks) {
    if (epoch() !== at || useLooks.getState().looks !== looks) return;
    const still = await drawStill({ version });
    useLooks.setState((s) => ({ stills: { ...s.stills, [lookKey(version)]: still ?? s.stills[lookKey(version)] ?? null } }));
  }
}

export async function showLook(version: number): Promise<boolean> {
  try {
    return await show({ version });
  } catch (e) {
    // Another project took its place, so nobody waits for the version.
    if (errorText(e).startsWith("EPOCH_CHANGED")) return false;
    useEditor.getState().toast({ kind: "error", text: `That version didn't open. ${plainError(errorText(e))}` });
    return false;
  }
}

/** Back to the project as it is. */
export function closeLooks() {
  if (useEditor.getState().comparing === null) return;
  if (useEditor.getState().playing) void api.pause();
  showProject();
}

export async function takeLook() {
  const { looks, using } = useLooks.getState();
  const look = looks.find((l) => l.version === useEditor.getState().comparing?.version);
  if (!look || using) return;
  useLooks.setState({ using: true });
  if (await putLook(look)) closeLooks();
  useLooks.setState({ using: false });
}

// The projects or an agent at work show the project again.
useEditor.subscribe((s, prev) => {
  // Another project numbers its versions from the start too.
  if (s.snap?.sessionEpoch !== prev.snap?.sessionEpoch) useLooks.setState({ stills: {} });
  if (prev.comparing !== null && s.comparing === null) {
    useLooks.setState({ looks: [] });
    if (s.toasts.some((t) => t.text === COMPARING)) useEditor.setState({ toasts: s.toasts.filter((t) => t.text !== COMPARING) });
  }
  if (s.comparing !== null && (s.view === "home" || (s.aiRun && !useLooks.getState().using))) closeLooks();
});
