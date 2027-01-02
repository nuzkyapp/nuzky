import { useEffect, useState } from "react";
import { showInFolder } from "./folder";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { rememberLanguage } from "./chosenLanguages";
import { copyText } from "./clipboard";
import { askExportPath } from "./exportFolder";
import { aiLocked, currentEpoch, enqueue, findClip, undoAction, useEditor, whenIdle } from "./store";
import { wordsShown } from "./keywords";
import { CAPTION_STYLES, canvasUnit, scaleStyle } from "./presets";
import { isSpeechCaptionTrack } from "./project";
import { openTimelineOf } from "./timelineViews";
import { loadNames, rememberName, useNames } from "./names";
import { AUTO, DEFAULT_CUT_LEVEL, PAUSE_SPEEDS, SPEECH_MODEL_IDS, SPOKEN_LANGUAGES, nameToSave, sameView, weakModels } from "./transcript";
import { ELEVENLABS } from "./onlineWords";
import { formatDuration } from "./time";
import type { CaptionLook } from "./textStyle";
import type { Clip, CutLevelSource, HeardWord, HeardWords, Project, TakeChosen, TranscriptCut, TranscriptView, WordsCorrected } from "./types";

const LANGUAGE_KEY = "nuzky.speechLanguage";

const languagePicked = () => {
  const saved = localStorage.getItem(LANGUAGE_KEY);
  return saved === AUTO ? AUTO : SPOKEN_LANGUAGES.find((l) => l.code === saved)?.code;
};

/** Agents recognise speech in the language picked too, so Nuzky's data folder has it as well. */
export function shareLanguage() {
  const language = languagePicked();
  if (language) saved = saved.then(() => api.pickSpeechLanguage(language)).catch(() => {});
}

/** Picks the spoken language for Captions and Transcript and remembers it for next time. */
export function setSpeechLanguage(language: string) {
  localStorage.setItem(LANGUAGE_KEY, language);
  if (language !== AUTO) rememberLanguage(language);
  shareLanguage();
  useSpeech.setState({ language });
  void followModel();
}

/** Where versions before 23 Dec 2026 kept the pick, which now stays in Nuzky's data folder for agents too. */
const OLD_MODEL_KEY = "nuzky.speechModel";

/** Picks so far and the last one being saved: a model read before or during a pick is older than it. */
let picks = 0;
let saved: Promise<void> = Promise.resolve();
/** The last pick could not be saved, so it holds only until Nuzky closes. */
let unsaved = false;

/** Picks the model for Captions, Transcript and agents and remembers it; the one Nuzky would use lets it choose again. */
export async function setSpeechModel(model: string) {
  picks += 1;
  useSpeech.setState({ model });
  const { language } = useSpeech.getState();
  // After the pick before it, so the last one stays.
  saved = saved.then(() => api.pickSpeechModel(model, language)).then(
    () => void (unsaved = false),
    (e) => {
      unsaved = true;
      useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
    },
  );
  await saved;
}

async function moveOldPick(language: string) {
  const old = localStorage.getItem(OLD_MODEL_KEY);
  if (old === null) return;
  if (SPEECH_MODEL_IDS.includes(old)) await api.pickSpeechModel(old, language);
  localStorage.removeItem(OLD_MODEL_KEY);
}

/** Captions, Transcript and the AI's question to download a model use the one picked, else the one Nuzky chooses. */
export async function followModel() {
  const { language } = useSpeech.getState();
  const at = picks;
  await saved;
  if (unsaved) return;
  await moveOldPick(language).catch(() => {});
  const setup = await api.speechSetup(language).catch(() => null);
  if (setup && at === picks && useSpeech.getState().language === language) useSpeech.setState({ model: setup.picked ?? setup.automatic, slow: !setup.gpu || setup.smallCard });
}

