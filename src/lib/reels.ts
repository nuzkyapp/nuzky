import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { anyAgent, send, sendBlocked, useAgent } from "./agent";
import { useDock } from "./dock";
import { openProject, refreshLibrary } from "./library";
import { ENDING_US, FIND_REELS, candidateOf, leftOut, moved, whyNoReels } from "./reelRules";
import { aiLocked, currentEpoch, useEditor, whenIdle, ifEnded } from "./store";
import { startSpeech } from "./speech";
import { stored } from "./stored";
import { speechBlocker } from "./transcript";
import type { JobEvent, MadeReel, Project, ReelCandidate, ReelFinish, ReelFraming, TranscriptWord } from "./types";
import { sameTimeline } from "./timelineViews";

export { REEL_LIMIT_US, candidateOf, moved, offersReels, pictureAspect } from "./reelRules";

const FRAMING_KEY = "nuzky.reelFraming";
const FINISH_KEY = "nuzky.reelFinish";

/** What each reel gets once made, every step unless the user turned it off. */
const storedFinish = (): ReelFinish => ({ clean: true, captions: true, zooms: true, ...stored<Partial<ReelFinish>>(FINISH_KEY) });

interface ReelsState {
  open: boolean;
  /** The candidate in the preview and the trim pane. */
  current: string | null;
  framing: ReelFraming;
  finish: ReelFinish;
  /** The playhead and clip selection from before, given back on close. */
  before: { timeUs: number; selection: string[] } | null;
  /** Bounds asked for and not confirmed yet, so the trim pane shows them in the same frame. */
  trim: { id: string; from: number; to: number } | null;
  /** Find reels sent its message and the agent is answering it. */
  finding: boolean;
  /** Nuzky is finding reels without an AI: the job it is in, first the transcript's when the video has none. */
  here: { step: "transcript" | "reels"; job: string | null } | null;
  /** Why finding them without an AI failed, until another search starts. */
  hereFailed: string | null;
  /** What looked last in this session, so an empty list means it found nothing. */
  searched: "ai" | "here" | null;
  /** The make job this mode started. */
  job: string | null;
  /** Why the last make failed, until another starts. */
  failed: string | null;
  /** The video's words as they play now, read once for the list and the trim pane, and whether some heard file has none yet. */
  transcript: { words: TranscriptWord[] | null; untranscribed: boolean; error: string | null };
}

export const useReels = create<ReelsState>(() => ({
  open: false,
  current: null,
  framing: localStorage.getItem(FRAMING_KEY) === "blur" ? "blur" : "crop",
  finish: storedFinish(),
  before: null,
  trim: null,
  finding: false,
  here: null,
  hereFailed: null,
  searched: null,
  job: null,
  failed: null,
  transcript: { words: null, untranscribed: false, error: null },
}));

/** Best first, the rest in the order they are said. */
export function candidates(project: Project | undefined): ReelCandidate[] {
  return [...(project?.reelCandidates ?? [])].sort((a, b) => b.score - a.score || a.startUs - b.startUs);
}

/** Opens the mode on the best candidate; the playhead and selection come back on close. */
export function openReels() {
  const { snap, playing, timeUs, selection } = useEditor.getState();
  if (!snap) return;
  if (playing) void api.pause();
  const before = useReels.getState().before ?? { timeUs, selection };
  useReels.setState({ open: true, before, failed: null });
  useEditor.getState().select([]);
  showBest(snap.project);
  // Says whether media files of the video are missing.
  void refreshLibrary();
}

/** Shows the best reel not rejected, when the one shown is gone or there was none. */
function showBest(project: Project) {
  const list = candidates(project);
  const best = list.find((c) => c.status !== "rejected") ?? list[0];
  if (best) choose(best.id);
}

export function closeReels() {
  const before = useReels.getState().before;
  if (useEditor.getState().playing) void api.pause();
  useReels.setState({ open: false, before: null, trim: null });
  if (before) {
    useEditor.getState().seek(before.timeUs);
    useEditor.getState().select(before.selection);
  }
}

/** Shows a candidate in the preview, from its start. */
export function choose(id: string) {
  const c = candidateOf(useEditor.getState().snap?.project, id);
  useReels.setState({ current: id, trim: null });
  if (c) useEditor.getState().seek(c.startUs);
}

