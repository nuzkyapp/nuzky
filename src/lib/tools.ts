import { AudioLines, AudioWaveform, Captions, Clapperboard, Languages, ScanFace, ZoomIn, type LucideIcon } from "lucide-react";
import { api, errorText, plainError } from "./api";
import { useBeats } from "./beats";
import { RHYTHMS } from "./beatText";
import { captionsOf, counted, musicClipOf, zoomedClips } from "./projectStatus";
import { showInspector } from "./dock";
import { openDub } from "./dub";
import { FORMATS, canvasSize, canvasUnit, formatLabel } from "./presets";
import { about } from "./onlineWords";
import { useReframe, reframe, whyNotReframe } from "./reframe";
import { captionLook, cleanupSummary, knownTranscriptView, startSpeech } from "./speech";
import { speechBlocker } from "./transcript";
import { lockWhy, openLibrary, openRecap, undoAction, useEditor, type PanelTab } from "./store";
import type { BeatPlans, JobEvent, OnlineSpeech, Project, RecapInfo, TranscriptView, VisionModels } from "./types";
import { stopFindingZooms, suggestZooms, useZooms } from "./zooms";

export type ToolId = "cleanup" | "captions" | "dub" | "zooms" | "beat" | "reframe" | "recap";

export const withPeriod = (why: string) => (/[.!?…]$/.test(why) ? why : `${why}.`);

const BUSY = "Wait for speech recognition to finish";
const NEEDS_SOUND = "Needs a video with sound";

let waiting = 0;

/**
 * Focuses the control once it shows: a library tab mounts on the next render, the Transcript's buttons only once
 * the transcript arrives. Gives up when another place is asked for or the user moves the focus meanwhile.
 */
function focusWhenShown(selector: string) {
  const mine = ++waiting;
  const from = document.activeElement;
  const until = performance.now() + 3000;
  const look = () => {
    const now = document.activeElement;
    // Losing the focus counts only when the pressed button went with the panel it was in: a click on empty space
    // also leaves the focus on the body.
    if (mine !== waiting || (now !== from && !(now === document.body && !from?.isConnected))) return;
    const target = document.querySelector<HTMLElement>(selector);
    if (target) target.focus();
    else if (performance.now() < until) requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
}

/** Opens the library tab that does the work with the keyboard on `selector`, else on the tab itself. */
export function openPlace(tab: PanelTab, selector = `[data-tab="${tab}"]`) {
  openLibrary(tab);
  focusWhenShown(selector);
}

/** The song on a music track with its file, for Cut to beat. */
export function musicOf(project: Project) {
  const music = musicClipOf(project);
  if (!music) return null;
  const clip = project.tracks.flatMap((t) => t.clips).find((c) => c.id === music.clipId);
  return clip?.content.type === "media" ? { ...music, assetId: clip.content.assetId } : null;
}

/** Selects the song and shows its Beats section in the inspector with the keyboard on the chosen rhythm. */
function revealBeats(clipId: string) {
  showInspector();
  // The section takes the keyboard only when it went nowhere else, and the pressed button stays in Tools.
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  useBeats.setState({ reveal: clipId });
  useEditor.getState().select([clipId]);
}

/** Starts the face model's download; a failure toast says why with Try again. */
export const downloadFaceModel = () => api.startVisionModels(false, "face").catch((e) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) }));

/** Reframes the whole video for 9:16, at the canvas's resolution. */
export function reframeVertical(project: Project) {
  const { width, height } = canvasSize(FORMATS[0], Math.min(project.canvas.width, project.canvas.height));
  return reframe(width, height, { whole: true });
}

/** A line under a tool's description: what it found or did, or why it cannot run. */
export type ToolLine = { text: string; tone: "muted" | "ok" | "warn" | "danger" };
/** Work running for a tool, with Stop when it can be stopped. */
export type ToolJob = { text: string; progress: number; stop: { label: string; run: () => void } | null };
/**
 * The tool's one action. One `anytime` only opens the place that does the work or changes nothing in the video, so it
 * works while the AI edits; the rest wait for it.
 */
export type ToolAction = { label: string; name: string; title: string; why: string | null; run: () => void; anytime?: boolean };
export type ToolState = { line: ToolLine | null; job: ToolJob | null; action: ToolAction | null };

