/** What the Transcript, its chapters and speech recognition show and say. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import languages from "../../assets/presets/languages.json";
import { listed, plural } from "./beatText";
import { US, formatDuration } from "./time";
import { endsSentence, joinWords } from "./writing";
import type { Asset, Chapter, CutKind, Project, TakeGroup, TranscriptCutView, TranscriptView } from "./types";

/** Longest corrected word, as the engine's MAX_CORRECTION_CHARS. */
export const MAX_WORD_CHARS = 100;
/** A gap this long between two words starts a new paragraph in the transcript. */
const PARAGRAPH_GAP_US = 1_000_000;
/** A paragraph this many words long ends at its next sentence end, so a long take still reads in blocks, each with its time. */
const PARAGRAPH_WORDS = 35;

/** A language speech is recognised in and captions are translated into, as the engine's `CaptionLanguage`. */
export type SpokenLanguage = {
  /** As Whisper names it. */
  code: string;
  name: string;
  /** What its speakers call it. */
  native: string;
  /** Measured on recordings only: nobody has edited a real video in it yet. */
  experimental?: boolean;
  /** Other codes devices give it. */
  locales?: string[];
  /** Other words somebody may search for it by. */
  words?: string;
  /** A model's mistakes in it are counted in characters: it is written without spaces between words, or people put them differently. */
  characters?: boolean;
};

export const SPOKEN_LANGUAGES: SpokenLanguage[] = languages;

/** The spoken language of each video is the one heard in it. */
export const AUTO = "auto";

const spokenLanguage = (code: string) => SPOKEN_LANGUAGES.find((l) => l.code === code);

/** "English" for "en"; the code itself for a language Nuzky does not name. */
export const languageName = (code: string) => (code === AUTO ? "Detect automatically" : (spokenLanguage(code)?.name ?? code));

export const isExperimental = (code: string) => !!spokenLanguage(code)?.experimental;

/** The language with what it is, for a row with no room to explain it. */
export const taggedLanguage = (code: string) => `${languageName(code)}${isExperimental(code) ? " · Experimental" : ""}`;

/** What an experimental language says under its name. */
export const experimentalNote = (code: string) => `Experimental: nobody has properly tried Nuzky in ${languageName(code)} yet.`;

/** What a model's mistakes are counted in. */
export const countedIn = (code: string) => (spokenLanguage(code)?.characters ? "characters" : "words");

/** What a word the app only points at as a filler says. */
export const MAYBE_FILLER = "May be a filler word";

/** The model used and the better one a job names when it stopped with MODEL_WEAK; none for any other failure. */
export const weakModels = (message: string) => [...(message.split("MODEL_WEAK: ")[1] ?? "").matchAll(/\(([\w.-]+)\)/g)].map((m) => m[1]);

/** The Whisper models the app downloads, as `MODELS` in crates/mcp/src/transcript.rs, smallest first. */
export const SPEECH_MODEL_IDS = ["small", "large-v3-turbo-q5_0"];

/** Fast, which Nuzky no longer offers; its file may still be there. */
export const RETIRED_MODEL = "base";

/** How many times faster pauses can play instead of being cut. */
export const PAUSE_SPEEDS = [2, 3, 4, 6];

export const DEFAULT_CUT_LEVEL = 3;
/** What each step of the slider is called, for the screen reader and its tooltip. */
export const CUT_LEVEL_NAMES = ["Natural", "Relaxed", "Balanced", "Tight", "Aggressive"];

/** The file may hold speech: a video with sound or the user's own sound file, as the engine's `speaks` decides. */
export function speaks(asset: Asset): boolean {
  const [folder, name] = asset.path.split(/[\\/]/).slice(-2);
  const library = (folder === "sounds" && /^(youtube|openai|openrouter|elevenlabs)-/.test(name ?? "")) || folder === "plugin-files" || /^own-[\da-f]{32}\./.test(name ?? "") || /^youtube-[\w-]{11}(-silent)?(\.|$)/.test(name ?? "");
  return asset.hasAudio && (asset.kind === "video" || (asset.kind === "audio" && !asset.credit && !library));
}

/** Why the timeline cannot be transcribed, or null. Same rule as the engine's `is_heard`. */
export function speechBlocker(project: Project): string | null {
  const heard = project.tracks.some(
    (t) =>
      !t.muted &&
      t.clips.some((c) => {
        const m = c.content;
        if (m.type !== "media" || m.volume <= 0 || m.stem === "background") return false;
        const asset = project.assets.find((a) => a.id === m.assetId);
        return !!asset && speaks(asset);
      }),
  );
  return heard ? null : "Add a video with sound or a voice-over to the timeline first";
}