interface SpeechState {
  /** Shared by Captions and Transcript, so both use the same recognition. */
  model: string;
  language: string;
  /** This computer has no graphics card strong enough for the most accurate model, which then takes longer. */
  slow: boolean;
  /** 1 to 3 words per caption, `PHRASE_WORDS` for whole phrases, or 0 for what suits the video. */
  captionWords: number;
  /** The most lines new captions wrap into, 0 for what suits the video; null keeps the look's. */
  captionLines: number | null;
  /** Look of new captions while none are on the timeline, font included. */
  captionLook: CaptionLook;
  /** The project a style was picked in, over the look its template gave it. */
  captionLookFor: string | null;
  /** The step of the slider from Natural (1) to Aggressive (5) the transcript's pauses and cuts follow; null until read. */
  cutLevel: number | null;
  cutLevelSource: CutLevelSource | null;
  /** Counts changes to the stored transcripts and prepared sound, so the transcript is fetched again. */
  stored: number;
  /** Generate captions the whole video although clips are selected, until the user selects others. */
  captionsWhole: boolean;
  /** Cut words stay in the transcript, struck through. */
  showCuts: boolean;
  /** Remove pauses and Remove retakes and pauses play pauses this many times faster instead of cutting them; null cuts. */
  pauseSpeed: number | null;
}

const SHOW_CUTS_KEY = "nuzky.showCuts";
const PAUSE_SPEED_KEY = "nuzky.pauseSpeed";
/** Cuts pauses (null) or speeds them up, for every project. */
export function setPauseSpeed(speed: number | null) {
  localStorage.setItem(PAUSE_SPEED_KEY, speed === null ? "cut" : String(speed));
  useSpeech.setState({ pauseSpeed: speed });
}

function initialPauseSpeed(): number | null {
  const saved = Number(localStorage.getItem(PAUSE_SPEED_KEY));
  return PAUSE_SPEEDS.includes(saved) ? saved : null;
}

/** Shows or hides the cut words in the transcript and remembers it for next time. */
export function setShowCuts(show: boolean) {
  localStorage.setItem(SHOW_CUTS_KEY, show ? "1" : "0");
  useSpeech.setState({ showCuts: show });
}

export const useSpeech = create<SpeechState>(() => ({
  model: "large-v3-turbo-q5_0",
  // Until the user picks one, each video is recognised in the language heard in it.
  language: languagePicked() ?? AUTO,
  slow: false,
  captionWords: 0,
  captionLines: null,
  captionLook: { style: { ...CAPTION_STYLES[0].style, fontFamily: null }, animIn: CAPTION_STYLES[0].animIn ?? null, animOut: CAPTION_STYLES[0].animOut ?? null },
  captionLookFor: null,
  cutLevel: null,
  cutLevelSource: null,
  stored: 0,
  captionsWhole: false,
  showCuts: localStorage.getItem(SHOW_CUTS_KEY) !== "0",
  pauseSpeed: initialPauseSpeed(),
}));

useEditor.subscribe((s, before) => {
  if (s.snap !== before.snap) {
    // Nobody picked a clip that was just added, nor the first piece of one cut up.
    const added = s.selection.join(" ") !== before.selection.join(" ");
    if (s.selection.length > 0 && (added || cutUp(before.snap?.project, s.snap?.project, s.selection))) useSpeech.setState({ captionsWhole: true });
    return;
  }
  if (s.selection.join(" ") !== before.selection.join(" ") && useSpeech.getState().captionsWhole) useSpeech.setState({ captionsWhole: false });
});

/** Whether one of the clips `ids` is only a piece of itself now, the rest of it beside it. */
function cutUp(was: Project | undefined, now: Project | undefined, ids: string[]): boolean {
  if (!was || !now) return false;
  return ids.some((id) => {
    const [whole, piece] = [findClip(was, id), findClip(now, id)];
    return !!whole && !!piece && piece.clip.durationUs < whole.clip.durationUs && piece.track.clips.length > whole.track.clips.length;
  });
}

/** The words the running recognition has found so far, in timeline order, until the transcript itself is there. */
export const useHeard = create<{ epoch: string | null; timelineId: string | null; words: HeardWord[] }>(() => ({ epoch: null, timelineId: null, words: [] }));

