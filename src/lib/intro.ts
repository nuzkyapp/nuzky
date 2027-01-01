import { create } from "zustand";
import { KIND_AGENT } from "../components/ai/AgentMark";
import { VIDEO_EXTENSIONS } from "../components/panel/assets";
import { agentName, anyAgent, loadAgents, send, sendBlocked, useAgent } from "./agent";
import { seekBeside, useAgentCursor } from "./agentCursor";
import { api, plainError } from "./api";
import { after, letHeadRun, noteLeaving, zipTimes } from "./glide";
import { planReady, useChatGpt } from "./chatgpt";
import { blocked, newProject, newProjectFromMedia, onlyPristine, openProject, refreshLibrary, showEditor, useLibrary } from "./library";
import { cutPauses, heardAll, pausesIn, useNextMove, wholeLength, type Pause } from "./nextMove";
import { pickFiles } from "./pick";
import { CAPTION_STYLES, canvasSize, canvasUnit, sameRatio, scaleStyle } from "./presets";
import { openPhone, useRemote } from "./remote";
import { lookOnline } from "./onlineSpeech";
import { about } from "./onlineWords";
import { captionLook, startSpeech, useSpeech } from "./speech";
import { aiLocked, canSplitClip, currentEpoch, deleteSide, isSpeechCaptionTrack, mainClips, openLibrary, presetOver, projectDuration, sendPreview, splitAtPlayhead, useEditor } from "./store";
import { stored } from "./stored";
import { speechBlocker } from "./transcript";
import { useWelcome } from "./welcome";
import type { CaptionGhost, CaptionPreset, JobEvent, Project, Snapshot } from "./types";

/**
 * The intro: a new user cuts their own video, one drawn move at a time, in an editor that starts almost empty. It has no
 * script. The step is read from the project (`stepOf`), so an undo, a redo or an edit nobody asked for leads to the right
 * one by itself, and only what the project cannot say is kept.
 */

/** `start`: Start with a video of you talking, before there is a project. `free`: no pauses, so a cut anywhere. */
export type Step = "start" | "listen" | "free" | "split" | "trim" | "rest" | "captions";

interface Kept {
  state: "off" | "running" | "skipped" | "done";
  /** The project it runs in; null before there is one. */
  project: string | null;
  /** The pauses the person keeps, by `Pause.key`. */
  kept: string[];
  /** The first pause cut in the intro; until then the first cut is made in two moves by hand. */
  cut: string | null;
  /** The person chose Just me in setup, so the intro goes without AI also where an agent is installed. */
  alone: boolean;
}

/** How far the words for captions are. `none`: nothing is said in the video, so the intro ends without captions. */
export type Words = { state: "off" | "working" | "ready" | "none" } | { state: "failed"; message: string; downloading: boolean };

interface Intro extends Kept {
  /** A video is being opened on the first step. */
  opening: boolean;
  /** Listening for silence has shown long enough to be read, and the language menu is closed. */
  listened: boolean;
  /** The agent can take a message; null while it is being looked at. */
  aiReady: boolean | null;
  /** The person closed the AI panel, or its turn left pauses, so the rest is cut by hand. */
  byHand: boolean;
  /** The person closed the AI panel. */
  aiClosed: boolean;
  /** The AI panel is open beside the captions in a window without room for both. */
  aiOpen: boolean;
  /** The request being answered: how many pauses it asked for, or null when the person wrote their own. */
  asked: { total: number | null } | null;
  /** The last pauses are closing on the timeline: the step whose cut it was stays until they have. */
  closing: Step | null;
  /** The pane of caption styles has its pictures and is on its way in. */
  stylesIn: boolean;
  words: Words;
  /** What is left to download for the words, in MB, as it was when they were asked for. */
  downloadMb: number;
  /** What ElevenLabs charges for the words, such as "about 3¢"; null while this computer recognises them. */
  online: string | null;
  /** The captions the words would get, with the revision they are for. */
  captions: { epoch: string; list: CaptionGhost[] } | null;
  /** The style the captions are drawn in, and whether the person chose it. */
  style: string;
  chosen: boolean;
  /** The style under the pointer, drawn in the preview meanwhile. */
  pointed: string | null;
  /** The captions are being made in the chosen style. */
  making: boolean;
  /** Just finished in this session: the first Tools says so, until another project opens. */
  finished: { epoch: string; revision: number } | null;
  /** Just skipped in this session: the way back shows until the next edit. */
  skipped: { epoch: string; revision: number; cuts: boolean } | null;
}