/** Clips on the timeline that play the sound of media without a transcript. */
export function missingClips(project: Project, untranscribed: string[]): number {
  return project.tracks
    .filter((t) => !t.muted)
    .flatMap((t) => t.clips)
    .filter((c) => c.content.type === "media" && c.content.volume > 0 && c.content.stem !== "background" && untranscribed.includes(c.content.assetId)).length;
}

/** The same speech, cuts and takes, so what is selected in one is there in the other. */
export const sameView = (a: TranscriptView, b: TranscriptView) =>
  a.key === b.key &&
  a.level === b.level &&
  a.pauseSpeed === b.pauseSpeed &&
  JSON.stringify([a.pauses, a.sped, a.hesitations, a.untranscribed, a.unavailable, a.cuts, a.takes, a.roughCuts, a.roughPauses, a.roughCutUs]) ===
    JSON.stringify([b.pauses, b.sped, b.hesitations, b.untranscribed, b.unavailable, b.cuts, b.takes, b.roughCuts, b.roughPauses, b.roughCutUs]);

/** What was said after the words a search found: it runs out in dots unless a sentence ends there. */
export const quotedAfter = (after: string) => (endsSentence(after) ? after : `${after}…`);

/** The pauses Remove pauses takes out and how long that is; one a voice fills stays unless the user picks it. */
export function removablePauses(view: TranscriptView): { count: number; us: number } {
  const removed = view.pauses.filter((p) => p.removesUs > 0);
  return { count: removed.length, us: removed.reduce((sum, p) => sum + p.removesUs, 0) };
}

/** Why Remove pauses has nothing to do. */
export const noPauses = (view: TranscriptView) =>
  view.pauses.length > 0 ? "A voice fills the pauses that are left. Select one in the transcript to remove it" : `No pauses longer than ${formatDuration(view.tightness.pauseUs)}`;

/** "2 retakes", "1 retake", or null for none. */
export const count = (n: number, what: string) => (n > 0 ? `${n} ${what}${n === 1 ? "" : "s"}` : null);

/**
 * What removing retakes does, "Removed 2 retakes, 3 filler words, 1 hesitation and pauses over 0.5 s", or with pauses
 * sped up "Removed 2 retakes and sped up pauses over 0.5 s 4x"; null when nothing.
 */
export function retakeParts(view: TranscriptView, pauses: number): string | null {
  const pause = pauses > 0 ? `pauses over ${formatDuration(view.tightness.pauseUs)}` : null;
  const speed = view.pauseSpeed;
  const parts = [count(view.retakes, "retake"), count(view.fillers, "filler word"), count(view.hesitations.length, "hesitation"), speed ? null : pause].filter((p) => p !== null);
  const sped = speed && pause ? `sped up ${pause} ${speed}x` : null;
  if (!parts.length) return sped && sped[0].toUpperCase() + sped.slice(1);
  return sped ? `Removed ${parts.join(", ")} and ${sped}` : `Removed ${listed(parts)}`;
}

/** What one of each kind of cut is called. */
const CUT_NAMES: Record<CutKind, string> = { retake: "retake", filler: "filler word", hesitation: "hesitation", pause: "pause", manual: "deleted passage" };

/** The kinds in the order Restore lists them: what the AI judged first, the user's own deletions last. */
export const CUT_KINDS: CutKind[] = ["retake", "filler", "hesitation", "pause", "manual"];

/** "3 retakes", or "1 cut" for cuts of several kinds. */
export const cutCount = (n: number, kind: CutKind | null): string => plural(n, kind ? CUT_NAMES[kind] : "cut");

/** What a cut took out, for its tooltip and the screen reader: "Retake: “Dneska vám ukážu”, 1.2 s". */
export function cutLabel(cut: Pick<TranscriptCutView, "kind" | "words" | "durationUs">): string {
  const name = CUT_NAMES[cut.kind];
  const said = cut.words.length > 0 ? `: “${joinWords(cut.words)}”` : "";
  return `Cut ${name}${said}, ${formatDuration(cut.durationUs)}`;
}

/** "3 retakes (5.1 s)": how many cuts and the time they bring back. */
export const cutsText = (cuts: TranscriptCutView[], kind: TranscriptCutView["kind"] | null) =>
  `${cutCount(cuts.length, kind)} (${formatDuration(cuts.reduce((s, c) => s + c.durationUs, 0))})`;