/** Plays the current reel to its end, from its start when it stopped there. */
export function toggleReelPlay() {
  const { playing, snap, timeUs, seek, togglePlay } = useEditor.getState();
  const c = candidateOf(snap?.project, useReels.getState().current);
  if (!playing && c && timeUs === c.endUs) seek(c.startUs);
  // A reel is judged at the pace it will be watched.
  void (playing ? togglePlay() : api.play());
}

/** The last seconds of the current reel, to hear how it ends. */
export function playEnding() {
  const { playing, snap, seek } = useEditor.getState();
  const c = candidateOf(snap?.project, useReels.getState().current);
  if (!c) return;
  seek(Math.max(c.startUs, c.endUs - ENDING_US));
  if (!playing) void api.play();
}

// Playback stops where the reel ends, once it gets there from inside it.
useEditor.subscribe((s, prev) => {
  if (!useReels.getState().open || !s.playing) return;
  const c = candidateOf(s.snap?.project, useReels.getState().current);
  if (c && prev.timeUs < c.endUs && s.timeUs >= c.endUs) {
    void api.pause();
    useEditor.getState().seek(c.endUs);
  }
});

// The agent's first reels show at once, and so does another one when the reel shown goes.
useEditor.subscribe((s) => {
  const { open, current } = useReels.getState();
  if (open && s.snap && !candidateOf(s.snap.project, current)) showBest(s.snap.project);
});

// The reels are of the timeline they were found on, and so is a search without an AI; its transcript goes on, as every
// timeline shows it.
useEditor.subscribe((s, prev) => {
  if (!prev.snap || !s.snap || sameTimeline(s.snap, prev.snap)) return;
  const { here } = useReels.getState();
  if (here?.step === "reels" && here.job) void api.cancelJob(here.job);
  useReels.setState({ open: false, before: null, trim: null, current: null, here: null, hereFailed: null, searched: null });
});

// Another project opened: its editor starts on the video, and reels still being made could not be marked made.
useEditor.subscribe((s, prev) => {
  if (!prev.snap || !s.snap || s.snap.sessionEpoch === prev.snap.sessionEpoch) return;
  const { job } = useReels.getState();
  if (job) void api.cancelJob(job);
  useReels.setState({ open: false, before: null, trim: null, current: null, here: null, hereFailed: null, searched: null, failed: null, job: null });
});

/** Changes one candidate as one undo step, built on the latest project; a made one stays as it is. */
function update(id: string, change: (c: ReelCandidate) => ReelCandidate, coalesce?: string) {
  return useEditor.getState().edit((project) => {
    const c = candidateOf(project, id);
    return c && c.status !== "made" ? { type: "updateReelCandidate", candidate: change(c) } : null;
  }, coalesce);
}

export const setPicked = (id: string, picked: boolean) => update(id, (c) => ({ ...c, status: picked ? "picked" : "proposed" }));
export const setRejected = (id: string, rejected: boolean) => update(id, (c) => ({ ...c, status: rejected ? "rejected" : "proposed" }));

/** Checks every proposed candidate as one undo step. */
export function pickAll() {
  return useEditor.getState().edit((project) => {
    const open = (project.reelCandidates ?? []).filter((c) => c.status === "proposed");
    return open.map((c) => ({ type: "updateReelCandidate", candidate: { ...c, status: "picked" } }));
  });
}

let boundsAsked = 0;
/** The trim being measured, which Make waits for. */
let measuring: Promise<void> = Promise.resolve();

/**
 * Moves the reel to start at word `from` and end at word `to`. The engine measures how long it is once cut; a burst
 * of keys is one undo step.
 */
export function setBounds(id: string, from: number, to: number) {
  if (aiLocked()) return;
  measuring = measure(id, from, to, currentEpoch());
}

async function measure(id: string, from: number, to: number, epoch: string | undefined) {
  const asked = ++boundsAsked;
  useReels.setState({ trim: { id, from, to } });
  let bounds: ReelCandidate;
  try {
    bounds = await api.reelBounds(id, from, to);
  } catch (e) {
    if (asked === boundsAsked) useReels.setState({ trim: null });
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
    return;
  }
  // A newer change is on its way and measures again; another project has other words.
  if (asked !== boundsAsked || currentEpoch() !== epoch) return;
  const { from: f, to: t, startUs, endUs, hook, durationUs } = bounds;
  await update(id, (c) => ({ ...c, from: f, to: t, startUs, endUs, hook, durationUs }), `reel-bounds:${id}`);
  if (asked === boundsAsked) useReels.setState({ trim: null });
}