const KEY = "nuzky.intro";
/** The least the cuts take out for the result to say so. */
const MIN_CUT_US = 500_000;
/** Long enough to read what Nuzky does and to see the pauses drawn, also when a short video is heard at once. */
const LISTEN_MS = 2600;
/** The words of a caption before any are recognised. */
export const STAND_IN = "Your words here";
/** The caption styles the intro offers; the Captions tab has them all. */
export const INTRO_STYLES = ["Nuzky", "Minimal", "Headline", "Yellow", "Karaoke", "Clean"].flatMap((name) => CAPTION_STYLES.filter((s) => s.name === name));

function load(): Kept {
  const v = stored<Partial<Kept>>(KEY);
  const state = v?.state && ["running", "skipped", "done"].includes(v.state) ? v.state : "off";
  return {
    state,
    project: typeof v?.project === "string" ? v.project : null,
    kept: Array.isArray(v?.kept) ? v.kept.filter((k) => typeof k === "string") : [],
    cut: typeof v?.cut === "string" ? v.cut : null,
    alone: v?.alone === true,
  };
}

const FRESH = {
  opening: false,
  listened: false,
  aiReady: null,
  byHand: false,
  aiClosed: false,
  aiOpen: false,
  asked: null,
  closing: null,
  stylesIn: false,
  words: { state: "off" },
  downloadMb: 0,
  online: null,
  captions: null,
  style: INTRO_STYLES[0].name,
  chosen: false,
  pointed: null,
  making: false,
  finished: null,
  skipped: null,
} satisfies Omit<Intro, keyof Kept>;

export const useIntro = create<Intro>(() => ({ ...load(), ...FRESH }));
const keep = ({ state, project, kept, cut, alone }: Kept) => JSON.stringify({ state, project, kept, cut, alone });
useIntro.subscribe((s, prev) => keep(s) !== keep(prev) && localStorage.setItem(KEY, keep(s)));

/** Whether the open project shows the intro's editor in place of the whole one. */
export const introRunsIn = (snap: Snapshot | null, s: Kept = useIntro.getState()) => s.state === "running" && !!snap && !snap.recovery && s.project === snap.path;

export const useIntroRuns = () => {
  const path = useEditor((s) => (s.snap && !s.snap.recovery ? s.snap.path : null));
  return useIntro((s) => s.state === "running" && path !== null && s.project === path);
};

/** Whether the edit the intro just ended with took out every long pause there was. */
export function usePausesGone(): boolean {
  const snap = useEditor((s) => s.snap);
  const finished = useIntro((s) => s.finished?.epoch);
  useNextMove((s) => s.found);
  return !!snap && finished === snap.sessionEpoch && heardAll(finished) && pausesIn(snap.project).length === 0 && wholeLength(snap.project) - projectDuration(snap.project) > MIN_CUT_US;
}

/** Whether the first step, Start with a video of you talking, is on screen. */
export const useIntroStarts = () => useIntro((s) => s.state === "running" && s.project === null);
export const introStarts = () => {
  const { state, project } = useIntro.getState();
  return state === "running" && project === null;
};

/** The pauses still to be cut: those drawn without the ones the person keeps. */
export const pending = (pauses: Pause[], kept: string[]) => pauses.filter((p) => !kept.includes(p.key));

/** The first pause that a split and a trim can take out: both need a frame of the video on each side. */
function firstCut(pauses: Pause[], project: Project): Pause | undefined {
  const { fps } = project.canvas;
  const inside = (t: number) => mainClips(project).some((c) => canSplitClip(c, t, fps));
  return pauses.find((p) => inside(p.startUs) && inside(p.endUs));
}

export interface Move {
  step: Step;
  /** The pause the step is about. */
  next: Pause | null;
  /** The pauses the rest cuts. */
  left: Pause[];
}

/** The project the timeline draws: the one before a change while the agent's pointer is on its way to it. */
const drawnIn = (snap: Snapshot) => useAgentCursor.getState().held ?? snap.project;

/** The step the project is at, read from what is on the timeline and from the pauses found so far. */
function stepOf(snap: Snapshot, s: Pick<Intro, "kept" | "cut" | "listened" | "closing"> = useIntro.getState(), project = drawnIn(snap)): Move {
  const left = pending(pausesIn(project), s.kept);
  const heard = heardAll(snap.sessionEpoch);
  const at = (step: Step, next: Pause | null = null): Move => ({ step, next, left });
  if (!s.listened) return at("listen");
  if (s.closing) return at(s.closing);
  const started = left.find((p) => p.split);
  if (started) return at("trim", started);
  if (s.cut === null) {
    const first = firstCut(left, project);
    if (first) return at("split", first);
    if (!heard) return at("listen");
    if (left.length === 0) return at(mainClips(project).length > 1 || pausesIn(project).length > 0 ? "captions" : "free");
  }
  if (left.length > 0) return at("rest");
  return at(heard ? "captions" : "listen");
}