/** Which take of which group of the view's takes a token is part of. */
export type TakeRef = { g: number; k: number };

export type Token =
  /** `original` is what recognition wrote, when the word was corrected. */
  | { kind: "word"; i: number; startUs: number; endUs: number; text: string; original?: string; maybeFiller?: boolean; take?: TakeRef }
  /** The part of a pause that removing it cuts; `i` is its place in the view's pauses. */
  | { kind: "pause"; i: number; startUs: number; endUs: number; gapUs: number; removesUs: number }
  /** Voice between words that recognition did not write; `i` is the word before it. */
  | { kind: "hesitation"; i: number; startUs: number; endUs: number }
  /** A pause that plays `speed` times faster instead of being cut; `i` is its place in the view's sped pauses. */
  | { kind: "sped"; i: number; startUs: number; endUs: number; speed: number; wasUs: number }
  /**
   * What a cut took out, struck through where it lies now, taking no time on the timeline. A cut holding words of a take
   * is split where the take starts and ends, so each piece carries the words it shows in `cut.words`.
   */
  | { kind: "cut"; i: number; startUs: number; endUs: number; cut: TranscriptCutView; take?: TakeRef };

const TOKEN_NAMES: Record<Token["kind"], string> = { word: "word", pause: "pause", hesitation: "hesitation", sped: "sped-up pause", cut: "cut" };

/** "3 words, 1 hesitation", or "1 pause, 1 hesitation"; pause chips count only without words, which take their gaps anyway. */
export function tokenCounts(tokens: Token[]): string {
  const of = (kind: Token["kind"]) => count(tokens.filter((t) => t.kind === kind).length, TOKEN_NAMES[kind]);
  const words = of("word");
  return [words, words ? null : of("pause"), words ? null : of("sped"), of("hesitation")].filter((p) => p !== null).join(", ");
}

/** Words, pauses and hesitations in timeline order, with the cuts where they lie when `cuts`. */
export function tokenize(view: TranscriptView, cuts = false): Token[] {
  const wordTake = new Map<number, TakeRef>();
  const cutTakes = new Map<string, { from: number; to: number; take: TakeRef }[]>();
  view.takes.forEach((group, g) =>
    group.takes.forEach((take, k) =>
      take.parts.forEach((p) => {
        // A restart inside a take is a group of its own; the takes of the whole sentence, which come first, keep its words.
        if (p.type === "live") for (let i = p.from; i <= p.to; i++) wordTake.set(i, wordTake.get(i) ?? { g, k });
        else {
          const known = cutTakes.get(p.cutId) ?? [];
          if (!known.some((o) => o.from <= p.to && p.from <= o.to)) cutTakes.set(p.cutId, [...known, { from: p.from, to: p.to, take: { g, k } }]);
        }
      }),
    ),
  );
  const words = view.words.map((w): Token => ({ kind: "word", i: w.i, startUs: w.startUs, endUs: w.endUs, text: w.text, original: w.original, maybeFiller: w.maybeFiller, take: wordTake.get(w.i) }));
  const pauses = view.pauses.map((p, i): Token => ({ kind: "pause", i, ...p }));
  const hesitations = view.hesitations.map((h): Token => ({ kind: "hesitation", i: h.afterWord, startUs: h.startUs, endUs: h.endUs }));
  const sped = view.sped.map((p, i): Token => ({ kind: "sped", i, ...p }));
  const piece = (c: TranscriptCutView, i: number, from: number, to: number, take?: TakeRef): Token => ({ kind: "cut", i, startUs: c.atUs, endUs: c.atUs, cut: { ...c, words: c.words.slice(from, to + 1) }, take });
  const struck = cuts
    ? view.cuts.flatMap((c, i): Token[] => {
        const parts = (cutTakes.get(c.id) ?? []).sort((a, b) => a.from - b.from);
        if (parts.length === 0) return [{ kind: "cut", i, startUs: c.atUs, endUs: c.atUs, cut: c }];
        const out: Token[] = [];
        let at = 0;
        for (const p of parts) {
          if (p.from > at) out.push(piece(c, i, at, p.from - 1));
          out.push(piece(c, i, p.from, p.to, p.take));
          at = p.to + 1;
        }
        if (at < c.words.length) out.push(piece(c, i, at, c.words.length - 1));
        return out;
      })
    : [];
  // A cut comes before what starts where it lies, which played after it; the pieces of one cut keep their order.
  return [...words, ...pauses, ...hesitations, ...sped, ...struck].sort((a, b) => a.startUs - b.startUs || Number(b.kind === "cut") - Number(a.kind === "cut"));
}