export const forgetHeard = () => useHeard.setState({ epoch: null, timelineId: null, words: [] });

export function onSpeechHeard({ sessionEpoch, timelineId, words }: HeardWords) {
  if (sessionEpoch !== currentEpoch()) return;
  useHeard.setState((s) => {
    const before = s.epoch === sessionEpoch && s.timelineId === timelineId ? s.words : [];
    // The next file may play before this one, and one file in several places.
    return { epoch: sessionEpoch, timelineId, words: [...before, ...words].sort((a, b) => a.startUs - b.startUs) };
  });
}

/** Moves of the slider so far and those still being saved: a step read before or during a move is older than it. */
let moves = 0;
let saving = 0;

/** Reads the slider's step in the open project: the creator's choice, else the one the style is closest to, else the middle. */
export async function loadCutLevel() {
  const at = moves;
  const epoch = currentEpoch();
  const level = await api.cutLevel().catch(() => null);
  if (at !== moves || saving > 0 || epoch !== currentEpoch()) return;
  if (level) useSpeech.setState({ cutLevel: level.level, cutLevelSource: level.source });
  else if (useSpeech.getState().cutLevel === null) useSpeech.setState({ cutLevel: DEFAULT_CUT_LEVEL, cutLevelSource: "default" });
}

// A project of a team has a step of its own.
useEditor.subscribe((s, before) => {
  const of = (snap: typeof s.snap) => `${snap?.sessionEpoch} ${snap?.project.team?.id ?? ""}`;
  if (s.snap !== before.snap && of(s.snap) !== of(before.snap)) void loadCutLevel();
});

/** Moves the slider and keeps the step for every personal project, or in one of a team for it alone. */
export async function setCutLevel(level: number) {
  const { cutLevel, cutLevelSource } = useSpeech.getState();
  if (level === cutLevel && cutLevelSource === "chosen") return;
  useSpeech.setState({ cutLevel: level, cutLevelSource: "chosen" });
  const epoch = currentEpoch();
  moves++;
  saving++;
  try {
    await api.setCutLevel(level, epoch);
  } catch (e) {
    if (epoch !== currentEpoch()) return;
    useSpeech.setState({ cutLevelSource });
    useEditor.getState().toast({ kind: "error", text: `Couldn't keep how tight cuts are for next time: ${plainError(errorText(e))}` });
  } finally {
    saving--;
    if (epoch !== currentEpoch()) void loadCutLevel();
  }
}

type Answer = { view: TranscriptView | null; error: string | null };
type ViewRequest = { at: string; epoch: string | undefined; level: number; speed: number | null; shows: Set<(answer: Answer) => void> };
let running: ViewRequest | null = null;
let waiting: ViewRequest | null = null;

let known: { epoch: string | undefined; view: TranscriptView } | null = null;

/** The timeline's speech as last fetched for the open project, or null before it arrives. */
export const knownTranscriptView = () => (known && known.epoch === currentEpoch() ? known.view : null);

function run(request: ViewRequest) {
  running = request;
  const finish = (answer: Answer) => {
    if (answer.view) known = { epoch: request.epoch, view: answer.view };
    if (request.epoch === currentEpoch()) for (const show of request.shows) show(answer);
    if (running !== request) return;
    running = null;
    const latest = waiting;
    waiting = null;
    if (latest && latest.epoch === currentEpoch()) run(latest);
  };
  api.transcriptView(request.level, request.speed).then(
    (view) => finish({ view, error: null }),
    (e) => finish({ view: null, error: plainError(errorText(e)) }),
  );
}

function requestView(wanted: Omit<ViewRequest, "shows">, show: (answer: Answer) => void) {
  const shared = [running, waiting].find((r) => r?.at === wanted.at);
  const request = shared ?? { ...wanted, shows: new Set() };
  request.shows.add(show);
  if (!shared) {
    if (running?.epoch === request.epoch) waiting = request;
    else run(request);
  }
  return () => {
    request.shows.delete(show);
    if (waiting === request && request.shows.size === 0) waiting = null;
  };
}