/** The step of the open project, or null while the intro does not show in it. */
function moveNow(): Move | null {
  const { snap } = useEditor.getState();
  return snap && introRunsIn(snap) ? stepOf(snap) : null;
}

/** The step of the open project as it changes; `drawn` is the project the timeline draws when that is another one. */
export function useMove(drawn?: Project): Move | null {
  const snap = useEditor((s) => s.snap);
  const runs = useIntroRuns();
  const kept = useIntro((s) => s.kept);
  const cut = useIntro((s) => s.cut);
  const listened = useIntro((s) => s.listened);
  const closing = useIntro((s) => s.closing);
  useAgentCursor((s) => s.held);
  useNextMove((s) => s.found);
  useNextMove((s) => s.gaveUp);
  return runs && snap ? stepOf(snap, { kept, cut, listened, closing }, drawn) : null;
}

/** The AI's own way: it is connected, the person wants it, and the first cut is made. */
export const withAi = (s: Pick<Intro, "aiReady" | "alone" | "byHand">) => s.aiReady === true && !s.alone && !s.byHand;

const COUNTS = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
/** "five", or the digits past twelve. */
export const inWords = (n: number) => COUNTS[n] ?? String(n);
/** What the person sends to the AI about the pauses left. */
const requestFor = (n: number, first: boolean) => (n === 1 ? `Cut the ${first ? "" : "other "}pause` : `Cut the ${first ? "" : "other "}${inWords(n)} pauses`);

/** What was in the AI field before the intro wrote its request there. */
let keptDraft = "";
/** The request the intro wrote last, so words of the person's own are never replaced. */
let written = "";
/** The request sent last, which a turn that failed gives back to the field. */
let sent = "";

function clearRequest() {
  const { draft } = useAgent.getState();
  if (draft && (draft === written || draft === sent)) useAgent.setState({ draft: keptDraft });
  written = keptDraft = sent = "";
  useAgent.setState({ pauses: null });
}

/** Where the person was when the intro started, to go back there from its first step. */
let cameFrom: { view: "home" | "editor"; path: string; name: string } | null = null;

/** Opens the intro at its first step, Start with a video of you talking. */
export async function startIntro(): Promise<void> {
  const { playing, view, snap } = useEditor.getState();
  if (playing) void api.pause();
  cameFrom = snap && { view, path: snap.path, name: snap.project.name };
  clearRequest();
  useIntro.setState({ ...FRESH, state: "running", project: null, kept: [], cut: null, alone: useWelcome.getState().ai === "me" });
  void refreshLibrary();
  void lookForAi();
}

/** Whether the agent of the AI panel can take a message now: installed, and signed in as far as it can say. */
async function lookForAi() {
  if (useIntro.getState().alone) return useIntro.setState({ aiReady: false });
  await loadAgents();
  const { agent, agents } = useAgent.getState();
  if (agent === "chatgpt") {
    const status = useChatGpt.getState().status ?? (await api.chatgptStatus(false).catch(() => null));
    return useIntro.setState({ aiReady: planReady(status) });
  }
  if (!agents?.find((a) => a.id === agent)?.path || !anyAgent()) return useIntro.setState({ aiReady: false });
  const kind = (Object.keys(KIND_AGENT) as (keyof typeof KIND_AGENT)[]).find((k) => KIND_AGENT[k] === agent);
  const status = kind && (await api.agentStatus(kind).catch(() => null));
  useIntro.setState({ aiReady: !kind || (!!status?.installed && status.signedIn !== "signedOut") });
}

/** The intro goes on in the project open now, with a video on its timeline. */
function begin() {
  const { snap } = useEditor.getState();
  if (!snap || !introStarts()) return;
  useIntro.setState({ project: snap.path, opening: false, kept: [], cut: null, listened: false });
  useEditor.getState().select([]);
  enter();
}

/** Starts a new project of these videos and the intro in it. */
export function openVideos(paths: string[]) {
  const videos = paths.filter((p) => VIDEO_EXTENSIONS.includes(p.split(".").pop()?.toLowerCase() ?? ""));
  if (videos.length === 0) return useEditor.getState().toast({ kind: "error", text: "Choose a video of you talking. Nuzky can't start the intro with those files." });
  if (useIntro.getState().opening) return;
  useIntro.setState({ opening: true });
  newProjectFromMedia(videos, begin, () => useIntro.setState({ opening: false }));
}

export async function pickVideo() {
  const picked = await pickFiles({ multiple: true, filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }] });
  if (picked && picked.length > 0) openVideos(Array.isArray(picked) ? picked : [picked]);
}