/** What the tools read beyond the project; null where it is not known yet. */
export interface ToolInputs {
  project: Project;
  /** The intro just ended with every long pause cut. */
  pausesGone: boolean;
  jobs: Record<string, JobEvent>;
  view: TranscriptView | null;
  viewError: string | null;
  /** MB recognition still has to download. */
  speechMissingMb: number | null;
  /** What ElevenLabs would charge now, when it recognises speech. */
  online: OnlineSpeech | null;
  zoomsFound: number | null;
  findingZooms: { progress: number } | null;
  beats: { plans: BeatPlans | undefined; error: string | undefined };
  reframe: { job: string | null; done: string | null };
  faceModels: (VisionModels & { downloading: number | null; job: string | null }) | null;
  recap: { info: RecapInfo | null; error: string | null } | null;
}

const muted = (text: string): ToolLine => ({ text, tone: "muted" });
const running = (jobs: Record<string, JobEvent>, test: (j: JobEvent) => boolean) => Object.values(jobs).find((j) => j.status === "running" && test(j));
const speechJob = (jobs: Record<string, JobEvent>) => running(jobs, (j) => j.kind === "transcript" || j.kind === "captions");
const stop = (label: string, id: string) => ({ label, run: () => void api.cancelJob(id) });
const jobOf = (j: JobEvent, text: string, label: string): ToolJob => ({ text: j.phase ?? text, progress: j.progress, stop: stop(label, j.id) });

const onlinePrice = ({ online }: ToolInputs) => (online?.on ? (online.missing.durationUs > 0 ? ` · ElevenLabs, ${about(online.missing.price).toLowerCase()}` : "") : null);

function cleanup(x: ToolInputs): ToolState {
  const blocker = speechBlocker(x.project);
  const review: ToolAction = { label: "Review", name: "Review retakes and pauses", title: "Open Transcript on Remove retakes and pauses", why: null, anytime: true, run: () => openPlace("transcript", "[data-remove-retakes]") };
  const transcribe = (why: string | null, view: TranscriptView | null): ToolAction => ({
    label: "Transcribe",
    name: "Transcribe the timeline",
    title: "Recognise what is said, so retakes and pauses can be found",
    why,
    run: () => void startSpeech(null, view?.untranscribed.length === 0),
  });
  if (blocker) return { line: muted(NEEDS_SOUND), job: null, action: transcribe(blocker, null) };
  const model = running(x.jobs, (j) => j.id === "speech-model:setup");
  if (model) return { line: null, job: jobOf(model, "Downloading the speech model", "Stop downloading the speech model"), action: transcribe("Wait for the speech model to download", x.view) };
  const job = speechJob(x.jobs);
  if (job?.kind === "transcript") return { line: null, job: jobOf(job, "Recognising speech", "Stop recognising speech"), action: transcribe(BUSY, x.view) };
  if (x.pausesGone) return { line: { text: "The long pauses are gone", tone: "ok" }, job: null, action: review };
  if (x.viewError) return { line: { text: x.viewError, tone: "danger" }, job: null, action: review };
  const view = x.view;
  if (!view) return { line: muted("Checking…"), job: null, action: review };
  if (view.unavailable.length > 0) return { line: muted(view.unavailable[0].reason), job: null, action: { label: "Open", name: "Open Transcript", title: "Open Transcript", why: null, anytime: true, run: () => openPlace("transcript") } };
  if (view.untranscribed.length > 0) {
    const download = onlinePrice(x) ?? (x.speechMissingMb ? ` · needs ${x.speechMissingMb}\u00a0MB` : "");
    return { line: muted((view.words.length ? "Partly transcribed" : "Not transcribed") + download), job: null, action: transcribe(job ? BUSY : null, view) };
  }
  if (view.words.length === 0) return { line: muted(`No words recognised${x.online?.on && x.online.again.durationUs > 0 ? ` · ElevenLabs, ${about(x.online.again.price).toLowerCase()}` : ""}`), job: null, action: transcribe(job ? BUSY : null, view) };
  const found = cleanupSummary(view, view.pauses.length);
  return found ? { line: muted(`${found[0].toUpperCase()}${found.slice(1)} found`), job: null, action: review } : { line: { text: "Nothing left to cut", tone: "ok" }, job: null, action: review };
}

function captions(x: ToolInputs): ToolState {
  const made = captionsOf(x.project);
  const job = speechJob(x.jobs);
  if (job?.kind === "captions") return { line: null, job: jobOf(job, "Making captions", "Stop making captions"), action: null };
  if (made.count > 0)
    return {
      line: { text: `Done · ${counted(made.count, "line")}`, tone: "ok" },
      job: null,
      action: { label: "Open", name: "Open captions", title: "Open Captions", why: null, anytime: true, run: () => openPlace("captions") },
    };
  const blocker = speechBlocker(x.project);
  const why = blocker ?? (job ? BUSY : null);
  const unit = canvasUnit(x.project.canvas);
  return {
    line: muted(blocker ? NEEDS_SOUND : `No captions yet${onlinePrice(x) ?? ""}`),
    job: null,
    action: { label: "Generate", name: "Generate captions", title: "Caption the whole video in the style picked in Captions", why, run: () => void startSpeech(captionLook(null, unit), false, null) },
  };
}