/**
 * The timeline's speech as it is now, fetched again after every edit, recognition or move of the
 * slider. An edit that leaves speech alone keeps the same view, so the selection survives it.
 */
export function useTranscriptView(): { view: TranscriptView | null; error: string | null } {
  const revision = useEditor((s) => s.snap?.revision);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const level = useSpeech((s) => s.cutLevel);
  const speed = useSpeech((s) => s.pauseSpeed);
  const stored = useSpeech((s) => s.stored);
  const missing = useEditor((s) => s.snap?.missing.join("\n"));
  const [state, setState] = useState<{ epoch?: string; view: TranscriptView | null; error: string | null }>({ view: null, error: null });
  useEffect(() => {
    if (level === null) return;
    const at = `${epoch} ${revision} ${level} ${speed} ${stored} ${missing}`;
    return requestView({ at, epoch, level, speed }, ({ view, error }) =>
      setState((s) => ({ epoch, view: s.epoch === epoch && s.view && view && sameView(s.view, view) ? s.view : view, error })),
    );
  }, [revision, epoch, level, speed, stored, missing]);
  // Another project's transcript never shows, not even until the new one arrives.
  return state.epoch === epoch ? state : { view: null, error: null };
}

/** The look Generate gives: that of the captions on the timeline, or the one waiting, made for 1080p like a preset. */
export function captionLook(onTimeline: CaptionLook | null, unit: number): CaptionLook {
  const { captionLook: chosen, captionLookFor, captionLines } = useSpeech.getState();
  // A project made from a template waits with the captions of the template until a style is picked.
  const { snap } = useEditor.getState();
  const ofTemplate = captionLookFor === (snap?.sessionEpoch ?? null) ? null : snap?.project.captionLook;
  const pending = ofTemplate ? { style: scaleStyle(ofTemplate.style, 1 / unit), animIn: ofTemplate.animIn ?? null, animOut: ofTemplate.animOut ?? null } : chosen;
  const look = onTimeline ?? { ...pending, style: scaleStyle(pending.style, unit) };
  return { ...look, style: { ...look.style, maxLines: (captionLines ?? look.style.maxLines) || null } };
}

const count = (n: number, what: string) => (n > 0 ? `${n} ${what}${n === 1 ? "" : "s"}` : null);

/**
 * What Remove retakes and pauses cuts, "2 retakes, 3 filler words, 1 hesitation and pauses over 0.5 s", or null when
 * nothing; `pauses` counts the pauses over the view's pause length.
 */
export function cleanupSummary(view: TranscriptView, pauses: number): string | null {
  const parts = [
    count(view.retakes, "retake"),
    count(view.fillers, "filler word"),
    count(view.hesitations.length, "hesitation"),
    pauses > 0 ? `pauses over ${formatDuration(view.tightness.pauseUs)}` : null,
  ].filter((p) => p !== null);
  return parts.length ? parts.slice(0, -1).join(", ") + (parts.length > 1 ? " and " : "") + parts[parts.length - 1] : null;
}

/**
 * How many MB recognition still has to download for the model and language picked, or null while unknown; asked again
 * when a download or recognition ends.
 */
export function useSpeechSetupMissing(): number | null {
  const model = useSpeech((s) => s.model);
  const language = useSpeech((s) => s.language);
  const ended = useEditor((s) => Object.values(s.jobs).filter((j) => (j.kind === "speech-model" || j.kind === "transcript" || j.kind === "captions") && j.status !== "running").length);
  const [missing, setMissing] = useState<{ at: string; mb: number } | null>(null);
  const at = `${model} ${language}`;
  useEffect(() => {
    let live = true;
    api.speechSetup(language).then(
      (s) => live && setMissing({ at, mb: (s.models.find((m) => m.id === model)?.missingMb ?? 0) + s.voiceDetectorMissingMb + s.wordTimingMissingMb }),
      () => live && setMissing(null),
    );
    return () => {
      live = false;
    };
  }, [at, model, language, ended]);
  return missing?.at === at ? missing.mb : null;
}