/** The projects there were before Your phone opened, so one that arrives from the phone is told apart. */
let before: Set<string> | null = null;

/** Your phone, over the first step: a project that arrives from the phone meanwhile, or a video its browser sends, starts the intro. */
export function sendFromPhone() {
  before = new Set(useLibrary.getState().projects?.map((p) => p.path) ?? []);
  openPhone();
}

useRemote.subscribe((s, prev) => {
  if (!before || !introStarts() || !(s.dialog && s.link) || (prev.dialog && prev.link)) return;
  const { snap } = useEditor.getState();
  if (snap && projectDuration(snap.project) > 0) newProject(1080, 1920);
});

useLibrary.subscribe((s, prev) => {
  if (!before || s.projects === prev.projects || !introStarts()) return;
  const sent = s.projects?.find((p) => !before!.has(p.path) && p.durationUs > 0);
  if (!sent) return;
  before = null;
  useRemote.setState({ dialog: false });
  openProject(sent, undefined, () => {
    if (useEditor.getState().snap?.elsewhere) void api.nearbyEditHere().catch(() => {});
    begin();
  });
});
useEditor.subscribe((s, prev) => {
  if (!before || !introStarts() || s.snap === prev.snap || !s.snap || s.snap.sessionEpoch !== prev.snap?.sessionEpoch) return;
  if (mainClips(s.snap.project).length === 0 || mainClips(prev.snap.project).length > 0) return;
  before = null;
  useRemote.setState({ dialog: false });
  void takeShape(s.snap.project).then(begin);
});

/** The empty project was made before anyone knew the video, so it takes the video's shape now, as a project made of it has. */
async function takeShape(project: Project) {
  const video = project.assets.find((a) => a.width > 0);
  if (!video || sameRatio(video, project.canvas)) return;
  await useEditor.getState().edit({ type: "setCanvas", ...canvasSize(video, Math.min(project.canvas.width, project.canvas.height)) });
}

/** Leaves the first step: to the empty project in the whole editor, or with projects of their own back where the person was. */
export function lookAround() {
  const { snap } = useEditor.getState();
  before = null;
  useIntro.setState({ state: "skipped", project: null, opening: false });
  useNextMove.setState({ on: false });
  if (onlyPristine(useLibrary.getState().projects, snap)) {
    showEditor();
    return openLibrary("tools");
  }
  if (cameFrom && cameFrom.path !== snap?.path) openProject(cameFrom);
  else if (cameFrom) useEditor.setState({ view: cameFrom.view });
}

/** Shows the whole editor at once, with every edit kept; Back to intro goes on at the same step. */
export function skipIntro() {
  if (introStarts()) return lookAround();
  const { snap } = useEditor.getState();
  if (!snap || !introRunsIn(snap)) return;
  leave();
  useIntro.setState({ state: "skipped", skipped: { epoch: snap.sessionEpoch, revision: snap.revision, cuts: snap.canUndo } });
  useNextMove.setState({ on: false });
}

/** Back to intro, in the project it was skipped in. */
export function backToIntro() {
  const { snap } = useEditor.getState();
  if (!snap || !canGoBack(snap)) return;
  wordsFor = undefined;
  useIntro.setState({ ...FRESH, state: "running", listened: true });
  showEditor();
  resume();
}

const canGoBack = (snap: Snapshot | null, s: Kept = useIntro.getState()) => s.state === "skipped" && !!snap && s.project === snap.path;

/** Every pane is there: what the intro set up for itself goes, and Tools says what is done and what is left. */
function finish() {
  const { snap } = useEditor.getState();
  if (!snap) return;
  leave();
  useIntro.setState({ state: "done", finished: { epoch: snap.sessionEpoch, revision: snap.revision } });
  useNextMove.setState((s) => ({ on: true, projects: [...s.projects.filter((p) => p !== snap.path), snap.path] }));
}

/** Puts back what belongs to the editor, not to the intro. */
function leave() {
  noteLeaving();
  clearRequest();
  void sendPreview(null);
  useNextMove.setState({ intro: null });
  useEditor.getState().select([]);
  openLibrary("tools");
}

/** What a step or the intro's project needs once it shows: after a start, a restart or a project opened again. */
function resume() {
  const { snap } = useEditor.getState();
  if (!snap || !introRunsIn(snap)) return;
  useNextMove.setState({ intro: snap.path });
  if (useIntro.getState().aiReady === null) void lookForAi();
  if (useIntro.getState().listened || useSpeech.getState().language !== "auto") void findWords();
}

let listening = 0;
let choosing = false;

