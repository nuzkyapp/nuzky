import { useEffect, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { copyText } from "./clipboard";
import { askExportPath } from "./exportFolder";
import { aiLocked, currentEpoch, enqueue, undoAction, useEditor, whenIdle } from "./store";
import { CAPTION_STYLES, scaleStyle } from "./presets";
import { formatDuration } from "./time";
import { MAX_NAMES, MAX_NAME_CHARS, isSaved, loadNames, nameOf, rememberName, useNames } from "./names";
import type { Animation, Asset, Project, SpeechSetup, TextStyle, TranscriptCut, TranscriptView, WordsCorrected } from "./types";

/** Characters per caption when captions show 1–3 words, like reels. */
export const SHORT_CAPTION_CHARS = 15;
/** Longest corrected word, as the engine's MAX_CORRECTION_CHARS. */
export const MAX_WORD_CHARS = 100;
/** A gap this long between two words starts a new paragraph in the transcript. */
const PARAGRAPH_GAP_US = 1_000_000;
/** A paragraph this many words long ends at its next sentence end, so a long take still reads in blocks, each with its time. */
const PARAGRAPH_WORDS = 35;

/** Languages offered for recognition, as Whisper codes. */
export const SPEECH_LANGUAGES: [string, string][] = [
  ["auto", "Detect automatically"],
  ["cs", "Czech"],
  ["sk", "Slovak"],
  ["en", "English"],
  ["de", "German"],
  ["pl", "Polish"],
  ["es", "Spanish"],
  ["fr", "French"],
  ["it", "Italian"],
  ["uk", "Ukrainian"],
];

/** "English" for "en"; the code itself for a language Nuzky does not name. */
export const languageName = (code: string) => SPEECH_LANGUAGES.find(([c]) => c === code)?.[1] ?? code;

const LANGUAGE_KEY = "nuzky.speechLanguage";

/** The language picked last, else the computer's language when it is offered, else detection. */
function initialLanguage(): string {
  const offered = (id: string | null | undefined) => !!id && SPEECH_LANGUAGES.some(([code]) => code === id);
  const saved = localStorage.getItem(LANGUAGE_KEY);
  if (offered(saved)) return saved!;
  const system = (navigator.languages?.[0] ?? navigator.language ?? "").slice(0, 2).toLowerCase();
  return offered(system) ? system : "auto";
}

/** Picks the spoken language for Captions and Transcript and remembers it for next time. */
export function setSpeechLanguage(language: string) {
  localStorage.setItem(LANGUAGE_KEY, language);
  useSpeech.setState({ language });
  void followDefaultModel();
}

const MODEL_KEY = "nuzky.speechModel";
/** The Whisper models the app downloads, as `MODELS` in src-tauri/src/jobs.rs, smallest first. */
export const SPEECH_MODEL_IDS = ["base", "small", "large-v3-turbo-q5_0"];

/**
 * Word error rate in % on FLEURS of base, small and large-v3-turbo. base and small: Radford et al., "Robust Speech
 * Recognition via Large-Scale Weak Supervision" (arXiv:2212.04356), Table 13. large-v3-turbo: the labels of the FLEURS
 * chart in OpenAI's announcement, github.com/openai/whisper/discussions/2363, measured with beam size 5 on the full
 * model; nobody publishes what the q5_0 file Nuzky downloads loses. The two sources evaluate a little differently.
 */
export const SPEECH_WER: Record<string, [number, number, number]> = {
  en: [8.9, 6.1, 4.4],
  cs: [66.0, 37.6, 11.2],
  sk: [60.6, 33.3, 9.7],
  de: [17.9, 10.2, 5.8],
  pl: [30.8, 14.7, 5.4],
  es: [9.9, 5.6, 3.1],
  fr: [28.5, 15.0, 5.8],
  it: [17.9, 9.8, 3.2],
  uk: [37.7, 19.3, 6.9],
};

/**
 * On the GPU the most accurate model is quick enough. On the processor a smaller one is several times quicker: Fast
 * where it already gets fewer than 1 word in 10 wrong, else Balanced.
 */
export function recommendSpeechModel(language: string, gpu: boolean) {
  if (gpu) return "large-v3-turbo-q5_0";
  return (SPEECH_WER[language]?.[0] ?? 100) < 10 ? "base" : "small";
}

/** Whether a model was ever picked, in Get set up, Captions or Transcript. */
export const speechModelPicked = () => SPEECH_MODEL_IDS.includes(localStorage.getItem(MODEL_KEY) ?? "");

/** Picks the model for Captions and Transcript and remembers it for next time. */
export function setSpeechModel(model: string) {
  localStorage.setItem(MODEL_KEY, model);
  useSpeech.setState({ model });
}

/** The model used until one is picked: the most accurate already downloaded, as agents use, else the recommended one. */
export function defaultSpeechModel(setup: SpeechSetup, language: string) {
  const downloaded = SPEECH_MODEL_IDS.filter((id) => setup.models.find((m) => m.id === id)?.missingMb === 0).at(-1);
  return downloaded ?? recommendSpeechModel(language, setup.gpu);
}

/**
 * Until a model is picked, Captions, Transcript and the AI's question to download one use the default model; while it
 * is unknown, the most accurate.
 */
export async function followDefaultModel() {
  if (speechModelPicked()) return;
  const { language } = useSpeech.getState();
  const setup = await api.speechSetup(language).catch(() => null);
  if (setup && !speechModelPicked() && useSpeech.getState().language === language) useSpeech.setState({ model: defaultSpeechModel(setup, language) });
}

interface SpeechState {
  /** Shared by Captions and Transcript, so both use the same recognition. */
  model: string;
  language: string;
  /** 1–3 words per caption, or 0 for whole phrases. */
  captionWords: number;
  /** Look of new captions while none are on the timeline, font included. */
  captionLook: CaptionLook;
  /** Pauses longer than this are shown in the transcript and can be removed. */
  pauseUs: number;
  /** Counts changes to the stored transcripts and prepared sound, so the transcript is fetched again. */
  stored: number;
  /** Generate captions the whole video although clips are selected, until the selection changes. */
  captionsWhole: boolean;
}

export const useSpeech = create<SpeechState>(() => ({
  model: speechModelPicked() ? localStorage.getItem(MODEL_KEY)! : "large-v3-turbo-q5_0",
  language: initialLanguage(),
  captionWords: 2,
  captionLook: { style: { ...CAPTION_STYLES[0].style, fontFamily: null }, animIn: null, animOut: null },
  pauseUs: 500_000,
  stored: 0,
  captionsWhole: false,
}));

useEditor.subscribe((s, before) => {
  // An edit gives the same selection anew, which leaves the choice alone.
  if (s.selection.join(" ") !== before.selection.join(" ") && useSpeech.getState().captionsWhole) useSpeech.setState({ captionsWhole: false });
});

/** A word for the transcript to select, by its start on the timeline, once it shows it; the tour picks the first word. */
export const useWordPick = create<{ startUs: number | null }>(() => ({ startUs: null }));

/** The file may hold speech: a video with sound or the user's own sound file, as the engine's `speaks` decides. */
export function speaks(asset: Asset): boolean {
  const [folder, name] = asset.path.split(/[\\/]/).slice(-2);
  const library = (folder === "sounds" && !!name?.startsWith("youtube-")) || folder === "plugin-files";
  return asset.hasAudio && (asset.kind === "video" || (asset.kind === "audio" && !asset.credit && !library));
}

/** Why the timeline cannot be transcribed, or null. Same rule as the engine's `is_heard`. */
export function speechBlocker(project: Project): string | null {
  const heard = project.tracks.some(
    (t) =>
      !t.muted &&
      t.clips.some((c) => {
        const m = c.content;
        if (m.type !== "media" || m.volume <= 0) return false;
        const asset = project.assets.find((a) => a.id === m.assetId);
        return !!asset && speaks(asset);
      }),
  );
  return heard ? null : "Add a video with sound or a voice-over to the timeline first";
}

const sameView = (a: TranscriptView, b: TranscriptView) =>
  a.key === b.key && JSON.stringify([a.pauses, a.hesitations, a.untranscribed]) === JSON.stringify([b.pauses, b.hesitations, b.untranscribed]);

// The Transcript tab and Tools ask at once; one request serves both. Only a request still running is shared: a
// transcript can be written without an event (learning a style), so a later mount asks again.
let fetching: { at: string; view: Promise<TranscriptView> } | null = null;
let latest: { epoch: string | undefined; view: TranscriptView } | null = null;

/** The timeline's speech as last fetched for the open project, or null before it arrives. */
export const knownTranscriptView = () => (latest && latest.epoch === currentEpoch() ? latest.view : null);

/**
 * The timeline's speech as it is now, fetched again after every edit, recognition or change of the
 * pause length. An edit that leaves speech alone keeps the same view, so the selection survives it.
 */
export function useTranscriptView(): { view: TranscriptView | null; error: string | null } {
  const revision = useEditor((s) => s.snap?.revision);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const pauseUs = useSpeech((s) => s.pauseUs);
  const stored = useSpeech((s) => s.stored);
  const [state, setState] = useState<{ epoch?: string; view: TranscriptView | null; error: string | null }>({ view: null, error: null });
  useEffect(() => {
    let live = true;
    const at = `${epoch} ${revision} ${pauseUs} ${stored}`;
    if (fetching?.at !== at) {
      const request = { at, view: api.transcriptView(pauseUs) };
      fetching = request;
      request.view.then((view) => (latest = { epoch, view }), () => {});
      const done = () => {
        if (fetching === request) fetching = null;
      };
      request.view.then(done, done);
    }
    fetching.view.then(
      (view) => live && setState((s) => ({ epoch, view: s.epoch === epoch && s.view && sameView(s.view, view) ? s.view : view, error: null })),
      (e) => live && setState({ epoch, view: null, error: plainError(errorText(e)) }),
    );
    return () => {
      live = false;
    };
  }, [revision, epoch, pauseUs, stored]);
  // Another project's transcript never shows, not even until the new one arrives.
  return state.epoch === epoch ? state : { view: null, error: null };
}

/** How captions look: their style with its font, and the entry and exit animation of every caption. */
export type CaptionLook = { style: TextStyle; animIn: Animation | null; animOut: Animation | null };

/** The look Generate gives: that of the captions on the timeline, or the one waiting, made for 1080p like a preset. */
export function captionLook(onTimeline: CaptionLook | null, unit: number): CaptionLook {
  const pending = useSpeech.getState().captionLook;
  return onTimeline ?? { ...pending, style: scaleStyle(pending.style, unit) };
}

const count = (n: number, what: string) => (n > 0 ? `${n} ${what}${n === 1 ? "" : "s"}` : null);

/**
 * What Remove retakes and pauses cuts, "2 retakes, 3 filler words, 1 hesitation and pauses over 0.5 s", or null when
 * nothing; `pauses` counts the pauses longer than `pauseUs`.
 */
export function cleanupSummary(view: TranscriptView, pauses: number, pauseUs: number): string | null {
  const parts = [
    count(view.retakes, "retake"),
    count(view.fillers, "filler word"),
    count(view.hesitations.length, "hesitation"),
    pauses > 0 ? `pauses over ${formatDuration(pauseUs)}` : null,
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
const asked = new Map<string, { captions: CaptionLook | null; refresh: boolean; clipIds: string[] | null; epoch: string | undefined }>();

/** How many words and characters Generate puts in a caption for Words per caption `words`; null for whole phrases. */
export function captionLimits(words: number) {
  const maxWords = words || null;
  return { maxWords, maxChars: maxWords ? SHORT_CAPTION_CHARS : null };
}

/**
 * Starts recognition for the transcript, of every heard file with `refresh`, or for captions in `captions`, only over
 * `clipIds` when given.
 */
export async function startSpeech(captions: CaptionLook | null, refresh = false, clipIds: string[] | null = null) {
  // Captions change the project; a transcript only reads it.
  if (captions && aiLocked()) return;
  // Taken before waiting, so a project opened meanwhile refuses the request instead of running it.
  const epoch = currentEpoch();
  await followDefaultModel();
  const { model, language, captionWords } = useSpeech.getState();
  // The backend transcribes the project as it is when the job starts; wait for queued edits.
  await whenIdle();
  try {
    const { maxWords, maxChars } = captionLimits(captionWords);
    const job = captions
      ? await api.startCaptions(model, language, captions, maxWords, maxChars, clipIds, epoch)
      : await api.startTranscript(model, language, refresh, epoch);
    asked.set(job, { captions, refresh, clipIds, epoch });
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: errorText(e) });
  }
}

/** Whether `job` can run again: its project is still open. A job whose start has not answered yet counts as open. */
export const canRetrySpeech = (job: string) => (asked.get(job)?.epoch ?? currentEpoch()) === currentEpoch();

/** Starts a failed transcript or captions job again as it was asked for, in the same project. */
export function retrySpeech(job: string) {
  const request = asked.get(job);
  if (request && canRetrySpeech(job)) void startSpeech(request.captions, request.refresh, request.clipIds);
}

/**
 * Runs a transcript cut after the edits queued before it, as one undo step, and offers Undo.
 * `what` describes it from the time removed. Resolves to null when nothing was cut.
 */
async function cut(run: (epoch: string | undefined) => Promise<TranscriptCut>, what: (removedUs: number) => string): Promise<TranscriptCut | null> {
  if (aiLocked()) return null;
  const out: { done?: TranscriptCut } = {};
  await enqueue(async (epoch) => (out.done = await run(epoch)).snapshot);
  if (!out.done) return null;
  useEditor.getState().toast({ kind: "info", text: `Removed ${what(out.done.removedUs)}`, action: undoAction(out.done.snapshot) });
  return out.done;
}

export const cutWords = (key: string, ranges: [number, number][], hesitations: number[], what: (removedUs: number) => string) =>
  cut((epoch) => api.cutWords(key, ranges, hesitations, epoch), what);

export const removePauses = (key: string, pauseUs: number, only: number[] | null, hesitations: number[], what: (removedUs: number) => string) =>
  cut((epoch) => api.removePauses(key, pauseUs, only, hesitations, epoch), what);

export const removeRetakes = (key: string, pauseUs: number, what: (removedUs: number) => string) => cut((epoch) => api.removeRetakes(key, pauseUs, epoch), what);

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
  const name = nameOf(text);
  const offer =
    name !== nameOf(shown) && /[\p{L}\p{N}]/u.test(name) && [...name].length <= MAX_NAME_CHARS && !isSaved(name) && (useNames.getState().names?.length ?? 0) < MAX_NAMES;
  useEditor.getState().toast({
    kind: "info",
    text: `Corrected “${shown}” to “${text}”${captions}`,
    action: undoAction(out.done.snapshot),
    secondary: offer ? { label: "Save as a name", run: () => void rememberName(name) } : undefined,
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
    useEditor.getState().toast({ kind: "success", text: `Saved the transcript as ${fileName(path)}`, action: { label: "Show in folder", run: () => void revealItemInDir(path) } });
  } catch (e) {
    const text = errorText(e);
    useEditor.getState().toast({ kind: "error", text: text.includes("OUTPUT_EXISTS") ? `${fileName(path)} already exists. Save again with another name.` : plainError(text) });
  }
}

export type Token =
  /** `original` is what recognition wrote, when the word was corrected. */
  | { kind: "word"; i: number; startUs: number; endUs: number; text: string; original?: string }
  /** The part of a pause that removing it cuts; `i` is its place in the view's pauses. */
  | { kind: "pause"; i: number; startUs: number; endUs: number; gapUs: number }
  /** Voice between words that recognition did not write; `i` is the word before it. */
  | { kind: "hesitation"; i: number; startUs: number; endUs: number };

/** "3 words, 1 hesitation", or "1 pause, 1 hesitation"; pause chips count only without words, which take their gaps anyway. */
export function tokenCounts(tokens: Token[]): string {
  const count = (kind: Token["kind"]) => {
    const n = tokens.filter((t) => t.kind === kind).length;
    return n > 0 ? `${n} ${kind}${n === 1 ? "" : "s"}` : null;
  };
  return [count("word"), count("word") ? null : count("pause"), count("hesitation")].filter((p) => p !== null).join(", ");
}

/** Words, pauses and hesitations in timeline order. */
export function tokenize(view: TranscriptView): Token[] {
  const words = view.words.map((w): Token => ({ kind: "word", i: w.i, startUs: w.startUs, endUs: w.endUs, text: w.text, original: w.original }));
  const pauses = view.pauses.map((p, i): Token => ({ kind: "pause", i, ...p }));
  const hesitations = view.hesitations.map((h): Token => ({ kind: "hesitation", i: h.afterWord, startUs: h.startUs, endUs: h.endUs }));
  return [...words, ...pauses, ...hesitations].sort((a, b) => a.startUs - b.startUs);
}

/**
 * Token index ranges [from, to) of paragraphs, split where speech pauses for a second or more, and after a sentence once a
 * paragraph has run PARAGRAPH_WORDS words.
 */
const SENTENCE_END = /[.!?…]["”»)]*$/;

/**
 * The first and last token of the sentence token `i` is in: from the word after the last sentence end to the next one,
 * within its paragraph and without the pause and hesitation chips at either end. A chip is a sentence of its own.
 */
export function sentenceAt(tokens: Token[], i: number): [number, number] {
  if (tokens[i].kind !== "word") return [i, i];
  const [from, to] = paragraphs(tokens).find(([f, t]) => i >= f && i < t) ?? [0, tokens.length];
  const ends = (k: number) => tokens[k].kind === "word" && SENTENCE_END.test(tokens[k].text);
  let lo = i;
  while (lo > from && !ends(lo - 1)) lo--;
  let hi = i;
  while (hi < to - 1 && !ends(hi)) hi++;
  while (tokens[lo].kind !== "word") lo++;
  while (tokens[hi].kind !== "word") hi--;
  return [lo, hi];
}

export function paragraphs(tokens: Token[]): [number, number][] {
  const out: [number, number][] = [];
  let start = 0;
  let words = 0;
  let last: { endUs: number; text: string } | null = null;
  tokens.forEach((t, i) => {
    if (t.kind !== "word") return;
    const pause = last !== null && t.startUs - last.endUs >= PARAGRAPH_GAP_US;
    const sentence = last !== null && words >= PARAGRAPH_WORDS && SENTENCE_END.test(last.text);
    if ((pause || sentence) && i > start) {
      out.push([start, i]);
      start = i;
      words = 0;
    }
    words++;
    last = { endUs: t.endUs, text: t.text };
  });
  if (start < tokens.length) out.push([start, tokens.length]);
  return out;
}

/** Index of the token playing at `t`, or -1. A word stays current through a short gap after it. */
export function tokenAt(tokens: Token[], t: number): number {
  let lo = 0;
  let hi = tokens.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (tokens[mid].startUs <= t) {
      found = mid;
      lo = mid + 1;
    } else hi = mid - 1;
  }
  if (found < 0) return -1;
  const next = tokens[found + 1];
  return t < tokens[found].endUs || (tokens[found].kind === "word" && next?.kind === "word") ? found : -1;
}
