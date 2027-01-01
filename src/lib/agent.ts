import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { errorText, plainError } from "./api";
import { check as checkChatGpt, planReady, useChatGpt } from "./chatgpt";
import { forgetChatGptModels, loadModels as loadAgentModels, resolved, useModels } from "./models";
import { downloadModels, loadModels, useCover } from "./cover";
import { useDock } from "./dock";
import { languageName } from "./transcript";
import { HIDDEN, OFFER, chatTitle, jobTitle, offered, settled, toolName, withCall, type AiTask, type Attachment, type ChatSummary as Summary, type Choice, type PromptContext, type RunChange, type Step } from "./agentSteps";
import { AT_WORK, isTeamEvent, teamContext, withTeam, withTeamsEnded, type LooksItem, type TeamAsk, type TeamEvent, type TeamItem, type TeamMode } from "./agentTeam";
import { useEditor } from "./store";
import { graphicName } from "./graphics";
import { formatTime } from "./time";
import { shapeName } from "./shapes";
import { useSandbox } from "./system";
import type { Clip, Project, Snapshot, TeamStyleProposal, TimeRange } from "./types";

export type { AiTask, Attachment, Choice, PromptContext, RunChange, Step } from "./agentSteps";

/**
 * An agent the panel can run: the user's own installed Claude Code, Codex, OpenCode or Gemini (Google's Antigravity CLI, `antigravity`), or ChatGPT
 * on the user's plan, which runs in Nuzky.
 */
export type AgentId = CliAgentId | "chatgpt";
export type CliAgentId = "claude" | "codex" | "opencode" | "antigravity";
export interface AgentInfo {
  id: CliAgentId;
  name: string;
  /** Where the executable was found, or null when it is not installed. */
  path: string | null;
  version: string | null;
}

/** What went wrong with a turn, so the panel can say what to do next. */
/** `SESSION_GONE`: the chat can't go on. Claude Code, Codex, OpenCode or Gemini no longer has the conversation a reopened chat would continue, or it grew longer than ChatGPT can read. */
export type AgentErrorCode = "NOT_INSTALLED" | "NOT_SIGNED_IN" | "USAGE_LIMIT" | "PLAN_UNAVAILABLE" | "AGENT_FAILED" | "SESSION_GONE";

/** Events from the backend for one chat, in order. */
export type AgentEvent =
  | { chat: string; type: "text"; text: string }
  | { chat: string; type: "tool"; id: string; name: string; status: "running" | "done" | "failed"; input?: unknown }
  | ({ chat: string } & TeamEvent)
  | { chat: string; type: "done"; stopped: boolean }
  | { chat: string; type: "error"; code: AgentErrorCode; message: string };

/** What a run that ended changed: sent just before it ends, and again with what the cut removed once counted or once the agent took back part of it. */
interface RunSummary {
  /** The run, or the first one that answered the same message, whose undo step it joined; `changes` count them all. */
  runId: string;
  changes: RunChange[];
  /** The project differs from before that step, so Undo has something to take back. */
  changed: boolean;
  /** It cut something out of the video, so a recap can show it. */
  cut: boolean;
}

/** A job the agent started that runs on after its turn, as the backend reports it. */
export interface AgentJob {
  job_id: string;
  kind: string;
  status: "running" | "done" | "failed" | "cancelled";
  progress: number | null;
  cancel_requested: boolean;
  error: string | null;
}

export type ChatItem =
  /** `at`: when it was sent, in ms. */
  | { kind: "user"; text: string; context: string | null; at?: number; attachments?: Attachment[]; task?: AiTask }
  /** `ended`: a tool call the panel does not show came after it, so the agent's next words are a new message. */
  | { kind: "agent"; text: string; ended?: boolean }
  | { kind: "steps"; steps: Step[] }
  | { kind: "options"; id: string; question: string | null; options: Choice[]; chosen: string | null }
  | {
      kind: "run";
      label: string;
      /** It changed the project, so Undo has something to take back. */
      changed: boolean;
      stopped: boolean;
      changes: RunChange[] | null;
      runId: string | null;
      /** It cut something a recap can show. */
      cut: boolean;
      /** It was taken back, here, with the editor's Undo or by the agent, and not made again since. */
      undone?: boolean;
    }
  | { kind: "stopped" }
  | TeamItem
  | LooksItem
  /** What the agent proposes for the style of the team the video is for, called `name`, and what the person decided. */
  | { kind: "teamStyle"; name: string; proposal: TeamStyleProposal; decided: "accepted" | "refused" | null; undone?: boolean }
  /** `retry`: the message that failed after the agent had begun answering, for Try again, with what was attached to it. */
  | { kind: "error"; code: AgentErrorCode; message: string; retry?: string; retryAttachments?: Attachment[]; retryTask?: AiTask };

/** A chat this project keeps, as the list of past chats shows it. */
export type ChatSummary = Summary<AgentId>;

/** What the panel is about: the open project, or the creator's style on the Your style page. */
export type AiAbout = "project" | "style";

