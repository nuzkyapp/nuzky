import { Directory, Paths } from 'expo-file-system';
import { router } from 'expo-router';
import { AppState } from 'react-native';
import { create } from 'zustand';

import {
  HIDDEN,
  OFFER,
  chatTitle,
  describeContext,
  jobTitle,
  offered,
  settled,
  toolName,
  withCall,
  type AiTask,
  type Attachment,
  type ChatSummary,
  type Choice,
  type PromptContext,
  type RunChange,
  type Step,
} from '../../src/lib/agentSteps';
import {
  isTeamEvent,
  teamContext,
  withTeam,
  withTeamsEnded,
  type Look,
  type LooksItem,
  type TeamAsk,
  type TeamEvent,
  type TeamItem,
  type TeamMode,
} from '../../src/lib/agentTeam';
import type { ModelKind, ModelQuestion } from '../../src/lib/types';
import { listen } from '../modules/nuzky-engine';
import {
  acceptLate,
  cacheDir,
  call,
  fail as tell,
  latestJob,
  loadProjects,
  message,
  openProject,
  result,
  runJob,
  sessionEpoch,
  startJob,
  useEngine,
  waitJob,
} from './engine';
import { AI_EDITING, itemsOf, openPanel, select, selected, useEditor } from './editor/state';
import { fileName, plainAddress } from './files';
import { Import, Stopped } from './importMedia';
import { tellKey, type KeyCheck } from './keyCheck';
import { say } from './Messages';
import { allowExport, confirmCellular, missingBytes, refreshModels, refreshVision, useModels } from './models';
import type { SpeechModels } from './types';
import { onCellular, setSettings, useSettings, type AiProvider } from './settings';
import { speechArgs } from './speech';
import type { Project, Snapshot } from './types';
import { agreeToTerms } from './voices';

export type { Step } from '../../src/lib/agentSteps';

/** The ChatGPT account as the engine reports it; it never carries a token. */
export type ChatGptStatus =
  | { state: 'signedOut'; email: string | null; notice: 'ended' | 'notRevoked' | null }
  | { state: 'signedIn'; email: string | null; plan: boolean };

/** The AIs that work on the user's own API key. */
export type KeyProvider = Exclude<AiProvider, 'chatgpt'>;

/** Whether an API key is kept in the keychain for each, with its last characters; never the key. */
export type AiKeys = Record<KeyProvider, { key: boolean; hint: string | null }>;

/** A saved or removed key, and whether that ended a conversation on it. */
type KeyChange = { keys: AiKeys; ended: boolean; check?: KeyCheck };

export type AiModel = { slug: string; displayName: string; efforts: string[]; defaultEffort: string | null };

/** What went wrong with an answer, so the sheet can say what to do next; `SESSION_GONE`: the chat grew longer than the
 * AI can read. */
export type AiError = 'NOT_SIGNED_IN' | 'USAGE_LIMIT' | 'PLAN_UNAVAILABLE' | 'AGENT_FAILED' | 'SESSION_GONE';

/** A file the AI exported, by its name in the folder of its exports. */
export type AiFile = {
  name: string;
  what: 'video' | 'cover' | 'sound';
  width: number;
  height: number;
  fps: number;
  durationUs: number;
  bytes: number;
  codec: string | null;
  /** It is the recap of a cut, not the video. */
  recap?: boolean;
};

/** What the user sends: their words, what they attached, and whether it asks for covers, with the words as wishes. `title`
 * names the chat it starts where Nuzky wrote the words, and `task` says which button asks. */
export type Message = { text: string; attachments?: Attachment[]; cover?: boolean; title?: string; task?: AiTask; pauses?: PromptContext['pauses'] };

export type ChatItem =
  /** `at`: when it was sent, in ms. */
  | ({ kind: 'user'; context?: string | null; at?: number } & Message)
  /** `ended`: a call the sheet does not show came after it, so the AI's next words are a new message. */
  | { kind: 'agent'; text: string; ended?: boolean }
  | { kind: 'steps'; steps: Step[] }
  | { kind: 'options'; id: string; question: string | null; options: Choice[]; chosen: string | null }
  | {
      kind: 'run';
      runId: string;
      label: string;
      changes: RunChange[];
      /** It changed the project, so Undo has something to take back. */
      changed: boolean;
      /** It cut something a recap can show. */
      cut: boolean;
      stopped: boolean;
      /** It was taken back, here or with the editor's Undo, and not made again since. */
      undone?: boolean;
    }
  | ({ kind: 'file' } & AiFile)
  | TeamItem
  | LooksItem
  | { kind: 'stopped' }
  /** `retry`: the message that failed after the AI had begun answering, for Try again. */
  | { kind: 'error'; code: AiError; message: string; retry?: Message };

type AiState = {
  status: ChatGptStatus | null;
  keys: AiKeys | null;
  models: AiModel[] | null;
  modelsError: string | null;
  items: ChatItem[];
  /** The message the AI works on, by the id the sheet gave it. */
  turn: string | null;
  /** The message being stopped. */
  stopping: string | null;
  /** When the current answer started, in ms. */
  startedAt: number | null;
  /** The project the conversation is about. */
  epoch: string | null;
  /** The conversation, by the name its file has; none before its first message. */
  chat: string | null;
  /** How many items came from a reopened chat: their runs can no longer be undone and their choices no longer answered. */
  pastCount: number | null;
  /** Why the open chat can only be read: the AI has nothing to go on from, or is not set up on this phone. */
  gone: 'forgotten' | 'notSetUp' | null;
  /** The chats the project keeps, newest first; null until loaded. */
  chats: ChatSummary<AiProvider>[] | null;
  draft: string;
  /** Attached to the draft. */
  attachments: Attachment[];
  /** Files are being picked, copied or read, which the message waits for. */
  attaching: number;
  /** What the user took out of the next message, or put into it. */
  dropSelection: boolean;
  dropPlayhead: boolean;
  frame: boolean;
  /** The next message asks for covers, and its text is a wish for them. */
  cover: boolean;
  /** How many agents the next message goes to, and how they work when it is several. */
  agentCount: number;
  teamMode: TeamMode;
  /** The team the last message asked for. */
  sentTeam: TeamAsk | null;
  /** The agent of the team whose work the sheet shows. */
  member: number;
  /** Sent while the AI worked but too late for its answer: it goes once that ends. */
  next: (Message & { context: PromptContext }) | null;
  /** What the AI left running failed; until the next message. */
  failedJob: { kind: string; error: string } | null;
  /** The models the AI's tools wait for the user's answer about. */
  questions: Partial<Record<ModelKind, ModelQuestion>>;
  /** The last download of each kind the user agreed to, by its job. */
  downloads: Partial<Record<ModelKind, string>>;
  /** How many AI sheets show the project's conversation now; without one a question shows over the screen. */
  shown: number;
  /** The full screen preview covers them. */
  covered: boolean;
  /** Counts the times the message field should take the keyboard. */
  focus: number;
  /** The run whose recap is being made, by its job. */
  recap: { runId: string; job: string | null } | null;
};