/** Why Find reels cannot ask the AI panel's agent now, or null. */
export function findBlocked(): string | null {
  if (useAgent.getState().agents && !anyAgent()) return "Sign in with ChatGPT first, or install Claude Code or Codex";
  if (useReels.getState().here) return "Wait until Nuzky finishes looking, or stop it";
  return sendBlocked(false);
}

/** Why Nuzky cannot look for reels without an AI now, or null. */
export function findHereBlocked(): string | null {
  const { finding, here, job, transcript } = useReels.getState();
  const { snap, jobs } = useEditor.getState();
  if (here) return "Nuzky is already looking";
  if (finding) return "Wait until your AI finishes looking";
  // Reels found meanwhile would change the project under the ones being made.
  if (job) return "Wait until the reels are made";
  const silent = snap && speechBlocker(snap.project);
  if (silent) return silent;
  if (!transcript.words) return transcript.error ?? "Wait until the transcript is read";
  if (Object.values(jobs).some((j) => (j.kind === "transcript" || j.kind === "captions") && j.status === "running")) return "Wait for speech recognition to finish";
  return null;
}

/** Finds reels on this computer from the words and sound, transcribing the video first when it has no transcript. */
export async function findHere() {
  if (aiLocked() || findHereBlocked()) return;
  const step = useReels.getState().transcript.untranscribed ? "transcript" : "reels";
  await runHere(step);
}

async function runHere(step: "transcript" | "reels") {
  const mine = { step, job: null };
  useReels.setState({ here: mine, hereFailed: null, failed: null });
  const epoch = currentEpoch();
  await whenIdle();
  if (useReels.getState().here !== mine) return;
  let job: string | null;
  try {
    job = step === "transcript" ? await startSpeech(null) : await api.startFindReels(epoch);
  } catch (e) {
    if (useReels.getState().here === mine) useReels.setState({ here: null, hereFailed: hereError(errorText(e)) });
    return;
  }
  // Stopped, or another project opened, before the job had its id.
  if (useReels.getState().here !== mine) return void (job && api.cancelJob(job));
  useReels.setState({ here: job ? { step, job } : null });
  if (job) ifEnded(job, onFindHereJob);
}

export function stopFindingHere() {
  const { here } = useReels.getState();
  useReels.setState({ here: null });
  if (here?.job) void api.cancelJob(here.job);
}

export function onFindHereJob(job: JobEvent) {
  const { here } = useReels.getState();
  if (!here || job.id !== here.job || job.status === "running") return;
  if (here.step === "transcript") {
    if (job.status === "done") return void runHere("reels");
    // A model that is poor in the language has a toast of its own, which offers a better one.
    const why = job.status === "failed" && !job.message?.includes("MODEL_WEAK") ? `Couldn't look for reels, as the video has no transcript: ${plainError(job.message ?? "")}` : null;
    useReels.setState({ here: null, hereFailed: why });
    return;
  }
  useReels.setState({ here: null });
  if (job.status === "failed") useReels.setState({ hereFailed: hereError(job.message ?? "") });
  if (job.status !== "done") return;
  useReels.setState({ searched: "here" });
  if (job.output === "0" && candidates(useEditor.getState().snap?.project).length > 0)
    useEditor.getState().toast({ kind: "info", text: "Nuzky found no moment that stands on its own, so the reels stay as they were." });
}

function hereError(text: string): string {
  if (text.includes("SPEECH_CHANGED")) return "The video changed while Nuzky was looking for reels. Find them again.";
  if (text.includes("RUN_ACTIVE")) return "The AI started editing, so the reels found were not kept. Try again when it's done.";
  if (text.includes("MEDIA_MISSING")) return "A media file of this video is missing. Put it back, then find reels again.";
  if (text.includes("TRANSCRIPT_MISSING")) return "Part of this video has no transcript. The Transcript tab says why.";
  return `Couldn't find reels: ${plainError(text)}`;
}