interface AgentState {
  agents: AgentInfo[] | null;
  agentsError: string | null;
  agent: AgentId;
  chat: string | null;
  /** How many items came from a reopened chat: their runs can no longer be undone and their choices no longer answered. */
  pastCount: number | null;
  /** The chats this project keeps, newest first; null until loaded. */
  chats: ChatSummary[] | null;
  /** The message being answered, so Stop reaches it even while it is starting. */
  turn: string | null;
  items: ChatItem[];
  /** What the agent left running when its turn ended, such as an export it asked about; Stop stops it. One that failed meanwhile stays to say so. */
  jobs: AgentJob[];
  status: "idle" | "working" | "stopping";
  /** When the current answer started, in ms; it survives moving the panel. */
  startedAt: number | null;
  draft: string;
  /** Attached to the draft. */
  attachments: Attachment[];
  /** Attachments still being read, which the message waits for. */
  attaching: number;
  /** How many of the files dragged over the chat it takes; null while none are over it. */
  fileDrop: number | null;
  /** What the last message was about, so a choice or Try again stays on it. */
  about: AiAbout;
  /** Context chips the user removed from the next message. */
  dropSelection: boolean;
  dropPlayhead: boolean;
  frame: boolean;
  /** Make a thumbnail is in the field: the message asks for a cover and a YouTube thumbnail, the text is an optional note. */
  thumbnail: boolean;
  /** How many agents the next message goes to, and how they work when it is several. */
  agentCount: number;
  teamMode: TeamMode;
  /** The team the last message asked for. */
  sentTeam: TeamAsk | null;
  /** The agent of the team whose work the panel shows. */
  member: number;
  /** The agent the user went with before all were done: its version goes into the project by itself. `asIs`: it had ended already. */
  goingWith: { member: number; asIs: boolean } | null;
  /** Sent while the agent worked, but it could not take it in that turn: it goes as the next message once the turn ends. `stopped`: Codex stopped for it. */
  next: { text: string; context: PromptContext; stopped: boolean } | null;
  /** The language the agent was asked to translate the captions into, until its turn ends. */
  translating: string | null;
  /** The pauses the intro's request in the field means, which go with it while its words stay (src/lib/intro.ts). */
  pauses: { text: string; ranges: TimeRange[] } | null;
}

const AGENT_KEY = "nuzky.aiAgent";
const TEAM_KEY = "nuzky.aiTeamMode";

const AGENTS: AgentId[] = ["claude", "codex", "opencode", "chatgpt", "antigravity"];
const usable = (a: AgentInfo) => !!a.path;

export function agentName(id: AgentId, agents = useAgent.getState().agents): string {
  if (id === "antigravity") return "Gemini";
  return id === "chatgpt" ? "ChatGPT" : (agents?.find((a) => a.id === id)?.name ?? { claude: "Claude Code", codex: "Codex", opencode: "OpenCode" }[id]);
}

/** Gemini's Antigravity CLI takes only text from another app, so it gets no attachments and no frame. */
export const seesPictures = (agent: AgentId) => agent !== "antigravity";

/** Whether any agent can answer: an installed one, or ChatGPT signed in with its plan allowed. */
export const anyAgent = () => !!useAgent.getState().agents?.some(usable) || planReady(useChatGpt.getState().status);

export const useAgent = create<AgentState>(() => ({
  agents: null,
  agentsError: null,
  agent: AGENTS.includes(localStorage.getItem(AGENT_KEY) as AgentId) ? (localStorage.getItem(AGENT_KEY) as AgentId) : "claude",
  chat: null,
  pastCount: null,
  chats: null,
  turn: null,
  items: [],
  jobs: [],
  status: "idle",
  startedAt: null,
  about: "project",
  draft: "",
  attachments: [],
  attaching: 0,
  fileDrop: null,
  dropSelection: false,
  dropPlayhead: false,
  frame: false,
  thumbnail: false,
  agentCount: 1,
  teamMode: localStorage.getItem(TEAM_KEY) === "split" ? "split" : "looks",
  sentTeam: null,
  member: 0,
  goingWith: null,
  next: null,
  translating: null,
  pauses: null,
}));

const agentApi = {
  list: () => invoke<AgentInfo[]>("agent_list"),
  send: (agent: AgentId, chat: string, turn: string, text: string, context: PromptContext, model: string | null, effort: string | null, team: TeamAsk | null) =>
    invoke<void>("agent_send", { agent, chat, turn, text, context, model, effort, team }),
  stopMember: (member: number) => invoke<void>("agent_stop_member", { member }),
  stop: (turn: string) => invoke<void>("agent_stop", { turn }),
  /** Whether the working agent took the message in this turn, it goes next, or Codex stopped for it to go next. */
  steer: (turn: string, text: string, context: PromptContext) => invoke<"taken" | "next" | "stopped">("agent_steer", { turn, text, context }),
  jobs: () => invoke<AgentJob[]>("agent_jobs"),
  chats: () => invoke<ChatSummary[]>("agent_chats"),
  open: (chat: string) => invoke<{ id: string; agent: AgentId; items: ChatItem[] }>("agent_chat_open", { chat }),
  save: (chat: string, title: string, items: ChatItem[]) => invoke<void>("agent_chat_save", { chat, title, items }),
};

/** What a job the agent left running is doing, with its percentage once known, or why it failed. */
export function jobText(job: AgentJob): string {
  const title = jobTitle(job.kind);
  if (job.status === "failed") return `${title} failed. ${plainError(job.error ?? "")}`;
  if (job.cancel_requested) return "Stopping…";
  return job.progress === null ? `${title}…` : `${title} ${Math.round(job.progress * 100)}%`;
}

/** Why several agents cannot work on the next message, or null. Only Claude Code lets another agent go on from what the first one read. */
export function teamBlocked(agent = useAgent.getState().agent): string | null {
  return agent === "claude" ? null : `Several agents work only with Claude Code for now, not with ${agentName(agent)}`;
}

export const chooseCount = (agentCount: number) => useAgent.setState({ agentCount });

export function chooseTeamMode(teamMode: TeamMode) {
  localStorage.setItem(TEAM_KEY, teamMode);
  useAgent.setState({ teamMode });
}