/** The state without a conversation. */
const NO_CHAT = { chat: null, pastCount: null, gone: null, items: [], next: null, failedJob: null };

export const useAi = create<AiState>(() => ({
  status: null,
  keys: null,
  models: null,
  modelsError: null,
  turn: null,
  stopping: null,
  startedAt: null,
  epoch: null,
  chats: null,
  draft: '',
  attachments: [],
  attaching: 0,
  dropSelection: false,
  dropPlayhead: false,
  frame: false,
  cover: false,
  agentCount: 1,
  teamMode: 'looks',
  sentTeam: null,
  member: 0,
  questions: {},
  downloads: {},
  shown: 0,
  covered: false,
  focus: 0,
  recap: null,
  ...NO_CHAT,
}));

const set = useAi.setState;
const newId = () => `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;

export { AI_EDITING } from './editor/state';

export const planReady = (status: ChatGptStatus | null) => status?.state === 'signedIn' && status.plan;

/** Whose a model is; OpenRouter names one by its company too, as in `openai/gpt-6.2-sol`. */
export const providerOf = (model: string | null): AiProvider =>
  model?.includes('/') ? 'openrouter' : model?.startsWith('claude-') ? 'claude' : 'chatgpt';

/** What an AI edits with until its models are listed. */
const DEFAULTS: Record<AiProvider, string | null> = {
  claude: 'claude-opus-5-5',
  openrouter: 'anthropic/claude-opus-5.6',
  chatgpt: null,
};

export const PROVIDERS: AiProvider[] = ['claude', 'openrouter', 'chatgpt'];

export const providerReady = (provider: AiProvider, s: Pick<AiState, 'status' | 'keys'> = useAi.getState()) =>
  provider === 'chatgpt' ? !!planReady(s.status) : !!s.keys?.[provider].key;

/** Whether AI can edit: a key is kept or ChatGPT lets Nuzky use the plan. */
export const aiReady = (s: Pick<AiState, 'status' | 'keys'>) => PROVIDERS.some((provider) => providerReady(provider, s));

export const NAMES: Record<AiProvider, string> = { claude: 'Claude', openrouter: 'OpenRouter', chatgpt: 'ChatGPT' };

/** Who edits with the chosen model, for the AI panel's header. */
export const providerName = (model: string | null) => NAMES[providerOf(model)];

/** Counts changes of an account or a key, so an answer that was on its way for the one before is dropped. */
let account = 0;

export async function loadStatus(renew = false) {
  const asked = account;
  const [status, keys] = await Promise.all([
    result<ChatGptStatus>('chatgptStatus', { renew }),
    call<AiKeys>('aiKeys').catch(() => null),
  ]);
  if (asked === account) set({ status, keys });
}

/** Another key ended the conversations of its AI, as none is sent on under another one; what they show stays in Past chats. */
function keyChanged(provider: KeyProvider, { keys, ended, check }: KeyChange) {
  account++;
  tellKey(provider, check);
  set({ keys, models: null });
  if (!ended) return;
  const { chat, items } = useAi.getState();
  if (providerOf(useSettings.getState().aiModel) === provider && (chat || items.length > 0)) set({ ...NO_CHAT, turn: null });
}

let lastKeyChange: Promise<unknown> = Promise.resolve();

/** Each change waits for the one before, so a key still being checked is never kept after it was removed or replaced. */
function changeKey(provider: KeyProvider, change: () => Promise<KeyChange>): Promise<void> {
  const changed = lastKeyChange.then(async () => {
    await saved;
    keyChanged(provider, await change());
  });
  lastKeyChange = changed.catch(() => {});
  return changed;
}

/** Keeps the key unless its company rejects it and edits with that AI from then on; resolves with why it was not kept, or null. */
export async function setKey(provider: KeyProvider, key: string, edits = true): Promise<string | null> {
  try {
    await changeKey(provider, () => result('aiSetKey', { provider, key }));
  } catch (e) {
    return message(e);
  }
  if (edits) editWith(provider);
  await loadModels(!edits);
  return null;
}

export async function forgetKey(provider: KeyProvider) {
  await changeKey(provider, () => call('aiForgetKey', { provider }));
  await loadModels();
}

/** Signs in on OpenAI's page inside the app; resolves with why it did not work, or null. */
export async function signIn(anotherAccount = false): Promise<string | null> {
  const job = await runJob('chatgptSignIn', { anotherAccount });
  if (job.error) return job.cancelled || job.error.startsWith('CANCELLED') ? null : message(job.error);
  account++;
  set((s) => ({ status: job.result, models: null, gone: s.gone === 'notSetUp' ? null : s.gone }));
  if (useSettings.getState().justMe) setSettings({ justMe: false });
  if (providerOf(useSettings.getState().aiModel) !== 'chatgpt') setSettings({ aiModel: null });
  loadModels().catch(() => {});
  return null;
}

export async function signOut() {
  if (useAi.getState().turn) await stop();
  const status = await result<ChatGptStatus>('chatgptSignOut');
  account++;
  set({ status, models: null });
}

/** Lists the models; one the list lacks gives its place to another, but with `keep` only when none was picked. */
export async function loadModels(keep = false) {
  const asked = account;
  try {
    const models = await result<AiModel[]>('aiModels');
    if (asked !== account) return;
    set({ models, modelsError: null });
    const chosen = useSettings.getState().aiModel;
    if (!models.some((m) => m.slug === chosen) && !(keep && chosen)) {
      const provider = providerOf(chosen);
      const own = models.filter((m) => providerOf(m.slug) === provider);
      const last = own.find((m) => m.slug === useSettings.getState().aiChoices[provider]?.model);
      setSettings({ aiModel: (last ?? own[0] ?? models[0])?.slug ?? null });
    }
  } catch (e) {
    if (asked === account) set({ modelsError: message(e) });
  }
}

export const modelName = (models: AiModel[] | null, slug: string | null) => models?.find((m) => m.slug === slug)?.displayName ?? slug;

/** How hard the chosen model thinks and what it may: one it does not take falls back to its default, and comes back with
 * a model that takes it. */
export function effortOf(models: AiModel[] | null, slug: string | null, choices = useSettings.getState().aiChoices) {
  const model = models?.find((m) => m.slug === slug);
  const chosen = choices[providerOf(slug)]?.effort;
  const efforts = model?.efforts ?? [];
  return { efforts, effort: chosen && efforts.includes(chosen) ? chosen : (model?.defaultEffort ?? null) };
}

function choose(provider: AiProvider, choice: { model?: string; effort?: string }) {
  const { aiChoices } = useSettings.getState();
  setSettings({ aiChoices: { ...aiChoices, [provider]: { ...aiChoices[provider], ...choice } } });
}

export function chooseModel(slug: string) {
  choose(providerOf(slug), { model: slug });
  setSettings({ aiModel: slug });
}

export const chooseEffort = (effort: string) => choose(providerOf(useSettings.getState().aiModel), { effort });

export const WAIT = 'Wait for the answer, or stop it.';

/** Whether the user has an AI and wants it to edit. */
export const editsWithAi = (s: Pick<AiState, 'status' | 'keys'>, { justMe } = useSettings.getState()) => !justMe && aiReady(s);

/** Edits with `provider` from now on, with the model picked for it last. */
export function editWith(provider: AiProvider) {
  if (useSettings.getState().justMe) setSettings({ justMe: false });
  const { aiModel, aiChoices } = useSettings.getState();
  if (aiModel && providerOf(aiModel) === provider) return;
  if (useAi.getState().turn) return say(WAIT);
  const listed = useAi.getState().models?.filter((m) => providerOf(m.slug) === provider) ?? [];
  const last = listed.find((m) => m.slug === aiChoices[provider]?.model);
  setSettings({ aiModel: (last ?? listed[0])?.slug ?? DEFAULTS[provider] });
}

// Another AI does not know the conversation, so it starts a new one; the draft stays.
useSettings.subscribe((s, before) => {
  const { turn } = useAi.getState();
  if (providerOf(s.aiModel) !== providerOf(before.aiModel) && !turn) startAnew();
});

let asked: ((agreed: boolean) => void) | null = null;

/** Asks once for each AI company before anything is sent to it; resolves whether the user agreed. */
export function askConsent(provider: AiProvider, use?: 'sounds'): Promise<boolean> {
  if (useSettings.getState().aiConsent[provider]) return Promise.resolve(true);
  asked?.(false);
  return new Promise((resolve) => {
    // What comes next may open a sheet of its own, which the system refuses while this one still closes.
    asked = (agreed) => (agreed ? setTimeout(() => resolve(true), SHEET_CLOSES_MS) : resolve(false));
    router.push({ pathname: '/ai-consent', params: { provider, use } });
  });
}

const SHEET_CLOSES_MS = 500;

/** Whether the AI may have sounds made, which sends their descriptions to OpenRouter whichever company runs it. */
const soundsAgreed = () => useSettings.getState().aiConsent.openrouter === true;

export function answerConsent(provider: AiProvider, agreed: boolean) {
  if (agreed) setSettings({ aiConsent: { ...useSettings.getState().aiConsent, [provider]: true } });
  asked?.(agreed);
  asked = null;
}

/** The conversation belongs to one project: another project starts with none, until its last chat opens, and it ends for
 * the AI as its project closes. */
export function followProject(epoch: string | null) {
  if (useAi.getState().epoch === epoch) return;
  set({
    ...NO_CHAT,
    epoch,
    chats: null,
    turn: null,
    stopping: null,
    startedAt: null,
    dropSelection: false,
    dropPlayhead: false,
    frame: false,
  });
}

useEngine.subscribe((s, before) => {
  const epoch = s.snapshot?.sessionEpoch ?? null;
  if (epoch === (before.snapshot?.sessionEpoch ?? null)) return;
  // What the AI did before the project closed is kept, also when that cut it short.
  keepChat();
  followProject(epoch);
  if (!epoch) return;
  // The jobs of the project before stopped with it, and their ids do not say whose they were.
  const jobs = Object.fromEntries(Object.entries(useEngine.getState().jobs).filter(([id]) => !id.startsWith('agent:')));
  useEngine.setState({ jobs });
});

/** One save after another, so an earlier one never replaces a later one. */
let saved: Promise<unknown> = Promise.resolve();

/** Resolves once every chat is saved, for what takes the files of a project away. */
export const chatsSaved = () => saved;

/** Keeps the chat with its project: from its first message, after each answer, and when something in it changes. */
function saveChat(chat: string, items: ChatItem[]) {
  // A problem is about that moment, and what was said on Your style, which shares the conversation, about every project.
  let style = false;
  const kept = items.filter((it) => {
    if (it.kind === 'user') style = it.context === STYLE;
    return !style && it.kind !== 'error';
  });
  const first = kept.find((it) => it.kind === 'user');
  if (first?.kind !== 'user') return;
  const title = chatTitle(first.title ? { text: first.title } : first);
  saved = saved
    .then(() => result('aiChatSave', { chat, title, items: kept }))
    .then(
      () => useAi.getState().chats && loadChats(),
      (e) => useEngine.setState({ error: `This chat wasn't saved. ${message(e)}` }),
    );
}

