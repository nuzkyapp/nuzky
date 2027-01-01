/** Several agents on one message: what the AI panel shows of them. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import { settled, withCall, type RunChange, type Step, type ToolCall } from "./agentSteps";

export type TeamMode = "split" | "looks";
export const MOST_AGENTS = 5;

/** What the user chose beside the message. */
export interface TeamAsk {
  agents: number;
  mode: TeamMode;
}

export type MemberState = "working" | "waiting" | "done" | "stopped" | "limit" | "failed" | "interrupted";

/** What an agent on a copy said and did. */
export type MemberItem = { kind: "agent"; text: string } | { kind: "steps"; steps: Step[] };

export interface Member {
  name: string;
  /** What the first agent asked of it. */
  task: string;
  state: MemberState;
  /** Why it stopped, in the agent's words. */
  message: string | null;
  items: MemberItem[];
  /** How many times it changed its copy of the project, so what shows the copy follows it. */
  changes?: number;
}

/** A version an agent made, kept among the project's versions under `version`. */
export interface Look {
  member: number;
  name: string;
  /** What sets it apart, in a few words. */
  about: string;
  version: number;
  session: string;
  finished: boolean;
}

export interface TeamItem {
  kind: "team";
  mode: TeamMode;
  members: Member[];
  /** When the agents started and ended, in ms. */
  at: number;
  endedAt: number | null;
}

export interface LooksItem {
  kind: "looks";
  looks: Look[];
  /** The version last put in the project, by its run, with what that changed; `undone` once it was taken back. */
  used: { version: number; changes: RunChange[] | null; runId: string | null; undone?: boolean } | null;
}

export type TeamEvent =
  | { type: "team"; mode: TeamMode; members: { name: string; task: string }[] }
  | { type: "member"; member: number; event: { type: "text"; text: string } | ({ type: "tool" } & ToolCall) }
  | { type: "memberState"; member: number; state: MemberState; message: string | null }
  | { type: "memberChanged"; member: number }
  | { type: "looks"; looks: Look[] }
  | { type: "together" };

export const isTeamEvent = (e: { type: string }): e is TeamEvent => ["team", "member", "memberState", "memberChanged", "looks", "together"].includes(e.type);

export const AT_WORK = new Set<MemberState>(["working", "waiting"]);

/** An agent's items with its news, as the panel builds the first agent's; `hidden` leaves a tool out. */
function said(items: MemberItem[], event: Extract<TeamEvent, { type: "member" }>["event"], hidden: (tool: string) => boolean): MemberItem[] {
  if (event.type === "tool") return hidden(event.name) ? items : (withCall(items, event) as MemberItem[]);
  const last = items.at(-1);
  return last?.kind === "agent" ? [...items.slice(0, -1), { kind: "agent", text: last.text + event.text }] : [...items, { kind: "agent", text: event.text }];
}

/** The conversation after a team's event, `now` in ms. */
export function withTeam<T extends { kind: string }>(items: T[], e: TeamEvent, now: number, hidden: (tool: string) => boolean): (T | TeamItem | LooksItem)[] {
  if (e.type === "team") {
    const members = e.members.map((m): Member => ({ ...m, state: "waiting", message: null, items: [] }));
    return [...items, { kind: "team", mode: e.mode, members, at: now, endedAt: null }];
  }
  const at = items.findLastIndex((it) => it.kind === "team");
  if (at < 0) return items;
  const team = items[at] as unknown as TeamItem;
  const put = (next: TeamItem) => items.map((it, i) => (i === at ? next : it));
  const change = (i: number, how: (m: Member) => Member) => put({ ...team, members: team.members.map((m, j) => (i === j ? how(m) : m)) });
  if (e.type === "member") return change(e.member, (m) => ({ ...m, items: said(m.items, e.event, hidden) }));
  if (e.type === "memberChanged") return change(e.member, (m) => ({ ...m, changes: (m.changes ?? 0) + 1 }));
  if (e.type === "memberState")
    return change(e.member, (m) => {
      // News of a wait can come after the agent ended.
      if (!AT_WORK.has(m.state) && AT_WORK.has(e.state)) return m;
      return { ...m, state: e.state, message: e.message, items: AT_WORK.has(e.state) ? m.items : (settled(m.items, e.state === "done" ? "done" : "stopped") as MemberItem[]) };
    });
  const ended = put(endedTeam(team, now, "stopped"));
  return e.type === "looks" ? [...ended, { kind: "looks", looks: e.looks, used: null }] : ended;
}

/** The agents that still seemed at work when their message ended `how`. */
export function endedTeam(team: TeamItem, now: number, how: "stopped" | "interrupted"): TeamItem {
  if (team.endedAt !== null) return team;
  return { ...team, endedAt: now, members: team.members.map((m) => (AT_WORK.has(m.state) ? { ...m, state: how, items: settled(m.items, how) as MemberItem[] } : m)) };
}

/** The conversation once its message ended: no agent of it works any more. */
export const withTeamsEnded = <T extends { kind: string }>(items: T[], now: number, how: "stopped" | "interrupted"): T[] =>
  items.map((it) => (it.kind === "team" ? (endedTeam(it as unknown as TeamItem, now, how) as unknown as T) : it));

/** What an agent does now, or how it ended. */
export function memberLine(m: Member): string {
  if (m.state === "waiting") return m.items.length ? "Waiting for its turn on this device" : "Waiting to start";
  if (m.state === "limit") return "Reached the usage limit. The others go on.";
  if (m.state === "failed") return "Stopped with an error. The others go on.";
  if (m.state === "stopped") return "Stopped";
  if (m.state === "interrupted") return "Interrupted";
  const steps = m.items.flatMap((it) => (it.kind === "steps" ? it.steps : []));
  const step = steps.findLast((s) => s.status === "running") ?? steps.at(-1);
  if (m.state === "done") return "Done";
  return step ? [step.title, step.detail].filter(Boolean).join(" · ") : "Starting";
}

export const MODE_NAMES: Record<TeamMode, string> = { split: "Split the work", looks: "Different looks" };
export const MODE_LINES: Record<TeamMode, string> = { split: "One video, made together", looks: "A version from each, you pick one" };

/** What a message costs against one agent, as docs/AI-ARCHITECTURE.md measured it: each look is a whole edit, and up to twice as much as one agent makes of a short message, while parts of one video share it. */
export const costOf = ({ agents, mode }: TeamAsk) => (mode === "looks" ? `about ${agents} to ${2 * agents}×` : "about 1.5 to 2.5×");

/** What went with the message, under it. */
export const teamContext = ({ agents, mode }: TeamAsk) => `${agents} agents · ${MODE_NAMES[mode]}`;
export const lookName = (look: Look) => `Version ${look.member + 1} · ${look.name}`;