/** Starts the listening step: it shows for a moment, and for as long as the language is being chosen. */
function enter() {
  window.clearTimeout(listening);
  resume();
  const over = () => {
    if (choosing) return void (listening = window.setTimeout(over, 200));
    if (!moveNow()) return;
    useIntro.setState({ listened: true });
    void findWords();
  };
  listening = window.setTimeout(over, LISTEN_MS);
}

/** The language menu is open, so the step waits for it. */
export const choosingLanguage = (on: boolean) => void (choosing = on);

/** Until it was finished or skipped, the intro goes on after a restart: at its first step, or in its project, which opens when another one is. */
export async function resumeAtLaunch() {
  const { snap } = useEditor.getState();
  if (useIntro.getState().state !== "running" || !snap || snap.recovery) return;
  if (introStarts()) return void lookForAi();
  if (introRunsIn(snap)) return showEditor();
  await refreshLibrary();
  const { state, project } = useIntro.getState();
  const { projects } = useLibrary.getState();
  // The person may have opened something meanwhile.
  if (state !== "running" || !projects || useEditor.getState().view !== "home") return;
  const left = projects.find((p) => p.path === project);
  if (!left) return void startIntro();
  if (!blocked(left)) openProject(left);
}

/** Makes the drawn move, as a click on its key does. */
export async function makeMove() {
  const move = moveNow();
  if (!move || aiLocked()) return;
  const { seek } = useEditor.getState();
  if (move.step === "split" && move.next) {
    seek(move.next.startUs);
    await splitAtPlayhead();
  } else if (move.step === "free") await splitAtPlayhead();
  else if (move.step === "trim" && move.next) {
    seek(move.next.endUs);
    await deleteSide("left");
  } else if (move.step === "rest") await cutRest();
}

/** Asks the AI for the pauses left, or without it cuts them all as one undo step. */
export async function cutRest() {
  const move = moveNow();
  if (move?.step !== "rest" || move.left.length === 0 || aiLocked()) return;
  const s = useIntro.getState();
  if (withAi(s) && !sendBlocked(false)) return void send();
  const { kept } = s;
  await cutPauses((key) => !kept.includes(key));
}

/** Keeps the pause, or marks it to be cut again. */
export function toggleKept(key: string) {
  if (aiLocked()) return;
  useIntro.setState((s) => ({ kept: s.kept.includes(key) ? s.kept.filter((k) => k !== key) : [...s.kept, key] }));
}

/** Whether the AI panel shows: with the pauses left while the AI cuts them, and beside the captions once it did. */
export function aiShows(s: Pick<Intro, "aiReady" | "alone" | "byHand" | "aiClosed" | "aiOpen">, step: Step, talked: boolean, wide: boolean) {
  if (s.aiReady !== true || s.alone) return false;
  if (step === "captions") return s.aiOpen || (wide && talked && !s.aiClosed);
  return step === "rest" && !s.aiClosed && (!s.byHand || talked);
}

/** Closes or opens the AI panel in the intro; closed over the pauses left, they are cut by hand. */
export function showIntroAi(on: boolean) {
  useIntro.setState({ aiClosed: !on, aiOpen: on, byHand: !on });
}

/** The person's own Split and Trim left do the moves; the playhead waits where the next one is made. */
let target: { key: string; atUs: number } | null = null;

/** The playhead stays on a cut long enough for the cut to be felt. */
const STRUCK_MS = 150;
/** What comes after the last pause waits this long for its gap to have closed. */
const CLOSED_MS = 120;

let drawnBefore: Project | null = null;

/** Notices on the timeline, as it draws it, that the last pauses go, and holds the next step back until they have closed. */
function noteClosing() {
  const { snap } = useEditor.getState();
  const now = snap && introRunsIn(snap) ? drawnIn(snap) : null;
  const was = drawnBefore;
  drawnBefore = now;
  const s = useIntro.getState();
  if (!snap || !was || !now || was === now || s.closing || !s.listened) return;
  const [before, left] = [was, now].map((p) => pending(pausesIn(p), s.kept).length);
  if (before === 0 || left > 0 || projectDuration(now) >= projectDuration(was)) return;
  const { release } = useAgentCursor.getState();
  useIntro.setState({ closing: stepOf(snap, s, was).step });
  after((release?.to === now ? release.ms : zipTimes(before).total) + CLOSED_MS, () => useIntro.setState({ closing: null }));
}

/** Playing took the playhead away from the move, so it comes back once the video stops. */
const strayed = () => target && /^(split|trim)/.test(target.key) && (target = null);