function keepChat() {
  const { chat, items } = useAi.getState();
  if (chat) saveChat(chat, items);
}

// Between answers a change such as a chosen option or an undone run is kept too.
useAi.subscribe((s, before) => {
  if (s.chat && s.chat === before.chat && s.items !== before.items && !s.turn) keepChat();
});

// iOS may end the app once the user left it.
AppState.addEventListener('change', (state) => {
  if (state === 'background' && useAi.getState().turn) keepChat();
});

export async function loadChats() {
  const epoch = sessionEpoch();
  if (!epoch) return;
  try {
    const chats = await result<ChatSummary<AiProvider>[]>('aiChats');
    if (epoch === sessionEpoch()) set({ chats });
  } catch (e) {
    if (epoch !== sessionEpoch()) return;
    set({ chats: [] });
    useEngine.setState({ error: `Your past chats didn't load. ${message(e)}` });
  }
}

/** The session whose last chat was looked for, so New chat stays new. */
let reopened: string | null = null;

/** Shows the project's last chat when its conversation is first looked at. */
export async function reopenLast() {
  const epoch = sessionEpoch();
  const idle = () => {
    const { chat, items, turn, draft, attachments } = useAi.getState();
    const untouched = !chat && !turn && !draft && items.length === 0 && attachments.length === 0;
    return epoch === sessionEpoch() && untouched;
  };
  if (!epoch || reopened === epoch) return;
  reopened = epoch;
  await loadChats();
  const last = useAi.getState().chats?.[0];
  if (last && idle()) await openChat(last.id);
}

