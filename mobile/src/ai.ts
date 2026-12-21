import { create } from 'zustand';

import { listen } from '../modules/nuzky-engine';
import { call, latestJob, loadProjects, message, openProject, runJob, useEngine } from './engine';
import { selected, useEditor } from './editor/state';
import { setSettings, useSettings } from './settings';

/** The ChatGPT account as the engine reports it; it never carries a token. */
export type ChatGptStatus =
  | { state: 'signedOut'; email: string | null; notice: 'ended' | 'notRevoked' | null }
  | { state: 'signedIn'; email: string | null; plan: boolean };

/** Whether an Anthropic API key is kept in the keychain, with its last characters; never the key. */
export type ClaudeStatus = { key: boolean; hint: string | null };

/** A saved or removed key, and whether that ended a Claude conversation. */
type KeyChange = { status: ClaudeStatus; ended: boolean };

export type AiModel = { slug: string; displayName: string; efforts: string[]; defaultEffort: string | null };

export type Step = { id: string; title: string; detail: string | null; status: 'running' | 'done' | 'failed' | 'stopped' };

export type ChatItem =
  | { kind: 'user'; text: string }
  | { kind: 'agent'; text: string; ended?: boolean }
  | { kind: 'steps'; steps: Step[] }
  | { kind: 'options'; id: string; question: string | null; options: { label: string; detail: string | null }[]; chosen: string | null }
  | { kind: 'error'; message: string; retry?: string }
  | { kind: 'stopped' };

type AiState = {
  status: ChatGptStatus | null;
  claude: ClaudeStatus | null;
  models: AiModel[] | null;
  modelsError: string | null;
  items: ChatItem[];
  /** The message the AI works on, by the id the panel gave it. */
  turn: string | null;
  /** The project the conversation is about. */
  epoch: string | null;
  /** The conversation is the tour's scripted one, which no AI answers. */
  demo: boolean;
};

export const useAi = create<AiState>(() => ({
  status: null,
  claude: null,
  models: null,
  modelsError: null,
  items: [],
  turn: null,
  epoch: null,
  demo: false,
}));

const set = useAi.setState;

export { AI_EDITING } from './editor/state';

export const signedIn = (status: ChatGptStatus | null) => status?.state === 'signedIn';
export const planReady = (status: ChatGptStatus | null) => status?.state === 'signedIn' && status.plan;

export const isClaude = (model: string | null) => !!model?.startsWith('claude-');
export const CLAUDE_DEFAULT = 'claude-opus-5-5';

/** Whether AI can edit: a Claude key is kept or ChatGPT lets Nuzky use the plan. */
export const aiReady = (s: Pick<AiState, 'status' | 'claude'>) => !!s.claude?.key || planReady(s.status);

/** Who edits with the chosen model, for the AI panel's header. */
export const providerName = (model: string | null) => (isClaude(model) ? 'Claude' : 'ChatGPT');

export async function loadStatus(renew = false) {
  const [status, claude] = await Promise.all([
    call<ChatGptStatus>('chatgptStatus', { renew }),
    call<ClaudeStatus>('claudeStatus').catch(() => null),
  ]);
  set({ status, claude });
}

/** Keeps the key once Anthropic accepts it and edits with Claude from then on; resolves with why it did not work, or null. */
export async function setClaudeKey(key: string): Promise<string | null> {
  try {
    const { status: claude, ended } = await call<KeyChange>('claudeSetKey', { key });
    set(ended ? { claude, models: null, items: [], turn: null } : { claude, models: null });
  } catch (e) {
    return message(e);
  }
  setSettings({ aiModel: CLAUDE_DEFAULT });
  await loadModels();
  return null;
}

export async function forgetClaudeKey() {
  const { status: claude, ended } = await call<KeyChange>('claudeForget');
  set(ended ? { claude, models: null, items: [], turn: null } : { claude, models: null });
  await loadModels();
}

/** Signs in on OpenAI's page inside the app; resolves with why it did not work, or null. */
export async function signIn(anotherAccount = false): Promise<string | null> {
  const job = await runJob('chatgptSignIn', { anotherAccount });
  if (job.error) return job.cancelled || job.error.startsWith('CANCELLED') ? null : message(job.error);
  set({ status: job.result, models: null });
  if (isClaude(useSettings.getState().aiModel)) setSettings({ aiModel: null });
  loadModels().catch(() => {});
  return null;
}

export async function signOut() {
  if (useAi.getState().turn) await stop();
  set({ status: await call<ChatGptStatus>('chatgptSignOut'), models: null });
}

export async function loadModels() {
  try {
    const models = await call<AiModel[]>('aiModels');
    set({ models, modelsError: null });
    const chosen = useSettings.getState().aiModel;
    if (!models.some((m) => m.slug === chosen))
      setSettings({ aiModel: (models.find((m) => isClaude(m.slug) === isClaude(chosen)) ?? models[0])?.slug ?? null });
  } catch (e) {
    set({ modelsError: message(e) });
  }
}