/** What each transcript or captions job was asked for and in which project, so Try again repeats that job there. */
const asked = new Map<string, { captions: CaptionLook | null; refresh: boolean; clipIds: string[] | null; anyModel: boolean; localOnly: boolean; epoch: string | undefined; timeline: string | undefined; online: boolean }>();

/** Words per caption for whole phrases. */
export const PHRASE_WORDS = 12;

/** The most words Generate puts in a caption for Words per caption `words`; null for what suits the video. */
export const maxCaptionWords = (words: number) => words || null;

/**
 * Starts recognition for the transcript or for captions in `captions`, only over `clipIds` when given, of every heard file
 * with `refresh`, by ElevenLabs when the user has it do so, which `localOnly` refuses. `anyModel` goes on with a model that writes nonsense in the language heard. Resolves to the job,
 * or null when it did not start, which a toast explains.
 */
export async function startSpeech(captions: CaptionLook | null, refresh = false, clipIds: string[] | null = null, anyModel = false, localOnly = false): Promise<string | null> {
  // Captions change the project; a transcript only reads it.
  if (captions && aiLocked()) return null;
  // Taken before waiting, so a project opened meanwhile refuses the request instead of running it.
  const epoch = currentEpoch();
  const timeline = shownTimeline();
  await followModel();
  const { model: here, language, captionWords } = useSpeech.getState();
  // The backend transcribes the project as it is when the job starts; wait for queued edits.
  await whenIdle();
  forgetHeard();
  try {
    const online = (await api.onlineSpeech(here, language, clipIds)).on;
    if (localOnly && online) {
      useEditor.getState().toast({ kind: "info", text: "ElevenLabs transcribes now and charges for it. Transcript shows the price." });
      return null;
    }
    const model = online ? ELEVENLABS : here;
    const job = captions
      ? await api.startCaptions(model, language, captions, maxCaptionWords(captionWords), clipIds, refresh, anyModel, epoch)
      : await api.startTranscript(model, language, refresh, anyModel, epoch);
    asked.set(job, { captions, refresh, clipIds, anyModel, localOnly, epoch, timeline, online });
    return job;
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: errorText(e) });
    return null;
  }
}

/** Whether `job` can run again: its project is still open. A job whose start has not answered yet counts as open. */
export const canRetrySpeech = (job: string) => (asked.get(job)?.epoch ?? currentEpoch()) === currentEpoch();

/** Starts a failed transcript or captions job again as it was asked for, in the same project. */
export function retrySpeech(job: string, anyModel = false) {
  const request = asked.get(job);
  if (request && canRetrySpeech(job)) void startSpeech(request.captions, request.refresh, request.clipIds, anyModel || request.anyModel, request.localOnly);
}

const shownTimeline = () => openTimelineOf(useEditor.getState().snap)?.id;

/** Whether the project and the timeline open now still are, asked later. */
export function whileHere() {
  const [epoch, timeline] = [currentEpoch(), shownTimeline()];
  return () => currentEpoch() === epoch && shownTimeline() === timeline;
}

const speechCaptions = (project: Project) => project.tracks.filter(isSpeechCaptionTrack).flatMap((t) => t.clips);
const within = (c: Clip, startUs: number, endUs: number) => c.startUs < endUs && startUs < c.startUs + c.durationUs;

/** Whether every clip that is heard has captions, on one track that may change, so that they can be made again with the transcript `view`. */
export function captionsCover(project: Project, view: TranscriptView): boolean {
  const tracks = project.tracks.filter((t) => isSpeechCaptionTrack(t) && t.clips.length > 0);
  if (tracks.length !== 1 || tracks[0].locked || view.untranscribed.length > 0) return false;
  const heard = project.tracks.flatMap((t) => t.clips).filter((c) => c.content.type === "media" && view.words.some((w) => within(c, w.startUs, w.endUs)));
  return heard.every((c) => tracks[0].clips.some((o) => within(c, o.startUs, o.startUs + o.durationUs)));
}