/** What was typed in each chat of this session, so a draft stays with its own chat; one of a new chat, which has no name
 * yet, under its project's session. */
const drafts = new Map<string | null, Pick<AiState, 'draft' | 'attachments'>>();
const draftOf = (chat: string | null) => chat ?? sessionEpoch() ?? null;

/** Opens a chat the project keeps, to read and to go on with; it stops what the current one left running. */
export async function openChat(id: string) {
  const s = useAi.getState();
  if (s.turn || s.chat === id) return;
  const epoch = sessionEpoch();
  try {
    const opened = await result<{ id: string; agent: AiProvider; items: ChatItem[] | null; remembered: boolean }>('aiChatOpen', {
      chat: id,
    });
    if (!useAi.getState().status) await loadStatus().catch(() => {});
    if (useAi.getState().turn || epoch !== sessionEpoch()) return;
    const ready = providerReady(opened.agent);
    const { chat, draft, attachments } = useAi.getState();
    drafts.set(draftOf(chat), { draft, attachments });
    if (ready) editWith(opened.agent);
    await call('aiNewChat');
    if (epoch !== sessionEpoch()) return;
    const items = withTeamsEnded(settled(opened.items ?? [], 'interrupted'), Date.now(), 'interrupted');
    set({
      ...NO_CHAT,
      chat: opened.id,
      items,
      pastCount: items.length,
      gone: !opened.remembered ? 'forgotten' : ready ? null : 'notSetUp',
      draft: '',
      attachments: [],
      ...drafts.get(opened.id),
    });
    // Saved again as the chat last used, so the project reopens it next time.
    saveChat(opened.id, items);
  } catch (e) {
    if (epoch !== sessionEpoch()) return;
    useEngine.setState({ error: `That chat didn't open. ${message(e)}` });
    loadChats();
  }
}

/** Starts a conversation the AI knows nothing of; the one before stays in Past chats, and what it left running stops. */
function startAnew() {
  if (sessionEpoch()) call('aiNewChat').catch(tell);
  set(NO_CHAT);
}

/** Starts a new chat; an empty field gets back what was typed for one before another chat was opened. */
export function newChat() {
  const { turn, draft, attachments } = useAi.getState();
  if (turn) return;
  startAnew();
  const kept = !draft && attachments.length === 0 && drafts.get(draftOf(null));
  if (!kept) return;
  set(kept);
  drafts.delete(draftOf(null));
}

/** What a message is about: the open project, or from Your style, how the AI edits every video. */
export type AiAbout = 'project' | 'style';

const STYLE = 'Your style';
export const MAKE_COVER = 'Make a cover';
export const CUT_LIKE = 'Cut like a video you like';

/** The clips selected or picked on the timeline, which a message is about. */
export function chosenClips(
  project: Project | null,
  { selection, picked }: Pick<ReturnType<typeof useEditor.getState>, 'selection' | 'picked'>,
) {
  if (!project) return [];
  if (picked) return itemsOf(project, picked).map((item) => item.clip);
  const item = selected(project, selection);
  return item ? [item.clip] : [];
}

/** What a message carries, as the chips show it; `typed`: what the user took out in the field, or put in, counts. */
function contextNow(about: AiAbout, { attachments = [], cover = false, task, pauses }: Message, typed: boolean): PromptContext {
  if (about === 'style') return { selection: null, playheadUs: null, frame: false, style: true, thumbnail: false, attachments };
  const s = useAi.getState();
  const { snapshot, transport } = useEngine.getState();
  const clips = chosenClips(snapshot?.project ?? null, useEditor.getState());
  return {
    selection: (typed && s.dropSelection) || clips.length === 0 ? null : clips.map((clip) => clip.id),
    playheadUs: pauses || (typed && s.dropPlayhead) ? null : Math.round(transport.tUs),
    frame: typed && s.frame,
    style: false,
    thumbnail: cover,
    ...(task ? { task } : {}),
    ...(pauses ? { pauses } : {}),
    attachments,
  };
}

/** Why a message cannot be sent now, or null. */
export function sendBlocked(): string | null {
  const s = useAi.getState();
  const model = useSettings.getState().aiModel;
  if (s.turn) return WAIT;
  if (s.attaching > 0) return 'Wait until the attachment is added.';
  if (s.gone || longChat(s.items)) return 'Start a new chat to send this.';
  if (!model || !s.models) return s.modelsError ?? 'The models are still loading. Try again in a moment.';
  if (useEngine.getState().snapshot?.openRunLabel) return AI_EDITING;
  return null;
}

/** How many agents work at once on a phone (`AT_ONCE` in crates/mobile/src/ai.rs); the others wait their turn. */
export const AT_ONCE = 2;

/** Why several agents cannot work on the next message, or null. */
export const teamBlocked = (model = useSettings.getState().aiModel) =>
  providerOf(model) === 'claude' ? null : 'Several agents work only with Claude on an Anthropic API key for now.';

/** The chat ends with the error that it grew too long. */
export const longChat = (items: ChatItem[]) => {
  const last = items.at(-1);
  return last?.kind === 'error' && last.code === 'SESSION_GONE';
};

/** What the field of the next message holds goes with it once it is sent. */
const SENT = { draft: '', attachments: [], dropSelection: false, dropPlayhead: false, frame: false, cover: false };

