/** What the AI panel says of an agent's work: its steps, choices, jobs and answers. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import { formatTime } from "./time";
import type { TimeRange } from "./types";

/** One line of what a run changed, from comparing the project before and after it. */
export interface RunChange {
  text: string;
  /** Clips the line is about, to select them. */
  clipIds: string[];
  /** Where on the timeline to look. */
  atUs: number | null;
  /** The timeline it is about, once the project has more than one. */
  timelineId?: string;
}

export interface Step {
  id: string;
  title: string;
  /**
   * `retrying`: it failed while the agent still works, which may yet do it another way. `skipped`: the agent only wanted
   * to look at something and went on without it. `failed`: the turn is over and nothing made up for it.
   */
  status: "running" | "done" | "retrying" | "skipped" | "failed" | "stopped" | "interrupted";
  detail: string | null;
}

export interface Choice {
  label: string;
  detail: string | null;
}

/** A picture or video the user attached to a message; the panel's own copy when it was pasted. */
export interface Attachment {
  path: string;
  kind: "image" | "video";
  name: string;
  /** A small PNG data URL. */
  preview: string | null;
  /** How long a video is; missing for a picture, and in chats kept before it was. */
  durationUs?: number | null;
}

/** A chat a project keeps, as the list of past chats shows it. */
export interface ChatSummary<Agent extends string = string> {
  id: string;
  agent: Agent;
  title: string;
  updatedMs: number;
}

/** What a button asks the agent for, so Nuzky sends what that work needs with the message (`Task` in crates/mcp/src/known.rs). */
export type AiTask = { type: "translate"; language: string } | { type: "chapters" | "reels" | "plugin" };

export interface PromptContext {
  /** Selected clips at send time, or null when the user removed the chip or nothing is selected. */
  selection: string[] | null;
  playheadUs: number | null;
  frame: boolean;
  /** Sent from the Your style page: about the creator's style, not the open project. */
  style: boolean;
  /** Make a thumbnail: the agent gets the MCP prompt `thumbnail`, with the text as the user's wishes. */
  thumbnail: boolean;
  task?: AiTask;
  /** The pauses the message asks to cut, which only the timeline draws. */
  pauses?: TimeRange[];
  attachments: Attachment[];
}

/** Tool names as the agent reports them: `mcp__nuzky__get_state` (Claude) or `nuzky.get_state` (Codex, OpenCode and Gemini). */
export const toolName = (raw: string) => raw.replace(/^mcp__nuzky__/, "").replace(/^nuzky[./]/, "");

/** Bookkeeping calls the user does not need to see as steps. */
export const HIDDEN = new Set(["begin_run", "end_run", "job"]);
/** The tool an agent offers choices with; the panel shows them as buttons, not as a step. */
export const OFFER = "suggest_options";
export const SEARCHING = "Searching the web";

const IMPORTING = "Importing media";