/** Stops one agent of the team; what it did so far stays, and the others go on. */
export function stopMember(member: number) {
  void agentApi.stopMember(member).catch((e) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) }));
}

export async function loadAgents() {
  try {
    void checkChatGpt(false);
    const agents = await agentApi.list();
    const s = useAgent.getState();
    // Keep the chosen agent when it is installed or ChatGPT; otherwise pick one that is installed, or else ChatGPT.
    const chosen = s.agent === "chatgpt" ? s.agent : (agents.find((a) => a.id === s.agent && usable(a)) ?? agents.find(usable))?.id;
    useAgent.setState({ agents, agentsError: null, agent: chosen ?? "chatgpt" });
  } catch (e) {
    useAgent.setState({ agentsError: plainError(errorText(e)) });
  }
}

export function chooseAgent(agent: AgentId) {
  const s = useAgent.getState();
  if (s.agent === agent || s.status !== "idle") return;
  localStorage.setItem(AGENT_KEY, agent);
  // Another agent does not know this conversation, so it starts a new one; the draft stays.
  useAgent.setState({ agent, ...endChat() });
}

export function newChat() {
  if (useAgent.getState().status !== "idle") return;
  useAgent.setState(endChat());
}

/** A new conversation stops what the old one left running. */
function endChat() {
  const { turn } = useAgent.getState();
  if (turn) void agentApi.stop(turn).catch((e) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) }));
  return { chat: null, pastCount: null, items: [], jobs: [] };
}

/** Lists the chats the open project keeps. */
export async function loadChats() {
  const epoch = useEditor.getState().snap?.sessionEpoch;
  try {
    const chats = await agentApi.chats();
    // Another project may have opened meanwhile.
    if (useEditor.getState().snap?.sessionEpoch === epoch) useAgent.setState({ chats });
  } catch (e) {
    useAgent.setState({ chats: [] });
    useEditor.getState().toast({ kind: "error", text: `Your past chats didn't load. ${plainError(errorText(e))}` });
  }
}

/** What was typed in each chat of this session, so a draft stays with its own chat. */
const drafts = new Map<string | null, { draft: string; attachments: Attachment[] }>();

/** Opens a chat the project keeps, to read and continue it; it stops what the current one left running. */
export async function openChat(id: string) {
  const s = useAgent.getState();
  if (s.status !== "idle" || s.chat === id) return;
  const epoch = useEditor.getState().snap?.sessionEpoch;
  try {
    const opened = await agentApi.open(id);
    if (useAgent.getState().status !== "idle" || useEditor.getState().snap?.sessionEpoch !== epoch) return;
    // What was still running when Nuzky closed did not finish.
    const items = withTeamsEnded(settled(opened.items ?? [], "interrupted"), Date.now(), "interrupted");
    const { chat, draft, attachments } = useAgent.getState();
    drafts.set(chat, { draft, attachments });
    useAgent.setState({ ...endChat(), agent: opened.agent, chat: opened.id, items, pastCount: items.length, draft: "", attachments: [], ...drafts.get(opened.id) });
    // Saved again as the chat last used, so the project reopens it next time.
    void saveChat(opened.id, items);
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: `That chat didn't open. ${plainError(errorText(e))}` });
    void loadChats();
  }
}

/** Keeps the chat with its project: after each turn, and when something in it changes between turns. */
export async function saveChat(chat: string, items: ChatItem[]) {
  // A problem is about that moment: reopened, its Try again would no longer be about it.
  // What was said on the Your style page, which shares the conversation, is about every project.
  let style = false;
  const kept = items.filter((it) => {
    if (it.kind === "user") style = it.context === "Your style";
    return !style && it.kind !== "error";
  });
  const first = kept.find((i) => i.kind === "user");
  if (first?.kind !== "user") return;
  const title = chatTitle(first);
  try {
    await agentApi.save(chat, title, kept);
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: `This chat wasn't saved. ${plainError(errorText(e))}` });
    return;
  }
  void loadChats();
}

let watching = false;
/** Shows what the agent left running when its turn ended, until it ends or another turn starts. */
async function watchJobs() {
  if (watching) return;
  watching = true;
  try {
    while (useAgent.getState().status === "idle") {
      const chat = useAgent.getState().chat;
      const all = await agentApi.jobs();
      const s = useAgent.getState();
      if (s.status !== "idle" || s.chat !== chat) break;
      // One the panel showed that failed says so until the next message.
      const shown = new Set(s.jobs.map((j) => j.job_id));
      const jobs = all.filter((j) => j.status === "running" || (j.status === "failed" && shown.has(j.job_id)));
      useAgent.setState({ jobs });
      if (!jobs.some((j) => j.status === "running")) break;
      await new Promise((resolve) => window.setTimeout(resolve, 500));
    }
  } finally {
    watching = false;
  }
}

/** What the next message would carry, as the chips show it. */
/** How many agents a message goes to now, when several work on it. */
function teamAtWork(s: AgentState): number {
  const team = s.status === "idle" ? undefined : s.items.findLast((it) => it.kind === "team");
  return team?.kind === "team" && team.endedAt === null ? team.members.filter((m) => AT_WORK.has(m.state)).length : 0;
}

/** The selected clips a message can name: of a copy on show, several agents know only those all of them started from. */
export function selectionToSend({ selection, own, watching }: Pick<ReturnType<typeof useEditor.getState>, "selection" | "own" | "watching">, s: AgentState): string[] {
  if (watching === null || !own || teamAtWork(s) < 2) return selection;
  const shared = new Set(own.project.tracks.flatMap((t) => t.clips.map((c) => c.id)));
  return selection.every((id) => shared.has(id)) ? selection : selection.filter((id) => shared.has(id));
}