/** A message as the conversation shows it. */
const shownAs = (message: Message, context: PromptContext, team: TeamAsk | null = null): ChatItem => {
  const bare = message.cover && !message.text;
  return {
    kind: 'user',
    ...message,
    text: bare ? MAKE_COVER : message.text,
    context: [describeContext(bare ? { ...context, thumbnail: false } : context, MAKE_COVER), team && teamContext(team)].filter(Boolean).join(' · ') || null,
    at: Date.now(),
  };
};

/** A message on its way out, which another tap must not send twice. */
let sending = false;

/** Sends what is typed in the field, or `given`; resolves whether it went out. It carries what was chosen at that moment. */
export async function send(given?: Message, about: AiAbout = 'project'): Promise<boolean> {
  const { draft, attachments, cover } = useAi.getState();
  const message = given ?? { text: draft.trim(), ...(attachments.length > 0 ? { attachments } : {}), ...(cover ? { cover } : {}) };
  if (sending || (!message.text && !message.attachments?.length && !message.cover)) return false;
  const context = contextNow(about, message, !given);
  const started = sessionEpoch();
  sending = true;
  try {
    const { turn, models } = useAi.getState();
    if (!turn && !models) await loadModels();
    const blocked = sendBlocked();
    if (blocked) {
      say(blocked);
      return false;
    }
    if (about === 'style' && !useEngine.getState().snapshot && !(await openForStyle())) return false;
    const epoch = started ?? sessionEpoch();
    if (!(await askConsent(providerOf(useSettings.getState().aiModel)))) return false;
    if (epoch !== sessionEpoch() || sendBlocked()) return false;
    followProject(epoch ?? null);
    const items = useAi
      .getState()
      .items.filter((it) => it.kind !== 'error')
      .map((it) => (it.kind === 'options' && it.chosen === null ? { ...it, chosen: '' } : it));
    const { agentCount, teamMode } = useAi.getState();
    // A cover, or a talk about the style, is one agent's work.
    const team = agentCount > 1 && !teamBlocked() && about === 'project' && !message.cover ? { agents: agentCount, mode: teamMode } : null;
    set({ items: [...items, shownAs(message, context, team)], ...(given ? {} : SENT), agentCount: 1, sentTeam: team, member: 0 });
    await start(message.text, context, team);
    return true;
  } finally {
    sending = false;
  }
}

/** Starts an answer to a message the conversation already shows. */
async function start(text: string, context: PromptContext, team: TeamAsk | null = null) {
  const chat = useAi.getState().chat ?? newId();
  const turn = newId();
  const model = useSettings.getState().aiModel;
  const { effort } = effortOf(useAi.getState().models, model);
  set({ chat, turn, stopping: null, startedAt: Date.now(), failedJob: null, next: null });
  try {
    await call('aiSend', { turn, chat, text, model, effort, context, team, speech: await speechArgs(), soundsAgreed: soundsAgreed() });
    // Kept from its first message, so an answer the app does not live to see does not lose the chat.
    if (useAi.getState().chat === chat) keepChat();
  } catch (e) {
    if (useAi.getState().turn === turn) fail('AGENT_FAILED', message(e));
  }
}

/** The answer's end waits for a message on its way to the working AI, as that decides whether it goes next. */
let steering: Promise<unknown> | null = null;

/** Why a message cannot go to the AI while it works, or null. */
export function steerBlocked(): string | null {
  const s = useAi.getState();
  if (s.stopping) return 'Wait until it stops.';
  if (s.attaching > 0) return 'Wait until the attachment is added.';
  if (s.cover) return 'The cover waits for the answer, or stop it.';
  if (s.next || steering) return `${providerName(useSettings.getState().aiModel)} answers your last message first.`;
  return null;
}

/** Sends what is typed to the working AI: it takes it after its current step, or as the next message when it is done. */
export async function steer(about: AiAbout = 'project') {
  const s = useAi.getState();
  const message: Message = { text: s.draft.trim(), ...(s.attachments.length > 0 ? { attachments: s.attachments } : {}) };
  if ((!message.text && !message.attachments) || !s.turn) return;
  const blocked = steerBlocked();
  if (blocked) return say(blocked);
  const context = contextNow(about, message, true);
  const shown = shownAs(message, context);
  set({ items: [...s.items, shown], ...SENT });
  const sent = speechArgs().then((speech) =>
    call<'taken' | 'next'>('aiSteer', { turn: s.turn, text: message.text, context, speech, soundsAgreed: soundsAgreed() }),
  );
  const mine = (steering = sent.catch(() => null));
  try {
    if ((await sent) === 'next' && useAi.getState().chat === s.chat) set({ next: { ...message, context } });
  } catch (e) {
    // It did not reach the AI, so it is no part of the conversation.
    set((now) => ({ items: now.items.filter((it) => it !== shown), ...giveBack(now, [message]) }));
    tell(e);
  } finally {
    if (steering === mine) steering = null;
  }
}

/** The field with messages nobody answered before what is typed in it. */
const giveBack = (s: AiState, unanswered: Message[]) => ({
  draft: [...unanswered.map((it) => (it.cover && it.text === MAKE_COVER ? '' : it.text)), s.draft].filter(Boolean).join('\n'),
  attachments: [...unanswered.flatMap((it) => it.attachments ?? []), ...s.attachments],
  cover: s.cover || unanswered.some((it) => it.cover),
});

/**
 * Sends a request and waits until the AI has answered it; resolves to its last words, as its own, or its error, empty when
 * it said nothing, and null when it was stopped or never sent.
 */
export async function request(text: string, about: Pick<Message, 'title' | 'task'>): Promise<string | null> {
  if (!(await send({ text, ...about }))) return null;
  await new Promise<void>((resolve) => {
    if (!useAi.getState().turn) return resolve();
    const unsubscribe = useAi.subscribe((s) => {
      if (s.turn) return;
      unsubscribe();
      resolve();
    });
  });
  const said = useAi
    .getState()
    .items.findLast((it) => it.kind === 'stopped' || it.kind === 'error' || it.kind === 'agent' || it.kind === 'user');
  if (said?.kind === 'stopped') return null;
  if (said?.kind === 'error') return said.message;
  const words = said?.kind === 'agent' && said.text.trim();
  return words ? `${providerName(useSettings.getState().aiModel)} says: ${words}` : '';
}

/** The AI works through a project's tools, so talking about the style opens the newest project behind the page. */
async function openForStyle() {
  try {
    await loadProjects();
    const newest = useEngine.getState().projects?.find((p) => p.state !== 'broken' && p.state !== 'newer');
    if (!newest) throw new Error('Make a project first, then talk your style through with AI.');
    await openProject(newest.path);
    return true;
  } catch (e) {
    if (message(e)) tell(e);
    return false;
  }
}