const TITLES: Record<string, string> = {
  get_guide: "Reading the guide",
  get_state: "Read the project",
  get_transcript: "Read the transcript",
  get_cuts: "Read the cuts",
  transcribe: "Transcribing",
  apply_edits: "Editing",
  edit_transcript: "Cutting by the transcript",
  rough_cut: "Making the rough cut",
  choose_take: "Switching to another take",
  correct_words: "Correcting words",
  apply_zooms: "Adding zooms",
  zoom_on_clicks: "Zooming on clicks",
  apply_motion: "Adding motion",
  cut_to_beats: "Cutting to the beat",
  build_captions: "Adding captions",
  text_styles: "Looking through text styles",
  translate_captions: "Translating the captions",
  get_chapters: "Reading the chapters",
  propose_chapters: "Suggesting chapters",
  inspect_frames: "Checking frames",
  activity: "Scanning picture and sound",
  get_waveform: "Listening to the sound",
  import_media: IMPORTING,
  relink_media: "Relinking missing media",
  add_sticker: "Adding a sticker",
  search_sounds: "Looking for sounds",
  generate_sound: "Making a sound",
  dub_video: "Dubbing the video",
  add_sound: "Adding a sound",
  mix_sound: "Mixing the sound",
  find_broll: "Looking for B-roll",
  add_youtube_video: "Getting a video from YouTube",
  export_video: "Exporting",
  export_timeline: "Exporting for another editor",
  export_thumbnail: "Exporting the cover",
  inspect_thumbnail: "Checking the cover",
  undo_run: "Undoing its changes",
  undo_to: "Restoring a version",
  list_history: "Reading the versions",
  resolve_recovery: "Recovering the project",
  web_search: SEARCHING,
  import_web_image: "Getting a picture from the web",
  inspect_image: "Looking at a picture",
  clip_metadata: "Reading when and where clips were shot",
  frame_sheet: "Looking through a clip",
  quiet_point: "Finding a quiet spot to cut",
  describe_clip: "Describing a clip",
  track_object: "Following an object",
  follow_object: "Keeping something in the frame",
  split_voice: "Splitting the voice from the background",
  enhance_clip: "Enhancing a clip",
  mark_object: "Cutting out an object",
  add_speech: "Reading a commentary aloud",
  segment_subject: "Cutting out the subject",
  reframe: "Following the face",
  propose_reels: "Suggesting reels",
  make_reels: "Making reels",
  measure_template: "Measuring another video's edit",
  use_template: "Using a template",
  list_templates: "Looking through the templates",
  list_team_images: "Looking through the team's images",
  save_template: "Saving a template",
  get_style: "Reading your style",
  change_style: "Changing your style",
  set_cut_level: "Changing how tightly to cut",
  list_plugins: "Looking through plugins",
  plugin_gallery: "Looking in the gallery",
  list_speech_models: "Comparing the caption models",
  run_plugin: "Running a plugin",
  save_plugin: "Saving a plugin",
};

const ANALYSES: Record<string, string> = {
  silences: "Finding pauses",
  loudness: "Measuring loudness",
  scenes: "Finding scene changes",
  still: "Finding where nothing moves",
  fillers: "Finding filler words",
  retakes: "Finding retakes",
  emphasis: "Finding sentences to zoom",
  thumbnail_frames: "Finding frames for a cover",
  covered_faces: "Finding covered faces",
  beats: "Finding the beat",
};

/** Calls that only look at what is there: without one the agent knows less, and the user still has everything. */
const LOOKS = new Set([
  "get_guide",
  "get_state",
  "get_transcript",
  "get_cuts",
  "get_chapters",
  "get_style",
  "get_waveform",
  "quiet_point",
  "inspect_frames",
  "inspect_image",
  "inspect_thumbnail",
  "frame_sheet",
  "text_styles",
  "clip_metadata",
  "list_history",
  "list_plugins",
  "list_speech_models",
]);

const JOBS: Record<string, string> = {
  sound: "Making a sound",
  transcription: "Transcribing",
  export: "Exporting",
  activity: "Scanning picture and sound",
  analysis: "Analysing",
  reframe: "Following the face",
  matte: "Finding the person",
  segment: "Finding the person",
  describe: "Describing a clip",
  track: "Following an object",
};

/** What a job of `kind` an agent started does. */
export const jobTitle = (kind: string) => JOBS[kind] ?? "Working";

const obj = (v: unknown): Record<string, unknown> => (v && typeof v === "object" ? (v as Record<string, unknown>) : {});

/** A short step title for a tool call, from what it was asked; tools from elsewhere keep their own name, as words. */
export function stepTitle(raw: string, input?: unknown): string {
  const name = toolName(raw);
  if (name === "analyze") return ANALYSES[String(obj(input).kind)] ?? "Analysing the video";
  return TITLES[name] ?? name.replace(/^mcp__/, "").replace(/[_\s]+/g, " ").trim().replace(/^./, (c) => c.toUpperCase());
}

const host = (url: unknown): string | null => {
  try {
    return new URL(String(url)).host || null;
  } catch {
    return null;
  }
};

const baseName = (path: unknown) => String(path).split(/[\\/]/).pop()!;