/** Same tokens at the same places: only the text of a word changed, so indices still hold. */
export const sameShape = (a: Token[], b: Token[]) => a.length === b.length && a.every((t, n) => t.kind === b[n].kind && t.startUs === b[n].startUs);

/** The cut tokens once each: the pieces of one cut are one cut to count and bring back. */
export const distinctCuts = <T extends { cut: TranscriptCutView }>(tokens: T[]): T[] => tokens.filter((t, n) => tokens.findIndex((o) => o.cut.id === t.cut.id) === n);

/**
 * Token index ranges [from, to) of paragraphs, split where speech pauses for a second or more, and after a sentence once a
 * paragraph has run PARAGRAPH_WORDS words.
 */
/**
 * The first and last token of the sentence token `i` is in: from the word after the last sentence end to the next one,
 * within its paragraph and without the pause and hesitation chips at either end. A chip is a sentence of its own.
 */
export function sentenceAt(tokens: Token[], i: number): [number, number] {
  if (tokens[i].kind !== "word") return [i, i];
  const [from, to] = paragraphs(tokens).find(([f, t]) => i >= f && i < t) ?? [0, tokens.length];
  const ends = (k: number) => tokens[k].kind === "word" && endsSentence(tokens[k].text);
  let lo = i;
  while (lo > from && !ends(lo - 1)) lo--;
  let hi = i;
  while (hi < to - 1 && !ends(hi)) hi++;
  while (tokens[lo].kind !== "word") lo++;
  while (tokens[hi].kind !== "word") hi--;
  return [lo, hi];
}

export function paragraphs(tokens: { kind: string; startUs: number; endUs: number; text?: string }[]): [number, number][] {
  const out: [number, number][] = [];
  let start = 0;
  let words = 0;
  let last: { endUs: number; text: string } | null = null;
  tokens.forEach((t, i) => {
    if (t.kind !== "word") return;
    const pause = last !== null && t.startUs - last.endUs >= PARAGRAPH_GAP_US;
    const sentence = last !== null && words >= PARAGRAPH_WORDS && endsSentence(last.text);
    if ((pause || sentence) && i > start) {
      out.push([start, i]);
      start = i;
      words = 0;
    }
    words++;
    last = { endUs: t.endUs, text: t.text ?? "" };
  });
  if (start < tokens.length) out.push([start, tokens.length]);
  return out;
}

/** Index of the last token that started by `t`, or -1. */
export function startedAt(tokens: Token[], t: number): number {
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
  return found;
}

/** Index of the token playing at `t`, or -1. A word stays current through a short gap after it. */
export function tokenAt(tokens: Token[], t: number): number {
  let found = startedAt(tokens, t);
  // A cut takes no time, so what plays is around it.
  while (found >= 0 && tokens[found].kind === "cut") found--;
  if (found < 0) return -1;
  let after = found + 1;
  while (tokens[after]?.kind === "cut") after++;
  const next = tokens[after];
  return t < tokens[found].endUs || (tokens[found].kind === "word" && next?.kind === "word") ? found : -1;
}

/** "4x", or "2.5x" for a pause sped up across two takes. */
export const speedText = (speed: number) => `${Number(speed.toFixed(1))}x`;

/** Tokens `from..to`, inclusive. */
export type Run = { from: number; to: number };
/** A sentence said more than once, one row per take the text shows: take `k` of group `g` and its tokens. */
export type TakeRows = { g: number; rows: (Run & { k: number })[] };
/** What a paragraph shows, in order: text that flows, and sentences said more than once as rows of takes. */
export type Block = Run | TakeRows;

const takeOf = (t: Token) => (t.kind === "word" || t.kind === "cut" ? t.take : undefined);

/**
 * The rows of every group of takes of which the text shows at least two: each take from its first token to the token
 * before the next take, the last one to its own last token. A group whose takes interleave flows as text.
 */