function dub(x: ToolInputs): ToolState {
  const job = running(x.jobs, (j) => j.kind === "dub");
  const blocker = speechBlocker(x.project);
  const action: ToolAction = { label: "Choose…", name: "Dub into another language", title: "Choose the language and see the price first", why: blocker, run: () => void openDub() };
  if (job) return { line: null, job: jobOf(job, "Dubbing", "Stop dubbing"), action };
  return { line: muted(blocker ? NEEDS_SOUND : "With your ElevenLabs account"), job: null, action };
}

function zooms(x: ToolInputs): ToolState {
  const zoomed = zoomedClips(x.project);
  // Suggesting again would scale the zoomed pieces once more.
  if (zoomed > 0) return { line: { text: counted(zoomed, "zoomed clip"), tone: "ok" }, job: null, action: null };
  const suggest = (why: string | null): ToolAction => ({
    label: "Suggest",
    name: "Suggest zooms",
    title: "Mark the sentences said with emphasis for a subtle zoom",
    why,
    run: () => void suggestZooms().then((found) => found && openPlace("transcript", "[data-zoom-apply]")),
  });
  if (x.findingZooms)
    return { line: null, job: { text: "Finding moments", progress: x.findingZooms.progress, stop: { label: "Stop finding moments", run: stopFindingZooms } }, action: suggest("Finding moments to zoom on…") };
  if (x.zoomsFound)
    return {
      line: muted(`${counted(x.zoomsFound, "sentence")} marked`),
      job: null,
      action: { label: "Review", name: "Review suggested zooms", title: "Open Transcript on the marked sentences", why: null, anytime: true, run: () => openPlace("transcript", "[data-zoom-apply]") },
    };
  const view = x.view;
  const blocker = speechBlocker(x.project);
  if (blocker) return { line: muted(NEEDS_SOUND), job: null, action: suggest(blocker) };
  if (view && (view.untranscribed.length > 0 || view.words.length === 0))
    return { line: muted("Needs a transcript"), job: null, action: suggest("Transcribe in Clean up speech first") };
  if (speechJob(x.jobs)) return { line: muted("No zooms yet"), job: null, action: suggest(BUSY) };
  return { line: muted("No zooms yet"), job: null, action: suggest(null) };
}

function beat(x: ToolInputs): ToolState {
  const music = musicOf(x.project);
  const cut: Omit<ToolAction, "why" | "run"> = { label: "Run", name: "Cut to beat", title: "Show what each rhythm would cut in the song's Beats section", anytime: true };
  if (!music) return { line: muted("Add a song to a music track"), job: null, action: { ...cut, why: "Add a song to a music track first", run: () => {} } };
  const run = () => revealBeats(music.clipId);
  const job = x.jobs[`beats:${music.assetId}`];
  if (job?.status === "running") {
    const preparing = x.jobs[`audio:${music.assetId}`];
    const progress = job.progress > 0 ? job.progress : (preparing?.status === "running" ? preparing.progress : 0) * 0.95;
    return { line: null, job: { text: "Finding the beat", progress, stop: stop("Stop finding the beat", job.id) }, action: { ...cut, why: null, run } };
  }
  const { plans, error } = x.beats;
  const line: ToolLine = error
    ? { text: error, tone: "danger" }
    : plans?.current
      ? { text: `Done · ${RHYTHMS.find((r) => r.id === plans.current!.rhythm)?.label} · ${plans.bpm} BPM`, tone: "ok" }
      : plans
        ? muted(plans.steady ? `${plans.bpm} BPM` : "No steady beat")
        : muted(job?.status === "cancelled" ? "Stopped before the beat was found" : "Beat not found yet");
  return { line, job: null, action: { ...cut, why: null, run } };
}