function follow() {
  const move = moveNow();
  if (!move) return void (target = null);
  const { playing, snap } = useEditor.getState();
  const at =
    move.step === "split" && move.next
      ? { key: `split ${move.next.key}`, atUs: move.next.startUs }
      : move.step === "trim" && move.next
        ? { key: `trim ${move.next.key}`, atUs: move.next.endUs }
        : move.step === "free"
          ? { key: "free", atUs: Math.round(projectDuration(snap!.project) / 2) }
          : move.step === "captions"
            ? { key: "captions", atUs: inFirstCaption() }
            : { key: move.step, atUs: -1 };
  if (at.key === target?.key) return;
  if (playing) return;
  const justSplit = move.step === "trim" && target?.key.startsWith("split");
  target = at;
  if (at.atUs < 0) return;
  const go = () => {
    if (target !== at || useEditor.getState().playing) return;
    letHeadRun();
    seekBeside(at.atUs);
  };
  if (justSplit) after(STRUCK_MS, go);
  else go();
}

/** Inside the first caption, on its second word, so the style's colour of the spoken word shows. */
export function inFirstCaption() {
  const first = useIntro.getState().captions?.list[0];
  return first ? Math.round(first.startUs + Math.min(1_000_000, (first.endUs - first.startUs) * 0.45)) : Math.min(1_200_000, Math.round(projectDuration(useEditor.getState().snap!.project) / 2));
}

/** Remembers the first pause cut in the intro, so the rest goes in one move, and forgets it once an undo brings it back. */
function noteCut(now: Snapshot, was: Snapshot) {
  const { cut } = useIntro.getState();
  const [there, before] = [pausesIn(now.project), pausesIn(was.project)];
  if (cut !== null) {
    if (there.some((p) => p.key === cut)) useIntro.setState({ cut: null });
    return;
  }
  const gone = before.find((p) => !there.some((q) => q.key === p.key));
  if (gone && projectDuration(now.project) < projectDuration(was.project)) useIntro.setState({ cut: gone.key });
}

/** Writes the request into the AI field while it holds nothing of the person's own, with the pauses it means. */
function writeRequest() {
  const move = moveNow();
  const s = useIntro.getState();
  const { draft, status } = useAgent.getState();
  if (status !== "idle" || useAgentCursor.getState().held) return;
  if (move?.step !== "rest" || move.left.length === 0 || !withAi(s)) return void (written && clearRequest());
  const text = requestFor(move.left.length, s.cut === null);
  const pauses = { text, ranges: move.left.map(({ startUs, endUs }) => ({ startUs, endUs })) };
  if (draft !== written && written) return;
  if (!written) keptDraft = draft;
  written = text;
  useAgent.setState({ draft: text, pauses, thumbnail: false, agentCount: 1, dropPlayhead: true, dropSelection: true });
}

/** The agent has answered, but its pointer is still on its way to its last cuts. */
let answered = false;

/** Pauses the agent left once its turn is over and shown are the person's to cut, whether it failed, was stopped or chose to leave them. */
function turnEnded() {
  answered = false;
  const { asked } = useIntro.getState();
  const left = !!asked?.total && !!moveNow()?.left.length;
  useIntro.setState({ asked: null, ...(left ? { byHand: true } : {}) });
  if (asked?.total && !useAgent.getState().draft && document.activeElement instanceof HTMLTextAreaElement) document.activeElement.blur();
  window.setTimeout(advance);
}

/** Moves on: what the step needs once the project, the pauses or the words changed. */
function advance() {
  const move = moveNow();
  if (!move) return;
  follow();
  writeRequest();
  if (move.step === "captions" && useAgent.getState().status === "idle" && !useEditor.getState().aiRun) {
    const { snap } = useEditor.getState();
    const { words, making } = useIntro.getState();
    if (captionsMade(snap!.project) && !making) return finish();
    if (words.state === "none") return finish();
  }
}

const captionsMade = (project: Project) => project.tracks.some((t) => isSpeechCaptionTrack(t) && t.clips.length > 0);