/** The detail worth showing next to a step: which frames, which file, what it searched for. */
export function stepDetail(raw: string, input?: unknown): string | null {
  const args = obj(input);
  const name = toolName(raw);
  if (name === "web_search") return typeof args.query === "string" ? args.query : host(args.url);
  if (name === "import_web_image") return host(args.url);
  if (name === "track_object" && typeof args.words === "string") return args.words;
  if (name === "inspect_frames" && Array.isArray(args.times_us)) return args.times_us.slice(0, 4).map((t) => formatTime(Number(t), false)).join(" · ") + (args.times_us.length > 4 ? " …" : "");
  if ((name === "export_video" || name === "export_thumbnail") && typeof args.path === "string") return baseName(args.path);
  if (name === "apply_edits" && Array.isArray(args.edits)) return args.edits.length === 1 ? "1 change" : `${args.edits.length} changes`;
  if (name === "import_media" && Array.isArray(args.paths)) return args.paths.length === 1 ? baseName(args.paths[0]) : `${args.paths.length} files`;
  return null;
}

export interface ToolCall {
  id: string;
  name: string;
  status: "running" | "done" | "failed";
  /** Left out of updates that say nothing new about it. */
  input?: unknown;
}

/** A step's status as the agent reports it, but one that ends once Stop was pressed was cut short: its job stops first and answers as if it were done. */
function stepStatus({ name, status }: ToolCall, stopping: boolean): Step["status"] {
  if (stopping && status !== "running") return "stopped";
  if (status !== "failed") return status;
  return LOOKS.has(toolName(name)) ? "skipped" : "retrying";
}

/** The same work done again: any later call of the kind makes up for a failed one, but an import only for its own file. */
const sameWork = (a: Step, b: Step) => a.title === b.title && (a.title !== IMPORTING || a.detail === b.detail);

type Item = { kind: string };
type Steps = { kind: "steps"; steps: Step[] };
const isSteps = (item: Item): item is Steps => item.kind === "steps";
const turnStart = (items: Item[]) => items.map((it) => it.kind).lastIndexOf("user") + 1;

/**
 * The conversation with a tool call's news. A call is one step for as long as it lasts, also when something else was
 * shown meanwhile, and a failed one goes once the agent has done the same work after all.
 */
export function withCall<T extends Item>(items: T[], call: ToolCall, stopping = false): (T | Steps)[] {
  const from = turnStart(items);
  const status = stepStatus(call, stopping);
  const detail = stepDetail(call.name, call.input);
  let step: Step = { id: call.id, title: stepTitle(call.name, call.input), status, detail };
  let known = false;
  const next = items.map((it, i): T | Steps => {
    if (!isSteps(it)) return it;
    // A step still running stays where it is when the user sent another message meanwhile.
    const before = it.steps.find((s) => s.id === call.id && (i >= from || s.status === "running"));
    if (!before) return it;
    known = true;
    // Updates may come without the input; what the first one said stays.
    step = { ...step, title: call.input === undefined ? before.title : step.title, detail: detail ?? before.detail };
    return { kind: "steps", steps: it.steps.map((s) => (s.id === call.id ? step : s)) };
  });
  if (!known) {
    const last = next[next.length - 1];
    if (last && isSteps(last)) next[next.length - 1] = { kind: "steps", steps: [...last.steps, step] };
    else next.push({ kind: "steps", steps: [step] });
  }
  if (status !== "done") return next;
  return next.flatMap((it, i): (T | Steps)[] => {
    if (!isSteps(it)) return [it];
    const madeUp = (s: Step) => (s.status === "retrying" || (s.status === "skipped" && i >= from)) && sameWork(s, step);
    const steps = it.steps.filter((s) => !madeUp(s));
    return steps.length === it.steps.length ? [it] : steps.length ? [{ kind: "steps", steps }] : [];
  });
}

/** The steps once the turn is over: what still ran ends as `running`, and what the agent never made up for has failed. */
export function settled<T extends Item>(items: T[], running: "done" | "stopped" | "interrupted"): T[] {
  return items.map((it) =>
    isSteps(it) ? { ...it, steps: it.steps.map((s) => (s.status === "running" ? { ...s, status: running } : s.status === "retrying" ? { ...s, status: running === "stopped" ? "stopped" : "failed" } : s)) } : it,
  );
}

/** Steps that did not work out keep their own rows. */
const APART = new Set<Step["status"]>(["retrying", "skipped", "failed"]);