function promptContext(about: AiAbout, attachments: Attachment[]): PromptContext {
  if (about === "style") return { selection: null, playheadUs: null, frame: false, style: true, thumbnail: false, attachments };
  const { timeUs } = useEditor.getState();
  const selection = selectionToSend(useEditor.getState(), useAgent.getState());
  const { dropSelection, dropPlayhead, frame, thumbnail, agent } = useAgent.getState();
  return {
    selection: dropSelection || selection.length === 0 ? null : [...selection],
    playheadUs: dropPlayhead ? null : Math.round(timeUs),
    frame: frame && seesPictures(agent),
    style: false,
    thumbnail,
    attachments,
  };
}

/** Attaches pictures and videos to the draft: files the user chose or dropped on the chat, or what they pasted. */
export async function attach(files: (string | File)[]) {
  const { chat, agent } = useAgent.getState();
  if (!seesPictures(agent)) return useEditor.getState().toast({ kind: "info", text: `${agentName(agent)} can't see pictures here.` });
  useAgent.setState((s) => ({ attaching: s.attaching + files.length }));
  for (const file of files) {
    try {
      const attached =
        typeof file === "string"
          ? await invoke<Attachment>("agent_attach_file", { path: file })
          : await invoke<Attachment>("agent_attach_pasted", new Uint8Array(await file.arrayBuffer()), { headers: { "x-name": encodeURIComponent(file.name) } });
      const add = (list: Attachment[]) => (list.some((a) => a.path === attached.path) ? list : [...list, attached]);
      // Another saved chat opened meanwhile: it goes with the draft of the chat it was added in. A new chat's draft is not kept, so it stays in sight.
      if (chat === null || useAgent.getState().chat === chat) useAgent.setState((s) => ({ attachments: add(s.attachments) }));
      else drafts.set(chat, { draft: drafts.get(chat)?.draft ?? "", attachments: add(drafts.get(chat)?.attachments ?? []) });
    } catch (e) {
      useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
    } finally {
      useAgent.setState((s) => ({ attaching: s.attaching - 1 }));
    }
  }
}

/** The attached file's own picture, larger than its preview, as a data URL. */
export const attachmentPicture = (path: string) => invoke<string>("agent_attachment_picture", { path });

export function detach(path: string) {
  useAgent.setState((s) => ({ attachments: s.attachments.filter((a) => a.path !== path) }));
}

export function clipName(clip: Clip, project: Project): string {
  const c = clip.content;
  if (c.type === "media") return project.assets.find((a) => a.id === c.assetId)?.name ?? "Missing media";
  if (c.type === "text") return c.text.trim().split("\n")[0].trim() || "Title";
  return c.type === "shape" ? shapeName(c.kind) : c.type === "graphic" ? graphicName(c.scene) : "Adjustment layer";
}

/** What went with a message, in the words under it; one selected clip by its name. */
function contextLine(c: PromptContext): string | null {
  if (c.style) return "Your style";
  const parts: string[] = c.thumbnail ? ["Make a thumbnail"] : [];
  const project = useEditor.getState().snap?.project;
  const one = c.selection?.length === 1 && project ? project.tracks.flatMap((t) => t.clips).find((clip) => clip.id === c.selection![0]) : undefined;
  if (c.selection) parts.push(one && project ? clipName(one, project) : c.selection.length === 1 ? "1 clip" : `${c.selection.length} clips`);
  if (c.playheadUs !== null) parts.push(`${c.frame ? "Frame" : "Playhead"} ${formatTime(c.playheadUs)}`);
  return parts.length ? parts.join("  ·  ") : null;
}

export function contextParts(context: string) {
  const [, lead = "", name = "", time = "", team = ""] = context.match(/^(Make a thumbnail  ·  )?(.*?)((?:  ·  (?:Playhead|Frame) [\d:.]+)?(?: · (?=\d+ agents · [^·]+$))?)(\d+ agents · [^·]+)?$/s) ?? [];
  return { lead, name, time, team };
}

/** Why the panel can't run an agent that has no path. */
export const missingAgent = (id: AgentId) => (useSandbox.getState().allowPrograms ? `Flatpak keeps Nuzky from starting ${agentName(id)}` : `${agentName(id)} is not installed`);

/** Why a message cannot be sent right now, or null; `thumbnail`: whether it asks for one. */
export function sendBlocked(thumbnail = useAgent.getState().thumbnail): string | null {
  const s = useAgent.getState();
  const { snap } = useEditor.getState();
  if (snap?.elsewhere) return `You're editing this project on ${snap.elsewhere}. Choose Edit here to ask the AI`;
  if (snap?.readOnly) return "This project is open to look at only. Edit a copy to ask the AI";
  if (s.agent === "chatgpt") {
    const { status } = useChatGpt.getState();
    const error = useModels.getState().errors.chatgpt;
    if (status?.state !== "signedIn") return "Sign in to ChatGPT first";
    if (!status.plan) return "Allow Nuzky to use your ChatGPT plan first";
    if (!resolved("chatgpt").model) return error ? `Your ChatGPT models didn't load. ${error}` : "Loading your ChatGPT models…";
  } else if (s.agents && !s.agents.find((a) => a.id === s.agent)?.path) return missingAgent(s.agent);
  if (!seesPictures(s.agent) && s.attachments.length) return `${agentName(s.agent)} can't see pictures here. Remove them to send`;
  if (s.status !== "idle") return "Wait for the answer, or stop it";
  if (useEditor.getState().comparing !== null) return "Use a version or keep the project as it is first";
  const last = s.items[s.items.length - 1];
  if (last?.kind === "error" && last.code === "SESSION_GONE") return "Start a new chat to send this";
  if (useEditor.getState().aiRun) return "Another agent is editing. Wait for it, or stop it in the timeline";
  const models = useCover.getState().models;
  if (thumbnail && models?.unavailable) return "Finding faces doesn't work on this computer, so the AI can't make a thumbnail here";
  if (thumbnail && models && !models.downloaded) return `Download the cover models first (${models.sizeMb} MB)`;
  return null;
}