function reframeTool(x: ToolInputs): ToolState {
  const models = x.faceModels;
  const run: ToolAction = {
    label: "Run",
    name: "Reframe for vertical",
    title: "Switch to 9:16 and place every clip to follow the face",
    why: whyNotReframe(x.project),
    run: () => void reframeVertical(useEditor.getState().snap?.project ?? x.project),
  };
  if (models?.unavailable) return { line: { text: plainError(models.unavailable), tone: "warn" }, job: null, action: { ...run, why: plainError(models.unavailable) } };
  const job = x.reframe.job ? x.jobs[x.reframe.job] : undefined;
  if (!x.reframe.job && run.why) return { line: muted(run.why), job: null, action: run };
  if (x.reframe.job) return { line: null, job: job ? jobOf(job, "Following the face", "Stop reframing") : { text: "Starting", progress: 0, stop: null }, action: run };
  if (models?.job) {
    const download = x.jobs[models.job];
    return { line: null, job: download ? jobOf(download, "Downloading the face model", "Stop the download") : null, action: { ...run, why: "Wait for the download to finish" } };
  }
  if (models && !models.downloaded)
    return {
      line: muted("Needs the face model"),
      job: null,
      action: { label: "Download", name: "Download the face model", title: `Download the face model Reframe follows (${models.sizeMb} MB)`, why: null, anytime: true, run: () => void downloadFaceModel() },
    };
  if (x.reframe.done) return { line: { text: x.reframe.done, tone: "ok" }, job: null, action: run };
  const { width, height } = x.project.canvas;
  return { line: muted(`Now ${formatLabel(width, height)}`), job: null, action: run };
}

function recap(x: ToolInputs): ToolState {
  const make: ToolAction = { label: "Make", name: "Make a recap", title: "Open Export on Recap", why: null, anytime: true, run: () => openRecap(null) };
  if (!x.project.tracks.some((t) => t.clips.length > 0)) return { line: muted("Nothing cut yet"), job: null, action: { ...make, why: "Cut something first" } };
  if (!x.recap) return { line: muted("Checking…"), job: null, action: { ...make, why: "Checking what was cut" } };
  if (x.recap.error) return { line: { text: x.recap.error, tone: "danger" }, job: null, action: make };
  const cuts = x.recap.info?.cuts ?? 0;
  if (cuts === 0) return { line: muted("Nothing cut yet"), job: null, action: { ...make, why: "Cut something first" } };
  return { line: muted(`${counted(cuts, "change")} to show`), job: null, action: make };
}

export const TOOL_STATE: Record<ToolId, (x: ToolInputs) => ToolState> = { cleanup, captions, dub, zooms, beat, reframe: reframeTool, recap };

/** The inputs as the stores hold them now, for a command that cannot wait for answers. */
function inputsNow(): ToolInputs | null {
  const { snap, jobs } = useEditor.getState();
  if (!snap) return null;
  const view = knownTranscriptView();
  const music = musicOf(snap.project);
  const { found, finding } = useZooms.getState();
  const { job, done } = useReframe.getState();
  const beats = useBeats.getState();
  return {
    project: snap.project,
    pausesGone: false,
    jobs,
    view,
    viewError: null,
    speechMissingMb: null,
    online: null,
    zoomsFound: found && view && found.key === view.key ? found.zooms.length : null,
    findingZooms: finding ? { progress: (finding.job && jobs[finding.job]?.progress) || 0 } : null,
    beats: { plans: music ? beats.plans[music.clipId] : undefined, error: music ? beats.errors[music.clipId] : undefined },
    reframe: { job, done: done && undoAction(done.snap).valid?.() ? done.text : null },
    faceModels: null,
    recap: null,
  };
}

const lockReason = () => lockWhy(useEditor.getState());

function now(id: ToolId) {
  const inputs = inputsNow();
  return inputs ? TOOL_STATE[id](inputs) : null;
}

export interface Tool {
  id: ToolId;
  label: string;
  detail: string;
  icon: LucideIcon;
  /** Why the tool cannot act now, or null. */
  why: () => string | null;
  /** What the tool's button does now. */
  run: () => void;
}

const tool = (id: ToolId, label: string, detail: string, icon: LucideIcon): Tool => ({
  id,
  label,
  detail,
  icon,
  why: () => {
    const state = now(id);
    if (!state) return "Open a project first";
    const action = state.action;
    if (!action) return state.line?.text ?? (state.job ? `${state.job.text}…` : null);
    return action.why ?? (action.anytime ? null : lockReason());
  },
  run: () => now(id)?.action?.run(),
});

/** The one-click tools for the whole video, in the order the Tools panel lists them. */
export const TOOLS: Tool[] = [
  tool("cleanup", "Clean up speech", "Retakes, pauses and filler words.", AudioWaveform),
  tool("captions", "Captions", "Transcribed, in your caption style.", Captions),
  tool("dub", "Dub", "Your voice in another language.", Languages),
  tool("zooms", "Suggest zooms", "Punch in where you make a point.", ZoomIn),
  tool("beat", "Cut to beat", "Cuts land on the beat of the song.", AudioLines),
  tool("reframe", "Reframe for vertical", "Keeps the face in frame at 9:16.", ScanFace),
  tool("recap", "Recap", "What was cut, as a short video.", Clapperboard),
];