/** The steps as rows: the same step several times in a row is one that says how many times; one that did not work keeps its own. */
export function grouped(steps: Step[]): (Step & { times: number })[] {
  const rows: (Step & { times: number })[] = [];
  for (const s of steps) {
    const last = rows[rows.length - 1];
    // Every search shows what it searched for, so only a repeat of the same search joins its row.
    const searches = s.title === SEARCHING && last?.detail !== s.detail;
    if (last && last.title === s.title && !APART.has(last.status) && !APART.has(s.status) && !searches) {
      // Calls can run side by side, so the row runs until every one of them is done.
      const status = [last.status, s.status].includes("running") ? "running" : [last.status, s.status].includes("stopped") ? "stopped" : [last.status, s.status].includes("interrupted") ? "interrupted" : s.status;
      rows[rows.length - 1] = { ...s, id: last.id, status, times: last.times + 1 };
    } else rows.push({ ...s, times: 1 });
  }
  return rows;
}

/** Said beside a step that did not simply go through, as its icon alone would not say it. */
const STATUS_WORDS: Partial<Record<Step["status"], string>> = {
  retrying: "Didn't work yet",
  skipped: "Skipped",
  failed: "Didn't work",
  stopped: "Stopped",
  interrupted: "Interrupted",
};

/** What a row of `grouped` says beside its title. */
export const rowDetail = (s: Step & { times: number }) => STATUS_WORDS[s.status] ?? (s.times > 1 ? `${s.times} times` : s.detail);

export function offered(input: unknown): { question: string | null; options: Choice[] } | null {
  const args = obj(input);
  if (!Array.isArray(args.options)) return null;
  const options = args.options
    .map((o) => (typeof o === "string" ? { label: o, detail: null } : { label: String(obj(o).label ?? ""), detail: typeof obj(o).detail === "string" ? (obj(o).detail as string) : null }))
    .filter((o) => o.label.trim());
  return options.length ? { question: typeof args.question === "string" ? args.question : null, options } : null;
}

/** An item of a conversation, as far as copying the agent's replies needs it. */
type Said = { kind: "agent"; text: string } | { kind: "options"; question: string | null; options: Choice[] } | { kind: "user" | "run" | "stopped" | "steps" | "error" | "file" | "team" | "teamStyle" | "looks" };

/** Where Copy stands after each of the agent's finished replies, by the item it follows, with all the agent wrote there as Markdown. */
export function replies(items: Said[]): Map<number, string> {
  const found = new Map<number, string>();
  let turn: string[] = [];
  let copyAt = -1;
  const endTurn = () => {
    if (copyAt >= 0) found.set(copyAt, turn.join("\n\n"));
    turn = [];
    copyAt = -1;
  };
  items.forEach((item, i) => {
    if (item.kind === "user") endTurn();
    else if (item.kind === "agent") {
      turn.push(item.text);
      copyAt = i;
    } else if (item.kind === "options") {
      turn.push([item.question, ...item.options.map((o) => `- ${o.label}${o.detail ? `: ${o.detail}` : ""}`)].filter(Boolean).join("\n"));
      copyAt = i;
    } else if ((item.kind === "run" || item.kind === "stopped" || item.kind === "file") && copyAt >= 0) copyAt = i;
  });
  endTurn();
  return found;
}

/** A chat's title: its first message, or the names of what was attached to it. */
export const chatTitle = (first: { text: string; attachments?: Attachment[] }) =>
  (first.text || (first.attachments ?? []).map((a) => a.name).join(", ")).replace(/\s+/g, " ").trim().slice(0, 120);

/** What went with a message, in the words under it; `thumbnail` names the request for a cover. */
export function describeContext(c: PromptContext, thumbnail = "Make a thumbnail"): string | null {
  if (c.style) return "Your style";
  const parts: string[] = c.thumbnail ? [thumbnail] : [];
  if (c.selection) parts.push(c.selection.length === 1 ? "1 clip" : `${c.selection.length} clips`);
  if (c.playheadUs !== null) parts.push(`${c.frame ? "Frame" : "Playhead"} ${formatTime(c.playheadUs, false)}`);
  return parts.length ? parts.join(" · ") : null;
}