/** Puts Make a thumbnail in the field of the AI panel, opening it: a note such as the hook is optional. */
export function makeThumbnail() {
  void loadModels();
  useAgent.setState({ thumbnail: true });
  useDock.setState({ open: true });
  // The panel may only now be drawn.
  window.setTimeout(() => document.querySelector<HTMLTextAreaElement>('aside[aria-label="AI"] textarea')?.focus(), 0);
}

/** Why Make it with AI cannot start now, or null; missing cover models are no reason, as it downloads them first. */
export function coverAiBlocked(): string | null {
  if (useCover.getState().models?.unavailable) return "Finding faces doesn't work on this computer, so the AI can't make a cover here";
  return sendBlocked(false);
}

/** Make it with AI in the cover editor: the agent picks the frame and writes the hook at once, after downloading the cover models when they are missing. */
export function makeCoverWithAi() {
  if (coverAiBlocked()) return;
  const start = () => {
    // The agent may have started answering while the models downloaded.
    const blocked = coverAiBlocked();
    if (blocked) return useEditor.getState().toast({ kind: "info", text: `Make it with AI did not start. ${blocked}.` });
    useAgent.setState({ thumbnail: true });
    useDock.setState({ open: true });
    void send("", "project");
  };
  const models = useCover.getState().models;
  if (models && !models.downloaded) void downloadModels(start);
  else start();
}

/** Why the captions cannot be translated with the AI now, or null. */
export function translateBlocked(): string | null {
  const { agents, agentsError } = useAgent.getState();
  if (!agents && !planReady(useChatGpt.getState().status)) return agentsError ? `Nuzky couldn't look for your AI. ${agentsError}` : "Looking for your AI…";
  if (!anyAgent()) return "Connect an AI in the AI panel to translate captions";
  return sendBlocked(false);
}

/**
 * Asks the agent picked in the AI panel to translate the captions of the speech into `language`, opening the panel:
 * it reads them with translate_captions, translates them itself and writes them in one run, which Undo takes back.
 */
export function translateCaptions(language: string) {
  if (translateBlocked()) return;
  useDock.setState({ open: true });
  void send(`Translate the captions into ${languageName(language)}.`, "project", [], { type: "translate", language });
  // After send, which starts the turn; it ends when the turn does.
  if (useAgent.getState().status === "working") useAgent.setState({ translating: language });
}

/**
 * The palette's Ask: goes to the editor, as the AI works on the open project, and opens the AI panel. It sends `text`
 * when the agent can take a message now; otherwise `text` waits in an empty field, which takes the keyboard, so
 * nothing typed there before is lost.
 */
export async function askAgent(text: string) {
  useEditor.setState({ view: "editor", launcherOpen: false });
  useDock.setState({ open: true });
  if (useAgent.getState().agents === null) await loadAgents();
  if (anyAgent() && !sendBlocked()) {
    void send(text, "project", []);
    return;
  }
  const s = useAgent.getState();
  if (!s.draft.trim()) useAgent.setState({ draft: text });
  else useEditor.getState().toast({ kind: "info", text: "Your unsent message stays in the AI field. Send or clear it first." });
  window.setTimeout(() => document.querySelector<HTMLTextAreaElement>('aside[aria-label="AI"] textarea')?.focus(), 0);
}

/** `attachments`: what goes with it; by default the draft's, when it sends the draft. `task`: the button that asks. */
export async function send(text = useAgent.getState().draft.trim(), about: AiAbout = useAgent.getState().about, attachments?: Attachment[], task?: AiTask) {
  const s = useAgent.getState();
  const fromDraft = text === s.draft.trim();
  const attached = attachments ?? (fromDraft ? s.attachments : []);
  if ((!text && !attached.length && !(s.thumbnail && about === "project")) || sendBlocked()) return;
  const pauses = about === "project" && s.pauses?.text === text ? s.pauses.ranges : undefined;
  const context = { ...promptContext(about, attached), ...(task ? { task } : {}), ...(pauses ? { pauses } : {}) };
  const thumbnailOnly = !text && context.thumbnail;
  // A cover, or a talk about the style, is one agent's work.
  const team = s.agentCount > 1 && !teamBlocked(s.agent) && about === "project" && !context.thumbnail ? { agents: s.agentCount, mode: s.teamMode } : null;
  const under = [contextLine(thumbnailOnly ? { ...context, thumbnail: false } : context), team && teamContext(team)].filter(Boolean).join(" · ");
  useAgent.setState({
    // Earlier problems are over once a new message goes; their Try again would send this one.
    items: [
      ...s.items.filter((i) => i.kind !== "error"),
      { kind: "user", text: thumbnailOnly ? "Make a thumbnail" : text, context: under || null, at: Date.now(), ...(attached.length ? { attachments: attached } : {}), ...(task ? { task } : {}) },
    ],
    agentCount: 1,
    sentTeam: team,
    member: 0,
    goingWith: null,
    about,
    draft: fromDraft ? "" : s.draft,
    attachments: attachments === undefined && fromDraft ? [] : s.attachments,
    dropSelection: false,
    dropPlayhead: false,
    frame: false,
    thumbnail: false,
  });
  await start(text, context, team);
}