export async function answer(id: string, label: string, about: AiAbout = 'project') {
  const blocked = sendBlocked();
  if (blocked) return say(blocked);
  const mark = (chosen: string | null) => (it: ChatItem) => (it.kind === 'options' && it.id === id ? { ...it, chosen } : it);
  set((s) => ({ items: s.items.map(mark(label)) }));
  if (!(await send({ text: label }, about))) set((s) => ({ items: s.items.map(mark(null)) }));
}

/** Sends the message a failed answer was to again, which went back to the field when nothing of it was answered. */
export const tryAgain = ({ retry }: Extract<ChatItem, { kind: 'error' }>, about: AiAbout) =>
  send(retry && { ...retry, text: retry.cover && retry.text === MAKE_COVER ? '' : retry.text }, about);

/** Starts a new chat with the message the old one could not take, in the field. */
export function moveToNewChat({ retry }: Extract<ChatItem, { kind: 'error' }>) {
  newChat();
  set((s) => ({ ...(retry ? giveBack(s, [retry]) : {}), focus: s.focus + 1 }));
}

/** Asks the other AI with the message this one failed at; the chat with this one stays in Past chats. */
export function askInstead({ retry }: Extract<ChatItem, { kind: 'error' }>, provider: AiProvider) {
  editWith(provider);
  set((s) => ({ ...(retry ? giveBack(s, [retry]) : {}), focus: s.focus + 1 }));
}

/** Stops the answer, or between answers what the AI left running, which the thread then says. */
export async function stop() {
  const { turn, chat } = useAi.getState();
  set({ stopping: turn });
  try {
    await call('aiStop', { turn });
    const { items, chat: open } = useAi.getState();
    if (!turn && chat && chat === open && items.at(-1)?.kind !== 'stopped') set({ items: [...items, { kind: 'stopped' }] });
  } catch (e) {
    set({ stopping: null });
    throw e;
  }
}

/**
 * Ends the answer with an error. A message the AI never answered goes back to the field, so it is never lost, and
 * leaves the conversation; one it had begun answering stays, and Try again sends it again.
 */
function fail(code: AiError, text: string) {
  const s = useAi.getState();
  ended = { at: Date.now(), stopped: false };
  let items = withTeamsEnded(settled(s.items, 'interrupted'), Date.now(), 'interrupted');
  const from = items.findLastIndex((it) => it.kind !== 'user') + 1;
  const unanswered = items.slice(from).filter((it) => it.kind === 'user');
  items = items.slice(0, from);
  const back = unanswered.length > 0 || !s.next ? unanswered : [s.next];
  const first = unanswered.length > 0 ? undefined : items.findLast((it) => it.kind === 'user');
  const retry = first && { text: first.text, attachments: first.attachments, cover: first.cover, task: first.task };
  set({
    items: [...items, { kind: 'error', code, message: text, retry }],
    ...giveBack(s, back),
    turn: null,
    stopping: null,
    next: null,
  });
  loadStatus().catch(() => {});
}

type AgentEvent = { turn: string } & (
  | { type: 'text'; text: string }
  | { type: 'tool'; id: string; name: string; status: 'running' | 'done' | 'failed'; input?: unknown }
  | TeamEvent
  | { type: 'done'; stopped: boolean }
  | { type: 'error'; code: AiError; message: string }
);

/** When the last answer ended and how: the card of a run that Stop or an error ended may come just after. */
let ended = { at: 0, stopped: false };
const CARD_AFTER_MS = 2000;

function onAgent(e: AgentEvent) {
  const s = useAi.getState();
  if (e.turn !== s.turn) return;
  if ((e.type === 'done' || e.type === 'error') && steering) return void steering.then(() => onAgent(e));
  if (isTeamEvent(e)) return set({ items: withTeam(s.items, e, Date.now(), (tool) => HIDDEN.has(toolName(tool))) });
  const items = [...s.items];
  const last = items.at(-1);
  if (e.type === 'text') {
    if (last?.kind === 'agent' && !last.ended) items[items.length - 1] = { kind: 'agent', text: last.text + e.text };
    else items.push({ kind: 'agent', text: e.text });
  } else if (e.type === 'tool') {
    const name = toolName(e.name);
    if (HIDDEN.has(name)) {
      if (last?.kind === 'agent' && !last.ended) items[items.length - 1] = { ...last, ended: true };
    } else if (name === OFFER) {
      const offer = offered(e.input);
      if (offer && !items.some((it) => it.kind === 'options' && it.id === e.id))
        items.push({ kind: 'options', id: e.id, chosen: null, ...offer });
    } else {
      return set({ items: withCall(items, e, !!s.stopping) });
    }
  } else if (e.type === 'error') {
    return fail(e.code, e.message);
  } else {
    const next = s.stopping || e.stopped ? null : s.next;
    ended = { at: Date.now(), stopped: e.stopped };
    // What the answer changed and exported comes last, after the AI's closing words.
    const from = items.findLastIndex((it) => it.kind === 'user' && (it.at ?? 0) <= (s.startedAt ?? Infinity)) + 1;
    const made = (it: ChatItem) => it.kind === 'run' || it.kind === 'file' || it.kind === 'looks';
    const said = withTeamsEnded(settled(items.slice(from), e.stopped ? 'stopped' : 'done'), Date.now(), 'stopped');
    const results = said.filter(made).map((it) => (it.kind === 'run' && e.stopped ? { ...it, stopped: true } : it));
    const looks = results.filter((it) => it.kind === 'looks');
    const ordered: ChatItem[] = [
      ...withTeamsEnded(items.slice(0, from), Date.now(), 'stopped'),
      ...said.filter((it) => !made(it)),
      ...results.filter((it) => it.kind !== 'looks'),
      ...looks,
    ];
    const runs = results.length > 0;
    // The first agent asked something before the others started, so the answer goes to as many.
    const asked =
      !e.stopped && s.sentTeam && !said.some((it) => it.kind === 'team') && said.some((it) => it.kind === 'options' && it.chosen === null);
    set({
      items: e.stopped && !runs ? [...ordered, { kind: 'stopped' }] : ordered,
      turn: null,
      stopping: null,
      next: null,
      sentTeam: next ? null : s.sentTeam,
      ...(asked ? { agentCount: s.sentTeam!.agents } : {}),
      ...(s.next && !next ? giveBack(s, [s.next]) : {}),
    });
    if (next) start(next.text, next.context);
    return;
  }
  set({ items });
}