useEditor.subscribe((s, prev) => {
  if (useIntro.getState().state === "off") return;
  if (s.snap !== prev.snap && s.snap) {
    const opened = s.snap.sessionEpoch !== prev.snap?.sessionEpoch;
    if (opened) {
      const { state, project } = useIntro.getState();
      drawnBefore = null;
      useIntro.setState({ closing: null, finished: null, skipped: null, captions: null, words: { state: "off" }, making: false, asked: null });
      if (state === "running" && project === s.snap.path) {
        useIntro.setState({ listened: true });
        resume();
      } else if (project !== null && useNextMove.getState().intro) {
        clearRequest();
        useNextMove.setState({ intro: null });
      }
    } else {
      const { skipped } = useIntro.getState();
      if (skipped && s.snap.revision !== skipped.revision) useIntro.setState({ skipped: null });
      if (prev.snap && introRunsIn(s.snap)) {
        letHeadRun();
        noteCut(s.snap, prev.snap);
        if (s.selection.length > 0) s.select([]);
      }
    }
    void readCaptions();
    noteClosing();
  }
  if (prev.playing && !s.playing) strayed();
  if (s.snap !== prev.snap || s.playing !== prev.playing || s.aiRun !== prev.aiRun) advance();
});
useAgentCursor.subscribe((s, prev) => {
  if (s.held === prev.held || useIntro.getState().state !== "running") return;
  noteClosing();
  if (answered && !s.held) turnEnded();
  advance();
});
useNextMove.subscribe((s, prev) => (s.found !== prev.found || s.gaveUp !== prev.gaveUp) && advance());
useIntro.subscribe((s, prev) => {
  if (s.kept !== prev.kept || s.closing !== prev.closing || s.cut !== prev.cut || s.listened !== prev.listened || s.words !== prev.words || s.making !== prev.making || s.aiReady !== prev.aiReady || s.byHand !== prev.byHand || s.captions !== prev.captions) advance();
});

useAgent.subscribe((s, prev) => {
  if (s.status === prev.status || useIntro.getState().state !== "running") return;
  const move = moveNow();
  if (!move) return;
  if (prev.status === "idle") {
    const ours = s.items.findLast((i) => i.kind === "user");
    const text = requestFor(move.left.length, useIntro.getState().cut === null);
    const asks = ours?.kind === "user" && ours.text === text;
    useIntro.setState({ asked: { total: asks ? move.left.length : null } });
    if (asks) {
      if (keptDraft) useAgent.setState({ draft: keptDraft });
      sent = text;
      written = keptDraft = "";
    }
    useAgent.setState({ pauses: null });
  } else if (s.status === "idle") {
    if (useAgentCursor.getState().held) answered = true;
    else turnEnded();
  }
});

/** The transcript job of the intro, whose news its captions step tells in place of toasts. */
let wordsJob: string | null = null;
/** Transcribing the project `epoch` was asked for already. */
let wordsFor: string | undefined;

/**
 * Downloads the speech model when it is missing and recognises the words in the background, so they wait as captions by
 * the time the pauses are cut.
 */
async function findWords(again = false) {
  const { snap } = useEditor.getState();
  if (!snap || !introRunsIn(snap) || (wordsFor === snap.sessionEpoch && !again)) return;
  const epoch = (wordsFor = snap.sessionEpoch);
  const here = () => currentEpoch() === epoch;
  if (speechBlocker(snap.project)) return useIntro.setState({ words: { state: "none" } });
  useIntro.setState({ words: { state: "working" } });
  const { model, language } = useSpeech.getState();
  const [setup, look] = await Promise.all([api.speechSetup(language).catch(() => null), lookOnline()]);
  if (!here()) return;
  const missing = look?.on ? 0 : (setup?.models.find((m) => m.id === (setup.picked ?? setup.automatic ?? model))?.missingMb ?? 0) + (setup?.voiceDetectorMissingMb ?? 0);
  useIntro.setState({ downloadMb: missing, online: look?.on ? about(look.missing.price).toLowerCase() : null });
  wordsJob = await startSpeech(null);
  if (!here()) return;
  if (!wordsJob) useIntro.setState({ words: { state: "failed", message: "", downloading: false } });
  else followWords(useEditor.getState().jobs, {});
}

/** The person said which language they speak: the words are recognised in it from the start. */
export async function speakLanguage(restart: boolean) {
  if (restart && wordsJob) {
    await api.cancelJob(wordsJob);
    wordsJob = null;
  }
  void findWords(restart);
}

export const tryWordsAgain = () => void findWords(true);

/** Whether the captions step tells how the job went, so no toast does. */
export const introTells = (job: JobEvent) => useIntro.getState().state === "running" && (job.kind === "transcript" || job.kind === "captions") && !!moveNow() && !job.message?.includes("MODEL_WEAK");

useEditor.subscribe((s, prev) => {
  if (s.jobs !== prev.jobs) followWords(s.jobs, prev.jobs);
});

function followWords(jobs: Record<string, JobEvent>, before: Record<string, JobEvent>) {
  if (useIntro.getState().state !== "running" || wordsFor !== currentEpoch()) return;
  const heard = Object.values(jobs).some((j) => j.kind === "transcript" && j.status === "done" && j !== before[j.id]);
  if (heard) useIntro.setState({ words: { state: "ready" } });
  const words = wordsJob ? jobs[wordsJob] : undefined;
  if (words && words !== before[words.id] && words.status !== "running" && words.status !== "done") {
    if (/No speech|No video clip with sound/.test(words.message ?? "")) useIntro.setState({ words: { state: "none" } });
    else useIntro.setState({ words: { state: "failed", message: plainError(words.message ?? ""), downloading: !!words.message?.includes("DOWNLOAD") } });
  }
  const made = Object.values(jobs).find((j) => j.kind === "captions" && j !== before[j.id] && j.status !== "running");
  if (made && useIntro.getState().making && made.status !== "done")
    useIntro.setState({ making: false, chosen: false, words: { state: "failed", message: plainError(made.message ?? ""), downloading: false } });
}