/** Why a message cannot go to the agent while it works, or null. */
export function steerBlocked(): string | null {
  const s = useAgent.getState();
  if (s.status === "stopping") return "Wait until it stops";
  if (s.thumbnail) return "Make a thumbnail waits for the answer, or stop it";
  if (!seesPictures(s.agent) && s.attachments.length) return `${agentName(s.agent)} can't see pictures here. Remove them to send`;
  // A second would go with the first one's selection and playhead.
  if (s.next || steering) return `${agentName(s.agent)} answers your last message first`;
  return null;
}

/** The turn's end waits for a message on its way to the working agent, as that decides whether it goes next. */
let steering: Promise<unknown> | null = null;

/** Sends a message to the agent while it works: it takes it at its next step, or as the next message when it cannot in this turn. */
export async function steer(text = useAgent.getState().draft.trim()) {
  const s = useAgent.getState();
  const fromDraft = text === s.draft.trim();
  const attached = fromDraft ? s.attachments : [];
  if ((!text && !attached.length) || s.status !== "working" || !s.turn || steerBlocked()) return;
  const context = promptContext(s.about, attached);
  const shown = { kind: "user" as const, text, context: contextLine(context), at: Date.now(), ...(attached.length ? { attachments: attached } : {}) };
  useAgent.setState({
    items: [...s.items, shown],
    draft: fromDraft ? "" : s.draft,
    attachments: fromDraft ? [] : s.attachments,
    dropSelection: false,
    dropPlayhead: false,
    frame: false,
  });
  const call = agentApi.steer(s.turn, text, context);
  const mine = (steering = call.catch(() => null));
  let steered;
  try {
    steered = await call;
  } catch (e) {
    // It did not reach the agent, so it is not part of the conversation.
    useAgent.setState((now) => ({ items: now.items.filter((it) => it !== shown), draft: now.draft ? `${text}\n${now.draft}` : text, attachments: [...attached, ...now.attachments] }));
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
    return;
  } finally {
    if (steering === mine) steering = null;
  }
  if (steered === "taken" || useAgent.getState().chat !== s.chat) return;
  useAgent.setState({ next: { text, context, stopped: steered === "stopped" } });
}

/** Starts a turn for a message the conversation already shows. */
async function start(text: string, context: PromptContext, team: TeamAsk | null = null) {
  const s = useAgent.getState();
  // The chat is named here, before sending, so even an agent that fails at once is heard.
  const chat = s.chat ?? crypto.randomUUID();
  const turn = crypto.randomUUID();
  useAgent.setState({ chat, turn, jobs: [], status: "working", startedAt: Date.now() });
  try {
    const { model, effort } = resolved(s.agent);
    await agentApi.send(s.agent, chat, turn, text, context, model?.slug ?? null, effort, team);
    // Kept from its first message, so a crash during the answer does not lose the chat.
    if (useAgent.getState().chat === chat) void saveChat(chat, useAgent.getState().items);
  } catch (e) {
    const text = errorText(e);
    const code = (["NOT_INSTALLED", "SESSION_GONE"] as const).find((code) => text.startsWith(code));
    fail(code ?? "AGENT_FAILED", plainError(text));
    void watchJobs();
  }
}

/** Answers the agent's question with the option picked. */
export function choose(id: string, label: string) {
  if (sendBlocked()) return;
  useAgent.setState((s) => ({ items: s.items.map((it) => (it.kind === "options" && it.id === id ? { ...it, chosen: label } : it)) }));
  void send(label);
}