export const modelName = (models: AiModel[] | null, slug: string | null) => models?.find((m) => m.slug === slug)?.displayName ?? slug;

/** The conversation belongs to one project: another project starts with an empty one. */
export function followProject(epoch: string | null) {
  if (epoch && useAi.getState().epoch !== epoch) set({ epoch, items: [], turn: null, demo: false });
}

/** What a message is about: the open project, or from Your style, how the AI edits every video. */
export type AiAbout = 'project' | 'style';

export async function send(text: string, about: AiAbout = 'project') {
  const model = useSettings.getState().aiModel;
  if (!text.trim() || useAi.getState().turn || !model) return;
  if (about === 'style' && !useEngine.getState().snapshot && !(await openForStyle())) return;
  const s = useAi.getState();
  const turn = Math.random().toString(36).slice(2);
  const items = s.items.map((it) => (it.kind === 'options' && it.chosen === null ? { ...it, chosen: '' } : it));
  set({ items: [...items, { kind: 'user', text }], turn });
  const { transport, snapshot } = useEngine.getState();
  const item = about === 'project' ? selected(snapshot?.project ?? null, useEditor.getState().selection) : null;
  const effort = useAi.getState().models?.find((m) => m.slug === model)?.defaultEffort ?? undefined;
  const playheadUs = about === 'project' ? transport.tUs : undefined;
  try {
    await call('aiSend', { turn, text, model, effort, playheadUs, selection: item ? [item.clip.id] : [], style: about === 'style' });
  } catch (e) {
    if (useAi.getState().turn === turn) fail(message(e), true);
  }
}

/**
 * Sends a request and waits until the AI has answered it; resolves to its last words or its error, empty when it said
 * nothing, and null when it was stopped.
 */
export async function request(text: string): Promise<string | null> {
  await send(text);
  await new Promise<void>((resolve) => {
    if (!useAi.getState().turn) return resolve();
    const unsubscribe = useAi.subscribe((s) => {
      if (s.turn) return;
      unsubscribe();
      resolve();
    });
  });
  const last = useAi.getState().items.at(-1);
  if (last?.kind === 'stopped') return null;
  return last?.kind === 'error' ? last.message : last?.kind === 'agent' ? last.text.trim() : '';
}

/** The AI works through a project's tools, so talking about the style opens the newest project behind the page. */
async function openForStyle() {
  try {
    await loadProjects();
    const newest = useEngine.getState().projects?.find((p) => p.state !== 'broken');
    if (!newest) throw new Error('Make a project first, then talk your style through with AI.');
    await openProject(newest.path);
    followProject(useEngine.getState().snapshot?.sessionEpoch ?? null);
    return true;
  } catch (e) {
    set((s) => ({ items: [...s.items, { kind: 'error', message: message(e) }] }));
    return false;
  }
}

export function choose(id: string, label: string, about: AiAbout = 'project') {
  set((s) => ({ items: s.items.map((it) => (it.kind === 'options' && it.id === id ? { ...it, chosen: label } : it)) }));
  send(label, about);
}

export async function stop() {
  const { turn, demo } = useAi.getState();
  await call('aiStop', { turn: demo ? null : turn });
}

/** Ends the message with an error; one the AI never answered goes back to the field as Try again. */
function fail(text: string, unanswered: boolean) {
  const items = useAi.getState().items.map(stopSteps('failed'));
  const last = items.at(-1);
  const retry = unanswered && last?.kind === 'user' ? last.text : undefined;
  set({ items: [...(retry ? items.slice(0, -1) : items), { kind: 'error', message: text, retry }], turn: null });
  loadStatus().catch(() => {});
}

const stopSteps = (status: Step['status']) => (it: ChatItem) =>
  it.kind === 'steps' ? { ...it, steps: it.steps.map((x) => (x.status === 'running' ? { ...x, status } : x)) } : it;

type AgentEvent = { turn: string } & (
  | { type: 'text'; text: string }
  | { type: 'tool'; id: string; name: string; status: 'running' | 'done' | 'failed'; input?: unknown }
  | { type: 'done'; stopped: boolean }
  | { type: 'error'; code: string; message: string }
);