export function takeRows(tokens: Token[]): TakeRows[] {
  const spans = new Map<number, Map<number, Run>>();
  tokens.forEach((t, i) => {
    const take = takeOf(t);
    if (!take) return;
    const group = spans.get(take.g) ?? spans.set(take.g, new Map()).get(take.g)!;
    const span = group.get(take.k);
    group.set(take.k, span ? { from: span.from, to: i } : { from: i, to: i });
  });
  const out: TakeRows[] = [];
  for (const [g, takes] of spans) {
    const rows = [...takes].map(([k, span]) => ({ k, ...span })).sort((a, b) => a.from - b.from);
    if (rows.length < 2 || rows.some((r, n) => n > 0 && rows[n - 1].to >= r.from)) continue;
    // The last take keeps the pause or hesitation right after it on its row, as the takes before it do.
    const last = rows[rows.length - 1];
    while (last.to + 1 < tokens.length && (["pause", "sped", "hesitation"].includes(tokens[last.to + 1].kind))) last.to++;
    out.push({ g, rows: rows.map((r, n) => (n + 1 < rows.length ? { ...r, to: rows[n + 1].from - 1 } : r)) });
  }
  return out.sort((a, b) => a.rows[0].from - b.rows[0].from);
}

/** The paragraphs, joined where one would split a group of takes, each as its blocks. */
export function layout(tokens: Token[], groups: TakeRows[]): { from: number; to: number; blocks: Block[] }[] {
  const paras: [number, number][] = [];
  for (const [from, to] of paragraphs(tokens)) {
    const last = paras[paras.length - 1];
    const splits = last && groups.some((g) => g.rows[0].from < from && g.rows[g.rows.length - 1].to >= from);
    if (splits) last[1] = to;
    else paras.push([from, to]);
  }
  return paras.map(([from, to]) => {
    const blocks: Block[] = [];
    let i = from;
    while (i < to) {
      const group = groups.find((g) => g.rows[0].from === i);
      if (group) {
        blocks.push(group);
        i = group.rows[group.rows.length - 1].to + 1;
        continue;
      }
      const next = groups.map((g) => g.rows[0].from).filter((f) => f > i && f < to);
      const end = next.length ? Math.min(...next) : to;
      blocks.push({ from: i, to: end - 1 });
      i = end;
    }
    return { from, to, blocks };
  });
}

/** What keeps a take from being the best: "cut short · 1 stutter"; empty when nothing does. */
export function takeIssues(take: TakeGroup["takes"][number]): string {
  return [take.complete ? null : "cut short", count(take.fillers, "filler word"), count(take.stutters, "stutter"), count(take.pauses, "pause")].filter(Boolean).join(" · ");
}

/** Each must match the engine's glossary.rs. */
export const MAX_NAMES = 40;
export const MAX_NAME_CHARS = 40;

/** A corrected word as a name: without the sentence's punctuation around it, "Codex," → "Codex". */
export const nameOf = (word: string) => word.trim().replace(/^[\s"'“”„‚‘’«»(\[]+|[\s"'“”„‚‘’«».,!?;:…)\]]+$/gu, "");

/** Two spellings that differ only in case are one name. */
const sameName = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/**
 * The corrected word as a name worth saving, or null when it is the same word with other punctuation, no name, saved
 * in `names` already or the list is full.
 */
export function nameToSave(text: string, shown: string, names: string[]): string | null {
  const name = nameOf(text);
  if (name === nameOf(shown) || !/[\p{L}\p{N}]/u.test(name) || [...name].length > MAX_NAME_CHARS) return null;
  return names.length >= MAX_NAMES || names.some((n) => sameName(n, name)) ? null : name;
}

/** The longest chapter title, as `MAX_CHAPTER_TITLE_CHARS` in model.rs. */
export const MAX_CHAPTER_TITLE = 100;

/** YouTube shows chapters only in a video this long: three of 10 s. */
export const MIN_CHAPTERS_VIDEO_US = 30 * US;

/** What Suggest chapters asks the AI panel's agent; the guide it reads tells it how. */
export const FIND_CHAPTERS =
  "Suggest YouTube chapters for this video from what is said, with short titles in the language of the video. Transcribe it first if it has no transcript. Don't change the video itself.";

/** The last of `starts` the playhead has passed, or -1 before the first. */
export function currentChapter(starts: number[], timeUs: number) {
  let current = -1;
  starts.forEach((start, i) => start <= timeUs && (current = i));
  return current;
}

/** `chapters` with `titles`, an empty one keeping the title before; null when none changed. */
export function renamed(chapters: Chapter[], titles: string[]): Chapter[] | null {
  const next = chapters.map((c, i) => ({ ...c, title: titles[i]?.trim() || c.title }));
  return next.some((c, i) => c.title !== chapters[i].title) ? next : null;
}