export async function stop() {
  const { turn, status, jobs } = useAgent.getState();
  const between = status === "idle" && jobs.some((j) => j.status === "running");
  if (!turn || (status !== "working" && !between)) return;
  useAgent.setState(between ? { jobs: jobs.map((j) => ({ ...j, cancel_requested: true })) } : { status: "stopping" });
  try {
    await agentApi.stop(turn);
  } catch (e) {
    if (!between) useAgent.setState({ status: "working" });
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

/**
 * Ends the turn with an error. A turn that failed before the agent answered gives its message back
 * to the field, so it is never lost; the user message leaves the conversation then. One that failed
 * later keeps its message on the error, for Try again.
 */
function fail(code: AgentErrorCode, message: string) {
  const s = useAgent.getState();
  let items = withTeamsEnded(settled(s.items, "interrupted"), Date.now(), "interrupted");
  let draft = s.draft;
  let attachments = s.attachments;
  let retry: string | undefined;
  let retryAttachments: Attachment[] | undefined;
  let retryTask: AiTask | undefined;
  const last = items[items.length - 1];
  // A message waiting for the next turn goes back to the field; it is the last one shown when nothing came after it.
  if (s.next && last?.kind !== "user") {
    draft = draft ? `${s.next.text}\n${draft}` : s.next.text;
    attachments = [...s.next.context.attachments, ...attachments];
  }
  if (last?.kind === "user") {
    // With the messages sent while it worked, which it did not answer either.
    const unanswered = items.slice(items.findLastIndex((it) => it.kind !== "user") + 1);
    items = items.slice(0, -unanswered.length);
    draft = [...unanswered.map((it) => (it.kind === "user" ? it.text : "")), ...(draft ? [draft] : [])].filter(Boolean).join("\n");
    attachments = [...unanswered.flatMap((it) => (it.kind === "user" ? (it.attachments ?? []) : [])), ...attachments];
  } else {
    const asked = [...items].reverse().find((i) => i.kind === "user");
    retry = asked?.kind === "user" ? asked.text : undefined;
    retryAttachments = asked?.kind === "user" ? asked.attachments : undefined;
    retryTask = asked?.kind === "user" ? asked.task : undefined;
  }
  useAgent.setState({ items: [...items, { kind: "error", code, message, retry, retryAttachments, retryTask }], draft, attachments, status: "idle", next: null, translating: null });
  // The sign-in ended or lost the plan meanwhile: the panel stops saying it uses the plan.
  if (s.agent === "chatgpt" && (code === "NOT_SIGNED_IN" || code === "PLAN_UNAVAILABLE")) void checkChatGpt(false);
}

/** A turn's last event waits for the news that the project is unlocked. */
let unlocking = false;

/** Resolves once `panelRunEnded` has heard of the open run's end; news that got lost holds nothing up for long. */
function lockGone(): Promise<void> {
  return new Promise((resolve) => {
    const late = window.setTimeout(done, 3000);
    const off = useEditor.subscribe((now) => !now.aiRun && done());
    function done() {
      window.clearTimeout(late);
      off();
      // A snapshot can say so just before the run's own news.
      window.setTimeout(resolve, 100);
    }
  });
}

function onEvent(e: AgentEvent) {
  const s = useAgent.getState();
  if (e.chat !== s.chat) return;
  if ((e.type === "done" || e.type === "error") && steering) return void steering.then(() => onEvent(e));
  // Nuzky keeps the agent's run as its turn ends, which says so on another way here: its card belongs to this message,
  // and the next one is refused while a run is open.
  if ((e.type === "done" || e.type === "error") && useEditor.getState().aiRun && !unlocking) {
    unlocking = true;
    return void lockGone().then(() => {
      onEvent(e);
      unlocking = false;
    });
  }
  const items = [...s.items];
  const last = items[items.length - 1];
  if (isTeamEvent(e)) {
    useAgent.setState({ items: withTeam(items, e, Date.now(), (tool) => HIDDEN.has(toolName(tool))) });
  } else if (e.type === "text") {
    // A card about the team's style that came in the middle of a sentence does not break it.
    const at = items.findLastIndex((it) => it.kind !== "teamStyle");
    const said = items[at];
    if (said?.kind === "agent" && !said.ended) items[at] = { kind: "agent", text: said.text + e.text };
    else items.push({ kind: "agent", text: e.text });
    useAgent.setState({ items });
  } else if (e.type === "tool") {
    const name = toolName(e.name);
    if (HIDDEN.has(name)) {
      if (last?.kind === "agent" && !last.ended) {
        items[items.length - 1] = { ...last, ended: true };
        useAgent.setState({ items });
      }
      return;
    }
    if (name === OFFER) {
      const offer = offered(e.input);
      if (offer && !items.some((it) => it.kind === "options" && it.id === e.id)) useAgent.setState({ items: [...items, { kind: "options", id: e.id, chosen: null, ...offer }] });
      return;
    }
    useAgent.setState({ items: withCall(items, e, s.status === "stopping") });
  } else if (e.type === "error") {
    fail(e.code, e.message);
    void watchJobs();
  } else {
    // Codex stops for a message sent while it worked, which then goes next; the user's Stop, also the one in the timeline, sends nothing more.
    const next = s.status === "working" && (!e.stopped || s.next?.stopped) ? s.next : null;
    const stopped = e.stopped && !next;
    // A stopped turn marks the step it was on; one that changed nothing says so.
    const marked = withTeamsEnded(settled(items, e.stopped ? "stopped" : "done"), Date.now(), "stopped");
    const turnStart = marked.map((it) => it.kind).lastIndexOf("user") + 1;
    const turn = marked.slice(turnStart);
    // What the turn changed comes last, after the agent's closing words.
    // A run of a stopped turn was stopped, whether by the panel's Stop or the one in the timeline.
    const runs = turn.filter((it) => it.kind === "run").map((it) => (stopped ? { ...it, stopped: true } : it));
    const looks = turn.filter((it) => it.kind === "looks");
    const ordered = [...marked.slice(0, turnStart), ...turn.filter((it) => it.kind !== "run" && it.kind !== "looks" && it.kind !== "teamStyle"), ...runs, ...looks, ...turn.filter((it) => it.kind === "teamStyle")];
    // The first agent asked something before the others started, so the answer goes to as many.
    const asked = !e.stopped && s.sentTeam && !turn.some((it) => it.kind === "team") && turn.some((it) => it.kind === "options" && it.chosen === null);
    const draft = s.next && !next ? (s.draft ? `${s.next.text}\n${s.draft}` : s.next.text) : s.draft;
    const attachments = s.next && !next ? [...s.next.context.attachments, ...s.attachments] : s.attachments;
    useAgent.setState({ items: stopped && !runs.length && !looks.length ? [...ordered, { kind: "stopped" }] : ordered, status: "idle", sentTeam: next ? null : s.sentTeam, agentCount: asked ? s.sentTeam!.agents : s.agentCount, next: null, draft, attachments, translating: null });
    if (next) void start(next.text, next.context);
    else void watchJobs();
  }
}

/** The version being put in the project now, whose run its card shows once it ends. */
let puttingIn: number | null = null;

/** Puts a version an agent made in the project, as one undo step; the chat goes on with the agent that made it. */
export async function putLook(look: { version: number; session: string }): Promise<boolean> {
  const { chat } = useAgent.getState();
  if (!chat) return false;
  puttingIn = look.version;
  try {
    const snap = await invoke<Snapshot>("agent_use_look", { chat, version: look.version, session: look.session, expectedEpoch: useEditor.getState().snap?.sessionEpoch });
    useEditor.getState().setSnap(snap);
    return true;
  } catch (e) {
    puttingIn = null;
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
    return false;
  }
}

/** What the run ending next changed; it arrives just before the run ends. */
let pendingSummary: RunSummary | null = null;

export function takeRunSummary(): RunSummary | null {
  const summary = pendingSummary;
  pendingSummary = null;
  return summary;
}

/**
 * The run the panel's agent opened has ended. Returns true when the panel shows it (with Undo),
 * so the editor does not also toast it; a run from an agent in a terminal is not the panel's.
 */
export function panelRunEnded(label: string, summary: RunSummary | null): boolean {
  const s = useAgent.getState();
  if (puttingIn !== null) {
    const used = { version: puttingIn, changes: summary?.changes ?? null, runId: summary?.runId ?? null };
    puttingIn = null;
    useAgent.setState({ items: s.items.map((it) => (it.kind === "looks" && it.looks.some((l) => l.version === used.version) ? { ...it, used } : it)) });
    return true;
  }
  if (s.status === "idle") return false;
  // The run that only kept the project locked while the agents worked on copies.
  if (s.sentTeam && !summary?.changed && s.items.some((it) => it.kind === "team")) return true;
  // Another run for the same message is one undo step with the first, so its card takes the place of the first one's.
  const first = s.items.find((it) => it.kind === "run" && it.runId !== null && it.runId === summary?.runId);
  const run = {
    kind: "run" as const,
    label: first?.kind === "run" ? first.label : label,
    changed: summary?.changed ?? false,
    stopped: s.status === "stopping",
    changes: summary?.changes ?? null,
    runId: summary?.runId ?? null,
    cut: summary?.cut ?? false,
  };
  useAgent.setState({ items: [...s.items.filter((it) => it !== first), run] });
  return true;
}

// Another project, or the app starting, reopens that project's last chat; the backend stops an agent still working on the old one.
useEditor.subscribe((s, prev) => {
  if (!s.snap || s.snap.sessionEpoch === prev.snap?.sessionEpoch) return;
  // What the agent did before another project opened is kept, even when it was cut short mid-answer.
  const old = useAgent.getState();
  if (old.chat) void saveChat(old.chat, old.items);
  useAgent.setState({ chat: null, pastCount: null, chats: null, items: [], jobs: [], status: "idle", next: null, translating: null });
  void loadChats().then(() => {
    const { chats, chat, items, status } = useAgent.getState();
    if (chats?.length && chat === null && !items.length && status === "idle") void openChat(chats[0].id);
  });
});

// Undo and Redo, wherever pressed, and the agent's own undo take a run back and make it again.
useEditor.subscribe(({ snap }, prev) => {
  if (!snap || snap === prev.snap) return;
  const turned = (it: { runId: string | null; undone?: boolean }) => it.runId !== null && it.runId === (it.undone ? snap.undoRun : snap.redoRun);
  const { items } = useAgent.getState();
  const next = items.map((it) => {
    if (it.kind === "run" && turned(it)) return { ...it, undone: !it.undone };
    if (it.kind === "looks" && it.used && turned(it.used)) return { ...it, used: { ...it.used, undone: !it.used.undone } };
    return it;
  });
  if (next.some((it, i) => it !== items[i])) useAgent.setState({ items: next });
});

// Between turns, a change such as a chosen option or an undone run is kept too.
useAgent.subscribe((s, prev) => {
  if (s.chat && s.items !== prev.items && s.status === "idle" && s.chat === prev.chat) void saveChat(s.chat, s.items);
});

/**
 * The panel's agent has its model list loaded, also with the panel closed, as Find reels and Make it with AI
 * send from elsewhere. ChatGPT's follows the signed-in account. Only then: nobody else needs the lists.
 */
function followModels() {
  const { agent, agents } = useAgent.getState();
  const { lists, errors, chatgptFor } = useModels.getState();
  const { status } = useChatGpt.getState();
  // Forgotten on sign-out whichever agent is in use, so signing in again loads them anew.
  if (status?.state !== "signedIn" || !status.plan) {
    if (chatgptFor !== null) forgetChatGptModels();
  } else if (agent === "chatgpt" && chatgptFor !== (status.email ?? "")) void loadAgentModels("chatgpt", status.email ?? "");
  if (agent !== "chatgpt" && !lists[agent] && !errors[agent] && agents?.find((a) => a.id === agent)?.path) void loadAgentModels(agent);
}
useChatGpt.subscribe((s, prev) => s.status !== prev.status && followModels());
useAgent.subscribe((s, prev) => (s.agent !== prev.agent || s.agents !== prev.agents) && followModels());

let listening = false;
export function listenAgentEvents() {
  if (listening) return;
  listening = true;
  void listen<AgentEvent>("agent", (e) => onEvent(e.payload));
  void listen<RunSummary>("run-summary", ({ payload }) => {
    // The counts arrive after the run's card when they took longer than ending the run. Another run for the same message
    // comes under the first one's id, so what it changed is both news of that card and the next card's.
    pendingSummary = payload;
    const { items } = useAgent.getState();
    // A version of an agent's joined the first agent's step, so its card says what the message changed, not the first one's.
    if (puttingIn !== null) return;
    const version = items.findLastIndex((it) => it.kind === "looks" && it.used?.runId === payload.runId);
    if (version >= 0) {
      useAgent.setState({ items: items.map((it, i) => (i === version && it.kind === "looks" && it.used ? { ...it, used: { ...it.used, changes: payload.changes } } : it)) });
      return;
    }
    if (!items.some((it) => it.kind === "run" && it.runId === payload.runId)) return;
    const next = items.map((it) => (it.kind === "run" && it.runId === payload.runId ? { ...it, changes: payload.changes, changed: payload.changed, cut: payload.cut } : it));
    useAgent.setState({ items: next });
  });
}