/** Marks the step whose job, of `kind`, was stopped after its tool had answered, as a long export does while it runs. */
function jobStopped(kind: string) {
  const { items, pastCount } = useAi.getState();
  const ran = (x: Step) => x.title === jobTitle(kind);
  const at = items.findLastIndex((it) => it.kind === 'steps' && it.steps.some(ran));
  const card = items[at];
  if (card?.kind !== 'steps' || at < (pastCount ?? 0)) return;
  const step = card.steps.findLast(ran);
  if (step?.status !== 'done') return;
  const steps = card.steps.map((x) => (x === step ? { ...x, status: 'stopped' as const } : x));
  set({ items: items.map((it) => (it === card ? { kind: 'steps', steps } : it)) });
}

type RunSummary = {
  epoch: string;
  runId: string;
  /** Null for a card already shown, whose last run the AI took back. */
  label: string | null;
  changes: RunChange[];
  changed: boolean;
  cut: boolean;
};

/** A run ended, and a moment later what its cut removed is counted. */
function onRun({ epoch, label, ...run }: RunSummary) {
  const s = useAi.getState();
  if (epoch !== s.epoch) return;
  if (puttingIn !== null) {
    const used = { version: puttingIn, changes: run.changes, runId: run.runId };
    puttingIn = null;
    return set({
      items: s.items.map((it) => (it.kind === 'looks' && it.looks.some((l) => l.version === used.version) ? { ...it, used } : it)),
    });
  }
  // A version of an agent's joined the first agent's step, so its card says what the message changed.
  if (s.items.some((it) => it.kind === 'looks' && it.used?.runId === run.runId))
    return set({
      items: s.items.map((it) =>
        it.kind === 'looks' && it.used?.runId === run.runId ? { ...it, used: { ...it.used, changes: run.changes } } : it,
      ),
    });
  // The run that only kept the project locked while the agents worked on copies.
  if (s.sentTeam && !run.changed && s.items.some((it) => it.kind === 'team')) return;
  if (s.items.some((it) => it.kind === 'run' && it.runId === run.runId)) {
    const { changes, changed, cut } = run;
    return set({ items: s.items.map((it) => (it.kind === 'run' && it.runId === run.runId ? { ...it, changes, changed, cut } : it)) });
  }
  if (label === null) return;
  const late = !s.turn && Date.now() - ended.at < CARD_AFTER_MS;
  if (!s.turn && !late) return;
  const last = late ? s.items.at(-1) : undefined;
  const items = last?.kind === 'stopped' || last?.kind === 'error' ? s.items.slice(0, -1) : s.items;
  const card: ChatItem = { kind: 'run', label, ...run, stopped: !!s.stopping || (late && ended.stopped) };
  // An error stays last, where its card has its buttons.
  set({ items: last?.kind === 'error' ? [...items, card, last] : [...items, card] });
}

// Undo and Redo in the editor take a run back and make it again too.
useEngine.subscribe(({ snapshot }, before) => {
  if (!snapshot || snapshot === before.snapshot) return;
  const { undoRun, redoRun } = snapshot;
  const undone = (runId: string) => (runId === redoRun ? true : runId === undoRun ? false : null);
  const turned = (it: { runId: string | null; undone?: boolean }) =>
    it.runId !== null && undone(it.runId) !== null && undone(it.runId) !== !!it.undone;
  const turn = (it: ChatItem): ChatItem => {
    if (it.kind === 'run' && turned(it)) return { ...it, undone: !it.undone };
    if (it.kind === 'looks' && it.used && turned(it.used)) return { ...it, used: { ...it.used, undone: !it.used.undone } };
    return it;
  };
  const { items } = useAi.getState();
  const next = items.map(turn);
  if (next.some((it, i) => it !== items[i])) set({ items: next });
});

/** Stops one agent of the team; what it did so far stays, and the others go on. */
export const stopMember = (member: number) => call('aiStopMember', { member }).catch(tell);

/** The version being put in the project now, whose run its card shows once it ends. */
let puttingIn: number | null = null;

/** Shows a version in the preview in place of the project, or the project again; resolves how long it is. */
export const showLook = (version: number | null) => call<number>('aiShowLook', { version, epoch: sessionEpoch() });

/** A telling frame of a version, as a data URL. */
export const lookStill = (version: number) => result<string>('aiLookStill', { version, epoch: sessionEpoch() });

/** Puts a version an agent made in the project, as one undo step; the chat goes on with the agent that made it. */
export async function putLook({ version, session }: Look) {
  const { chat } = useAi.getState();
  if (!chat) return;
  puttingIn = version;
  try {
    acceptLate(await call<Snapshot>('aiUseLook', { chat, version, session, epoch: sessionEpoch() }));
  } catch (e) {
    puttingIn = null;
    throw e;
  }
}

export async function undoRun(runId: string) {
  const lock = useEngine.getState().snapshot?.openRunLabel;
  if (lock) return useEngine.setState({ error: AI_EDITING });
  acceptLate(await call<Snapshot>('undoRun', { runId, epoch: sessionEpoch() }));
}

/** Where the AI's exports wait for the user, a week at most (`forget_exports` in crates/mobile/src/assistant.rs). */
export const exportedPath = (name: string) => `${cacheDir()}/exports/${name}`;

function onExport({ epoch, kind: what, ...file }: Omit<AiFile, 'what'> & { epoch: string; kind: AiFile['what'] }) {
  const s = useAi.getState();
  if (epoch !== s.epoch || (!s.turn && !s.chat)) return;
  set({ items: [...s.items, { kind: 'file', what, ...file }] });
}