/** Asks the AI panel's agent for reels; they show up in the list as it proposes them. */
export function findReels() {
  if (aiLocked()) return;
  // Make a thumbnail waiting in the field would turn the message into a thumbnail request.
  useAgent.setState({ thumbnail: false });
  if (findBlocked()) return;
  useDock.setState({ open: true });
  useReels.setState({ finding: true, hereFailed: null });
  void send(FIND_REELS, "project", undefined, { type: "reels" });
}

// Finding ends with the agent's answer; an empty list from then on means nothing was found.
useAgent.subscribe((s, prev) => {
  if (prev.status !== "idle" && s.status === "idle" && useReels.getState().finding) useReels.setState({ finding: false, searched: "ai" });
});

export function setFraming(framing: ReelFraming) {
  localStorage.setItem(FRAMING_KEY, framing);
  useReels.setState({ framing });
}

export function setFinish(finish: ReelFinish) {
  localStorage.setItem(FINISH_KEY, JSON.stringify(finish));
  useReels.setState({ finish });
}

/** Makes a project of each checked candidate as a job with progress and Stop. */
export async function makeReels() {
  const { snap } = useEditor.getState();
  const { words } = useReels.getState().transcript;
  const ids = (snap?.project.reelCandidates ?? []).filter((c) => c.status === "picked" && !moved(c, words)).map((c) => c.id);
  if (ids.length === 0 || aiLocked() || useReels.getState().job || useReels.getState().here) return;
  const epoch = currentEpoch();
  // Picks and trims made just before are part of what is made, also one made while waiting.
  let waited: Promise<void>;
  do {
    waited = measuring;
    await waited;
  } while (waited !== measuring);
  await whenIdle();
  // Another project opened meanwhile; its reels were not asked for.
  if (currentEpoch() !== epoch) return;
  useReels.setState({ failed: null });
  try {
    const { framing, finish } = useReels.getState();
    const id = await api.startMakeReels(ids, framing, finish, epoch);
    useReels.setState({ job: id });
    ifEnded(id, onReelsJob);
  } catch (e) {
    useReels.setState({ failed: makeError(errorText(e)) });
  }
}

/** What went wrong in words that say what to do next. */
function makeError(text: string): string {
  const known = whyNoReels(text);
  if (known) return known;
  if (text.includes("os error")) return "Couldn't save the reels beside the long video. Free some space, or check that its folder can be written to.";
  return `Couldn't make the reels: ${plainError(text)}`;
}

export function onReelsJob(job: JobEvent) {
  if (job.id !== useReels.getState().job || job.status === "running") return;
  useReels.setState({ job: null, failed: job.status === "failed" ? makeError(job.message ?? "") : null });
  if (job.status !== "done") return;
  const { reels, unlisted } = JSON.parse(job.output ?? "{}") as { reels: MadeReel[]; unlisted: string | null };
  const made = reels.length === 1 ? "Made 1 reel" : `Made ${reels.length} reels`;
  const skipped = leftOut(reels);
  const left = skipped.length ? ` Left out: ${skipped.join("; ")}.` : "";
  if (unlisted)
    useEditor.getState().toast({ kind: "warning", text: `${made} beside the long video, but your projects list could not be updated (${unlisted}). Open them with Open file… on the home screen.${left}` });
  else useEditor.getState().toast(left ? { kind: "warning", text: `${made}.${left}` } : { kind: "success", text: made });
}

/**
 * Opens a made reel's project, with the Export dialog on Reels & TikTok when `exporting`. The mode closes once it is
 * open; a toast leads back to the long video's reels.
 */
export function openReel(c: ReelCandidate, exporting: boolean) {
  const source = useEditor.getState().snap;
  if (!c.projectPath || !source) return;
  const back = { path: source.path, name: source.project.name };
  openProject({ path: c.projectPath, name: c.title }, undefined, () => {
    if (exporting) useEditor.setState({ exportOpen: true, exportPreset: "reels" });
    useEditor.getState().toast({ kind: "info", text: `Opened the reel “${c.title}”`, action: { label: "Back to reels", run: () => openProject(back, undefined, openReels) } });
  });
}

/** Opens the mode on a project just made of a long video, with the keyboard on Find reels. */
export function openReelsToFind() {
  openReels();
  window.setTimeout(() => document.querySelector<HTMLElement>("[data-find-reels]")?.focus(), 0);
}