let reading = 0;
/** Reads the captions the words would get for the timeline as it is now. */
async function readCaptions() {
  const { snap } = useEditor.getState();
  if (!snap || !introRunsIn(snap) || useIntro.getState().words.state !== "ready") return;
  const mine = ++reading;
  const list = await api.captionGhosts(snap.sessionEpoch).catch(() => null);
  if (!list || mine !== reading || currentEpoch() !== snap.sessionEpoch) return;
  useIntro.setState(list.length > 0 ? { captions: { epoch: snap.sessionEpoch, list } } : { words: { state: "none" } });
}
useIntro.subscribe((s, prev) => {
  if (s.words !== prev.words && s.words.state === "ready") {
    void readCaptions();
    void api.placeCaptions(currentEpoch()).catch(() => {});
  }
  if (s.captions && !prev.captions && target?.key === "captions") {
    target = null;
    follow();
  }
  if (s.captions && s.captions !== prev.captions && s.chosen && !s.making) void makeCaptions();
});

const LOOK = (preset: CaptionPreset) => ({ style: presetOver(preset.style, CAPTION_STYLES[0].style, 1), animIn: preset.animIn ?? null, animOut: preset.animOut ?? null });

/** The look the captions of the open canvas get in the style, without animations, which a still picture would hide them in. */
export function lookOf(name: string, still = true) {
  const preset = INTRO_STYLES.find((s) => s.name === name) ?? INTRO_STYLES[0];
  const canvas = useEditor.getState().snap?.project.canvas;
  const look = LOOK(preset);
  return { style: scaleStyle(look.style, canvas ? canvasUnit(canvas) : 1), animIn: still ? null : look.animIn, animOut: still ? null : look.animOut };
}

/** Takes the style: the captions are made in it, now or as soon as the words are there. */
export function chooseStyle(preset: CaptionPreset) {
  if (aiLocked() || useIntro.getState().making) return;
  useIntro.setState({ style: preset.name, chosen: true, pointed: null });
  useSpeech.setState({ captionLookFor: currentEpoch() ?? null, captionLook: LOOK(preset) });
  if (useIntro.getState().captions) void makeCaptions();
}

/** How long the drawn captions take to turn into real ones, word by word. */
export const TURN_MS = 720;

async function makeCaptions() {
  const { snap } = useEditor.getState();
  if (!snap || useIntro.getState().making || captionsMade(snap.project)) return;
  const [epoch, began] = [snap.sessionEpoch, performance.now()];
  useIntro.setState({ making: true });
  const ended = (id: string) => new Promise<boolean>((resolve) => {
    const see = () => {
      const job = useEditor.getState().jobs[id];
      if (currentEpoch() === epoch && (!job || job.status === "running")) return false;
      off();
      resolve(job?.status === "done");
      return true;
    };
    const off = useEditor.subscribe(() => void see());
    see();
  });
  const job = await startSpeech(captionLook(null, canvasUnit(snap.project.canvas)));
  const done = !!job && (await ended(job));
  if (done) await new Promise((resolve) => window.setTimeout(resolve, Math.max(0, TURN_MS - (performance.now() - began))));
  if (currentEpoch() === epoch) useIntro.setState({ making: false, ...(done ? {} : { chosen: false }) });
}

/** On to the whole editor without waiting for the words; captions in a style chosen already are made once they are there. */
export function carryOn() {
  const { snap } = useEditor.getState();
  const { chosen, words } = useIntro.getState();
  if (!snap || !introRunsIn(snap)) return;
  const epoch = snap.sessionEpoch;
  finish();
  if (!chosen || words.state !== "working" || !wordsJob) return;
  const id = wordsJob;
  const off = useEditor.subscribe((s) => {
    const job = s.jobs[id];
    if (s.snap?.sessionEpoch !== epoch) return off();
    if (!job || job.status === "running") return;
    off();
    if (job.status === "done" && !captionsMade(s.snap.project)) void startSpeech(captionLook(null, canvasUnit(s.snap.project.canvas)));
  });
}

/** The name of the agent the panel asks: "Claude" for Claude Code. */
export const aiName = () => agentName(useAgent.getState().agent).replace(/^Claude Code$/, "Claude");