const unspaced = (text: string) => text.replace(/\s+/g, "");

/** Whether `caption` reads as whole words of `view` from the moment it starts with, but for a capital it may open with. */
function readsAsSaid({ startUs, content }: Clip, view: TranscriptView): boolean {
  if (content.type !== "text" || !content.words || !wordsShown(content.text, content.words)) return false;
  const from = startUs + content.words[0].startUs;
  const off = (at: number) => Math.abs(view.words[at].startUs - from);
  const first = view.words.reduce((best, _, at) => (off(at) < off(best) ? at : best), 0);
  const text = unspaced(content.text);
  let said = "";
  for (let at = first; at < view.words.length && said.length < text.length; at++) said += unspaced(view.words[at].text);
  const [a, b] = [[...text], [...said]];
  return a.slice(1).join("") === b.slice(1).join("") && a[0]?.toLowerCase() === b[0]?.toLowerCase();
}

/** Whether making the captions again, only those over `clipIds` when given, may take back text changed by hand: theirs, or words corrected in the transcript. */
function changedByHand(project: Project, view: TranscriptView, clipIds: string[] | null): boolean {
  const over = clipIds && project.tracks.flatMap((t) => t.clips).filter((c) => clipIds.includes(c.id));
  const made = (startUs: number, endUs: number) => !over || over.some((c) => within(c, startUs, endUs));
  return (
    view.words.some((w) => w.original !== undefined && made(w.startUs, w.endUs)) ||
    speechCaptions(project).some((c) => made(c.startUs, c.startUs + c.durationUs) && !readsAsSaid(c, view))
  );
}

/** The look the captions on the timeline have now: the selected one's, else the first one's. */
function lookNow(project: Project): CaptionLook | null {
  const captions = speechCaptions(project);
  const { selection } = useEditor.getState();
  const clip = captions.find((c) => selection.includes(c.id)) ?? captions[0];
  if (clip?.content.type !== "text") return null;
  return captionLook({ style: clip.content.style, animIn: clip.animIn ?? null, animOut: clip.animOut ?? null }, canvasUnit(project.canvas));
}

let deciding = false;
let question = 0;

/**
 * Recognises every file again in the language chosen now and makes the captions again with it: those over `clipIds` in
 * their look, `captions` when there are none, and without `captions` those there when they cover everything heard. Asks
 * first when that may take back text changed by hand. `localOnly` never lets ElevenLabs charge for it.
 */
export async function transcribeAgain(captions: CaptionLook | null, clipIds: string[] | null, localOnly: boolean, anyModel = false) {
  if (deciding) return;
  deciding = true;
  const here = whileHere();
  const { toast, dismissToast } = useEditor.getState();
  dismissToast(question);
  try {
    const view = await api.transcriptView(useSpeech.getState().cutLevel ?? DEFAULT_CUT_LEVEL).catch(() => null);
    const project = useEditor.getState().snap?.project;
    if (!project || !here()) return;
    const remake = !!captions || (!!view && captionsCover(project, view));
    const again = () => {
      const now = useEditor.getState().snap?.project;
      return startSpeech(remake && now ? (lookNow(now) ?? captions) : null, true, clipIds, anyModel, localOnly);
    };
    if (!remake || (view && !changedByHand(project, view, clipIds))) return void (await again());
    toast({
      kind: "warning",
      text: "Text you changed by hand may go back to what was said.",
      action: { label: "Transcribe again", run: () => void again(), valid: () => here() && !useEditor.getState().aiRun },
    });
    question = useEditor.getState().toasts.at(-1)?.id ?? 0;
  } finally {
    deciding = false;
  }
}

/** Whether the toast of `job` can offer to transcribe again for free: it was not recognised by ElevenLabs, and its timeline is open. */
export function canTranscribeAgain(job: string): boolean {
  const request = asked.get(job);
  // A job over stored transcripts can end before its start has answered.
  return !request || (request.epoch === currentEpoch() && request.timeline === shownTimeline() && !request.online);
}