/** Makes the recap of what one run cut and shows it in the thread as a file; resolves with it, or null. */
export async function exportRecap(runId: string): Promise<AiFile | null> {
  const { snapshot } = useEngine.getState();
  if (useAi.getState().recap || !snapshot) return null;
  set({ recap: { runId, job: null } });
  try {
    const project = fileName(snapshot.project.name);
    if (!(await allowExport(project, snapshot.sessionEpoch))) return null;
    const folder = String(Date.now());
    new Directory(Paths.cache, 'nuzky', 'exports', folder).create({ intermediates: true, idempotent: true });
    const name = `${folder}/${plainAddress(project)} recap.mp4`;
    const { recapEndCard: endCard } = useSettings.getState();
    const id = await startJob('exportRecap', { path: exportedPath(name), runId, endCard, epoch: snapshot.sessionEpoch });
    set({ recap: { runId, job: id } });
    const job = await waitJob(id);
    if (job.error && !job.cancelled) throw new Error(job.error);
    if (job.error) return null;
    const { bytes, durationUs } = job.result;
    const file: AiFile = { name, what: 'video', width: 1080, height: 1920, fps: 0, durationUs, bytes, codec: null, recap: true };
    if (snapshot.sessionEpoch !== useAi.getState().epoch) return null;
    set((s) => ({ items: [...s.items, { kind: 'file', ...file }] }));
    return file;
  } catch (e) {
    tell(e);
    return null;
  } finally {
    set({ recap: null });
  }
}

export async function attach(from: 'photos' | 'files') {
  const { chat } = useAi.getState();
  const picking = new Import();
  set((s) => ({ attaching: s.attaching + 1 }));
  try {
    const paths = await (from === 'photos' ? picking.pickPhotos(() => {}) : picking.pickFiles(() => {}, ['image/*', 'video/*']));
    picking.done();
    for (const path of paths) {
      try {
        const attached = await result<Attachment>('aiAttach', { path });
        const add = (list: Attachment[]) => (list.some((a) => a.path === attached.path) ? list : [...list, attached]);
        const now = useAi.getState();
        // Another chat was opened meanwhile: it goes with the draft of the one it was picked in.
        if (now.chat === chat || chat === null) set({ attachments: add(now.attachments) });
        else drafts.set(chat, { draft: '', ...drafts.get(chat), attachments: add(drafts.get(chat)?.attachments ?? []) });
      } catch (e) {
        tell(e);
      }
    }
  } catch (e) {
    if (!(e instanceof Stopped)) tell(e);
  } finally {
    set((s) => ({ attaching: s.attaching - 1 }));
  }
}

export const detach = (path: string) => set((s) => ({ attachments: s.attachments.filter((a) => a.path !== path) }));

/** Opens the AI sheet to write about the selected or picked clips, which stay so. */
export function askAi() {
  openPanel('ai');
  set((s) => ({ focus: s.focus + 1, dropSelection: false }));
}

/** Puts the request for covers in the field, where what is typed is a wish for them. */
export const askForCover = () => set((s) => ({ cover: true, focus: s.focus + 1 }));

/** Has the AI pick the frame, write the hook and make both covers at once, in the AI sheet. */
export async function makeCover() {
  select(null);
  openPanel('ai');
  set({ cover: true });
  if (!useAi.getState().status) await loadStatus().catch(() => {});
  if (!aiReady(useAi.getState())) return;
  await send({ text: '', cover: true });
  if (useAi.getState().turn) set({ cover: false });
}

const QUESTION_JOB: Record<ModelKind, string> = { speech: 'speech-model', vision: 'vision-models', scene: 'scene-model', separation: 'separation-model', enhance: 'enhance-model', object: 'object-model', voice: 'voice-model' };

/** The speech models for the language the AI asked about, when it is another than the one chosen. */
const useAskedSpeech = create<{ speech: SpeechModels | null }>(() => ({ speech: null }));

/** What the download a question asks about adds up to, in bytes; for the speech model, with what the spoken language needs. */
export function questionBytes(question: ModelQuestion, speech = useModels.getState().speech) {
  if (question.kind !== 'speech') return (question.sizeMb ?? 0) * 1e6;
  const { speechModel, exactTiming } = useSettings.getState();
  const asked = useAskedSpeech.getState().speech;
  return asked ? missingBytes(asked, asked.automatic, exactTiming) : missingBytes(speech, speechModel, exactTiming);
}

/** Answers what the AI's tools wait for; over mobile data Download asks once more. */
export async function answerQuestion(kind: ModelKind, download: boolean) {
  const question = useAi.getState().questions[kind];
  if (!question) return;
  if (download && question.voice && !(await agreeToTerms(question.voice).catch((e) => (tell(e), false)))) return;
  if (download && (await onCellular()) && !(await confirmCellular(questionBytes(question)))) return;
  if (useAi.getState().questions[kind]?.id !== question.id) return;
  const { speechModel, exactTiming } = useSettings.getState();
  if (download) set((s) => ({ downloads: { ...s.downloads, [kind]: `${QUESTION_JOB[kind]}:${question.voice?.id ?? question.id}` } }));
  const speech = { ...(await speechArgs()), timing: exactTiming ? 'download' : 'off' };
  const model = (kind === 'speech' && useAskedSpeech.getState().speech?.automatic) || speechModel;
  await call('answerModelQuestion', { id: question.id, download, model, ...(download ? { speech } : {}) }).catch(tell);
}

let speechQuestions = 0;

async function onQuestion({ kind, question }: { kind: ModelKind; question: ModelQuestion | null }) {
  if (kind === 'speech') {
    const mine = ++speechQuestions;
    const { speechLanguage } = useSettings.getState();
    const other = question?.language && question.language !== speechLanguage ? question.language : null;
    const speech = other ? await call<SpeechModels>('speechModels', { language: other }).catch(() => null) : null;
    if (question) await refreshModels().catch(() => {});
    if (mine !== speechQuestions) return;
    useAskedSpeech.setState({ speech });
  }
  set((s) => ({ questions: { ...s.questions, [kind]: question ?? undefined } }));
}

listen((kind, value) => {
  if (kind === 'agent') onAgent(value);
  else if (kind === 'runSummary') onRun(value);
  else if (kind === 'agentExport') onExport(value);
  else if (kind === 'modelQuestion') onQuestion(value);
  else if (kind === 'job' && value.done) {
    if (Object.values(QUESTION_JOB).includes(value.kind)) {
      Promise.all([refreshModels(), refreshVision()]).catch(() => {});
      if (value.error && !value.cancelled) tell(value.error);
    } else if (value.id.startsWith('agent:')) {
      if (value.cancelled) jobStopped(value.kind);
      else if (value.error && !useAi.getState().turn) set({ failedJob: { kind: value.kind, error: value.error } });
    }
  }
});