function onAgent(e: AgentEvent) {
  const s = useAi.getState();
  if (e.turn !== s.turn) return;
  const items = [...s.items];
  const last = items.at(-1);
  if (e.type === 'text') {
    if (last?.kind === 'agent' && !last.ended) items[items.length - 1] = { kind: 'agent', text: last.text + e.text };
    else items.push({ kind: 'agent', text: e.text });
  } else if (e.type === 'tool') {
    const name = e.name.replace(/^nuzky[./]/, '');
    if (HIDDEN.has(name)) {
      if (last?.kind === 'agent' && !last.ended) items[items.length - 1] = { ...last, ended: true };
    } else if (name === 'suggest_options') {
      const offer = offered(e.input);
      if (offer && !items.some((it) => it.kind === 'options' && it.id === e.id))
        items.push({ kind: 'options', id: e.id, chosen: null, ...offer });
    } else {
      const detail = stepDetail(name, e.input);
      if (last?.kind === 'steps') {
        const known = last.steps.some((x) => x.id === e.id);
        const steps = known
          ? last.steps.map((x) => (x.id === e.id ? { ...x, status: e.status, detail: detail ?? x.detail } : x))
          : [...last.steps, { id: e.id, title: stepTitle(name, e.input), detail, status: e.status }];
        items[items.length - 1] = { kind: 'steps', steps };
      } else items.push({ kind: 'steps', steps: [{ id: e.id, title: stepTitle(name, e.input), detail, status: e.status }] });
    }
  } else if (e.type === 'error') {
    return fail(e.message, e.code === 'NOT_SIGNED_IN' || e.code === 'PLAN_UNAVAILABLE');
  } else {
    const ended = items.map(stopSteps(e.stopped ? 'stopped' : 'done'));
    return set({ items: e.stopped ? [...ended, { kind: 'stopped' }] : ended, turn: null });
  }
  set({ items });
}

listen((kind, value) => {
  if (kind === 'agent') onAgent(value);
  else if (kind === 'signInClosed') {
    const job = latestJob('signIn')(useEngine.getState());
    if (job && !job.done) call('cancel', { id: job.id }).catch(() => {});
  }
});

/** Bookkeeping calls that are not steps for the user. */
const HIDDEN = new Set(['begin_run', 'end_run', 'job']);

const TITLES: Record<string, string> = {
  get_guide: 'Reading the guide',
  get_style: 'Reading your style',
  get_state: 'Read the project',
  get_transcript: 'Read the transcript',
  get_cuts: 'Read the cuts',
  transcribe: 'Transcribing',
  apply_edits: 'Editing',
  edit_transcript: 'Cutting by the transcript',
  correct_words: 'Correcting words',
  apply_zooms: 'Adding zooms',
  apply_motion: 'Adding motion',
  cut_to_beats: 'Cutting to the beat',
  build_captions: 'Adding captions',
  text_styles: 'Looking through text styles',
  translate_captions: 'Translating the captions',
  get_chapters: 'Reading the chapters',
  propose_chapters: 'Suggesting chapters',
  inspect_frames: 'Checking frames',
  activity: 'Scanning picture and sound',
  import_media: 'Importing media',
  add_sticker: 'Adding a sticker',
  export_video: 'Exporting',
  undo_run: 'Undoing its changes',
  web_search: 'Searching the web',
  import_web_image: 'Getting a picture from the web',
  inspect_image: 'Looking at a picture',
  clip_metadata: 'Reading when and where clips were shot',
  frame_sheet: 'Looking through a clip',
  quiet_point: 'Finding a quiet spot to cut',
  audio_spectrum: 'Listening for hum and whine',
  describe_clip: 'Describing a clip',
  track_object: 'Following an object',
  search_sounds: 'Looking for sounds',
  add_sound: 'Adding a sound',
  reframe: 'Following the face',
  get_waveform: 'Listening to the sound',
};

const ANALYSES: Record<string, string> = {
  silences: 'Finding pauses',
  loudness: 'Measuring loudness',
  scenes: 'Finding scene changes',
  fillers: 'Finding filler words',
  retakes: 'Finding retakes',
  emphasis: 'Finding sentences to zoom',
  beats: 'Finding the beat',
};

const obj = (v: unknown): Record<string, unknown> => (v && typeof v === 'object' ? (v as Record<string, unknown>) : {});

function stepTitle(name: string, input: unknown): string {
  if (name === 'analyze') return ANALYSES[String(obj(input).kind)] ?? 'Analysing the sound';
  return TITLES[name] ?? name.replace(/_/g, ' ').replace(/^./, (c) => c.toUpperCase());
}

function stepDetail(name: string, input: unknown): string | null {
  const args = obj(input);
  if (name === 'web_search' && typeof args.query === 'string') return args.query;
  if (name === 'apply_edits' && Array.isArray(args.edits)) return args.edits.length === 1 ? '1 change' : `${args.edits.length} changes`;
  return null;
}

function offered(input: unknown) {
  const args = obj(input);
  if (!Array.isArray(args.options)) return null;
  const options = args.options
    .map((o) =>
      typeof o === 'string'
        ? { label: o, detail: null }
        : { label: String(obj(o).label ?? ''), detail: typeof obj(o).detail === 'string' ? (obj(o).detail as string) : null },
    )
    .filter((o) => o.label.trim());
  return options.length ? { question: typeof args.question === 'string' ? args.question : null, options } : null;
}