/** `transcribeAgain` for what `job` was asked for, never by ElevenLabs. */
export function transcribeJobAgain(job: string) {
  const request = asked.get(job);
  void transcribeAgain(request?.captions ?? null, request?.clipIds ?? null, true, request?.anyModel);
}

/**
 * Offers the better model after a job stopped because the one used writes nonsense in the language heard, which `message`
 * names both of, or going on with the one used. False when the job failed for another reason.
 */
export async function offerBetterModel(job: string, message: string): Promise<boolean> {
  const [used, better] = weakModels(message);
  if (!better) return false;
  const models = await api.speechModels().catch(() => []);
  const label = (id: string) => models.find((m) => m.id === id)?.label ?? id;
  const missing = models.find((m) => m.id === better && !m.downloaded);
  const valid = () => canRetrySpeech(job);
  if (!valid()) return true;
  useEditor.getState().toast({
    kind: "warning",
    text: plainError(message.slice(message.indexOf("MODEL_WEAK"))),
    action: {
      label: missing ? `Download ${label(better)} (${missing.sizeMb} MB)` : `Use ${label(better)}`,
      run: () => void setSpeechModel(better).then(() => retrySpeech(job)),
      valid,
    },
    secondary: { label: `Use ${label(used)} anyway`, run: () => retrySpeech(job, true) },
  });
  return true;
}

/**
 * Runs a transcript cut after the edits queued before it, as one undo step, and offers Undo. `told` says what it did
 * from the time the video lost. Resolves to null when nothing was cut.
 */
async function cut(run: (epoch: string | undefined) => Promise<TranscriptCut>, told: (removedUs: number) => string): Promise<TranscriptCut | null> {
  if (aiLocked()) return null;
  const out: { done?: TranscriptCut } = {};
  await enqueue(async (epoch) => (out.done = await run(epoch)).snapshot);
  if (!out.done) return null;
  useEditor.getState().toast({ kind: "info", text: told(out.done.removedUs), action: undoAction(out.done.snapshot) });
  return out.done;
}

const removed = (what: (removedUs: number) => string) => (removedUs: number) => `Removed ${what(removedUs)}`;

/** The cuts below take the view's key and the slider's step it was made for, so they cut what it showed. */
export const cutWords = (view: TranscriptView, ranges: [number, number][], hesitations: number[], what: (removedUs: number) => string) =>
  cut((epoch) => api.cutWords(view.key, ranges, hesitations, view.level, epoch), removed(what));

/** Cuts pauses, hesitations and pauses sped up already, by index in the view. */
export const removePauses = (view: TranscriptView, only: number[] | null, hesitations: number[], sped: number[], what: (removedUs: number) => string) =>
  cut((epoch) => api.removePauses(view.key, view.level, only, hesitations, sped, null, epoch), removed(what));

/** Plays every pause of the view `speed` times faster; `count` of them. */
export const speedUpPauses = (view: TranscriptView, speed: number, count: number) =>
  cut(
    (epoch) => api.removePauses(view.key, view.level, null, [], [], speed, epoch),
    (removedUs) => `Sped up ${count} pause${count === 1 ? "" : "s"} ${speed}x (${formatDuration(removedUs)} shorter)`,
  );

/** Remove retakes and pauses, with the pauses `view.pauseSpeed` times faster instead of cut when it says so. */
export const removeRetakes = (view: TranscriptView, told: (removedUs: number) => string) =>
  cut((epoch) => api.removeRetakes(view.key, view.level, view.pauseSpeed ?? null, epoch), told);

/**
 * Keeps take `take` of the view's take group `group` and cuts the other takes, as one undo step, offers Undo and moves
 * the playhead to the take. Resolves to whether it changed anything.
 */
export async function chooseTake(view: TranscriptView, group: number, take: number): Promise<boolean> {
  if (aiLocked()) return false;
  const takes = view.takes[group]?.takes;
  if (!takes?.[take]) return false;
  const out: { done?: TakeChosen } = {};
  await enqueue(async (epoch) => (out.done = await api.chooseTake(view.takesKey, group, take, view.level, view.pauseSpeed ?? null, epoch)).snapshot);
  if (!out.done) return false;
  const others = takes.length - 1;
  const gone = out.done.removedUs - out.done.restoredUs;
  const change = gone >= 0 ? `${formatDuration(gone)} shorter` : `${formatDuration(-gone)} longer`;
  useEditor.getState().toast({ kind: "info", text: `Kept take ${take + 1} of ${takes.length}, cut the other${others === 1 ? "" : "s"} (${change})`, action: undoAction(out.done.snapshot) });
  useEditor.getState().seek(out.done.startUs);
  return true;
}

/** Brings back the cuts `ids` as one undo step and offers Undo; `what` names them. Resolves to whether they came back. */
export async function restoreCuts(ids: string[], what: string): Promise<boolean> {
  if (ids.length === 0 || aiLocked()) return false;
  const snap = await useEditor.getState().edit({ type: "restoreSpeechCuts", ids });
  if (!snap) return false;
  useEditor.getState().toast({ kind: "info", text: `Restored ${what}`, action: undoAction(snap) });
  return true;
}

/**
 * Corrects how a word reads, in the transcript and in the captions that show it, after the edits
 * queued before it, as one undo step, and offers Undo. Resolves to whether it was corrected.
 */
export async function correctWord(key: string, i: number, text: string, shown: string): Promise<boolean> {
  if (aiLocked()) return false;
  const out: { done?: WordsCorrected } = {};
  await enqueue(async (epoch) => (out.done = await api.correctWords(key, [{ i, text, expected: shown }], epoch)).snapshot);
  if (!out.done) return false;
  const n = out.done.captions;
  const captions = n > 0 ? `, also in ${n === 1 ? "its caption" : `${n} captions`}` : "";
  if (useNames.getState().names === null) await loadNames();
  // Only a word the user chooses to keep is saved: a typo or a reworded sentence is not a name.
  const name = nameToSave(text, shown, useNames.getState().names ?? []);
  useEditor.getState().toast({
    kind: "info",
    text: `Corrected “${shown}” to “${text}”${captions}`,
    action: undoAction(out.done.snapshot),
    secondary: name ? { label: "Save as a name", run: () => void rememberName(name) } : undefined,
  });
  return true;
}

/** Copies the transcript as the panel shows it, corrected words and cuts included. */
export async function copyTranscript() {
  const epoch = currentEpoch();
  await whenIdle();
  try {
    const text = await api.transcriptText(false, epoch);
    if (currentEpoch() !== epoch) return;
    await copyText(text, "Copying doesn't work here. Save the transcript as text instead.");
    useEditor.getState().toast({ kind: "success", text: "Copied the transcript" });
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

const fileName = (path: string) => path.split(/[\\/]/).pop() || path;

/** Asks where, then saves the transcript as the panel shows it in a .txt file, each paragraph led by its time with `timed`. */
export async function saveTranscript(timed: boolean) {
  const epoch = currentEpoch();
  const project = useEditor.getState().snap?.project.name.replace(/[\\/:*?"<>|]+/g, "-").trim() || "Nuzky";
  const picked = await askExportPath(`${project} transcript.txt`, [{ name: "Text", extensions: ["txt"] }]);
  if (!picked) return;
  const path = /\.txt$/i.test(picked) ? picked : `${picked}.txt`;
  await whenIdle();
  try {
    // The save dialog asked before replacing the name it returned, not one with the extension added.
    await api.saveTranscript(path, timed, path === picked, epoch);
    useEditor.getState().toast({ kind: "success", text: `Saved the transcript as ${fileName(path)}`, action: { label: "Show in folder", run: () => void showInFolder(path) } });
  } catch (e) {
    const text = errorText(e);
    useEditor.getState().toast({ kind: "error", text: text.includes("OUTPUT_EXISTS") ? `${fileName(path)} already exists. Save again with another name.` : plainError(text) });
  }
}
