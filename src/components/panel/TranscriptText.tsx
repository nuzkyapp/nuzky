import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from "react";
import { Gauge, RotateCcw, Trash2, ZoomIn } from "lucide-react";
import { keyAsText, keyLine, markKeyWords, onKey, type CaptionWordRef } from "../../lib/keywords";
import { followPointer } from "../../lib/drag";
import { MAX_WORD_CHARS, cutCount, cutLabel, distinctCuts, paragraphs, restoreCuts, sentenceAt, tokenAt, tokenCounts, useWordPick, type Token } from "../../lib/speech";
import { aiLocked, useEditor } from "../../lib/store";
import { formatDuration, formatTime } from "../../lib/time";
import type { TakeGroup } from "../../lib/types";
import { Button, useLockReason } from "../ui";
import { zoomLabel } from "./TranscriptZooms";

/** A suggested zoom: the time of its sentence and its scale. */
export interface ZoomMark {
  startUs: number;
  endUs: number;
  scale: number;
}

const NO_MARKS: ZoomMark[] = [];
const NO_CAPTIONS: CaptionWordRef[][] = [];

/** The quiet accent line under a suggested zoom, spaces included, so its sentence reads as one. */
const MARK = "underline decoration-accent/60 decoration-2 underline-offset-4";

interface Selection {
  anchor: number;
  focus: number;
}

const optionId = (i: number) => `transcript-token-${i}`;

const MORE = "Drag across words or Shift-click one to select more; triple-click selects the sentence";
/** The hint line with its margin, and the text's height with its padding and two lines. */
const HINT_PX = 22;
const ROOM_PX = 36 + 2 * 22;

/** Key word pressed: tinted in the key word colour with a line inside it, as a chosen chip, its label in that colour when it reads. */
const pressedKey = (color: string): CSSProperties => ({
  ...(keyAsText(color) ? { color } : {}),
  background: `color-mix(in srgb, ${color} 18%, transparent)`,
  boxShadow: `inset 0 0 0 1px color-mix(in srgb, ${color} 50%, transparent)`,
});

/** The word being corrected, in place: Enter or leaving the field saves, Esc cancels. */
function WordField({ word, onDone }: { word: string; onDone: (text: string | null) => void }) {
  const [value, setValue] = useState(word);
  const done = useRef(false);
  const field = useRef<HTMLInputElement>(null);
  const touched = useRef(false);
  // The word stays selected until the user types or clicks in the field. After the transcript had lost focus, WebKitGTK
  // 2.54 moved the caret to the end a moment after a double-click opened the field, so typing appended; only a
  // `selectionchange` tells of it, which React's onSelect missed.
  useLayoutEffect(() => {
    const keep = () => {
      const f = field.current;
      if (f && !touched.current && document.activeElement === f && (f.selectionStart !== 0 || f.selectionEnd !== f.value.length)) f.select();
    };
    document.addEventListener("selectionchange", keep, true);
    return () => document.removeEventListener("selectionchange", keep, true);
  }, []);
  const finish = (text: string | null) => {
    if (done.current) return;
    done.current = true;
    onDone(text);
  };
  return (
    <input
      ref={field}
      autoFocus
      aria-label={`Correct “${word}”`}
      value={value}
      maxLength={MAX_WORD_CHARS}
      spellCheck={false}
      onChange={(e) => setValue(e.target.value)}
      onFocus={(e) => e.currentTarget.select()}
      onPointerDown={() => (touched.current = true)}
      onKeyDown={(e) => {
        touched.current = true;
        // The field keeps its keys: arrows, Delete and Space edit the text, not the transcript.
        e.stopPropagation();
        if (e.key === "Enter" || e.key === "Escape") {
          e.preventDefault();
          finish(e.key === "Enter" ? value : null);
        }
      }}
      onBlur={() => finish(value)}
      style={{ width: `${Math.max(value.length, 2) + 1}ch` }}
      className="mx-0.5 rounded-sm bg-raised px-0.5 text-[13px] leading-[18px] text-fg"
    />
  );
}

/**
 * A key word reads in its colour, or with a 2 px line in it under its text when the colour cannot carry text there. The
 * word under the playhead in the selection sits on that colour, so K shows at once where it was pressed.
 */
function keyLook(key: string, selected: boolean, playing: boolean): CSSProperties | undefined {
  if (selected && playing) return { background: key, color: onKey(key) };
  if (playing) return undefined;
  return keyAsText(key) ? { color: key } : { textDecorationLine: "underline", textDecorationColor: keyLine(key), textDecorationThickness: 2, textUnderlineOffset: 4 };
}

/** "4x", or "2.5x" for a pause sped up across two takes. */
const speedText = (speed: number) => `${Number(speed.toFixed(1))}x`;

/** Words, and cut passages of words, break lines between them; a chip never starts a line on its own. */
const wraps = (t: Token) => t.kind === "word" || (t.kind === "cut" && t.cut.words.length > 0);

/** Tokens `from..to`, inclusive. */
type Run = { from: number; to: number };
/** A sentence said more than once, one row per take the text shows: take `k` of group `g` and its tokens. */
type TakeRows = { g: number; rows: (Run & { k: number })[] };
/** What a paragraph shows, in order: text that flows, and sentences said more than once as rows of takes. */
type Block = Run | TakeRows;

const takeOf = (t: Token) => (t.kind === "word" || t.kind === "cut" ? t.take : undefined);

/**
 * The rows of every group of takes of which the text shows at least two: each take from its first token to the token
 * before the next take, the last one to its own last token. A group whose takes interleave flows as text.
 */
function takeRows(tokens: Token[]): TakeRows[] {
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
function layout(tokens: Token[], groups: TakeRows[]): { from: number; to: number; blocks: Block[] }[] {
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
function takeIssues(take: TakeGroup["takes"][number]): string {
  const n = (count: number, what: string) => (count > 0 ? `${count} ${what}${count === 1 ? "" : "s"}` : null);
  return [take.complete ? null : "cut short", n(take.fillers, "filler word"), n(take.stutters, "stutter"), n(take.pauses, "pause")].filter(Boolean).join(" · ");
}

/** What a cut took out, struck through and quiet: its words, or for a pause or hesitation its length as a chip. */
function CutToken({ t, id, index, selected, rounded }: { t: Extract<Token, { kind: "cut" }>; id: string; index: number; selected: boolean; rounded: string }) {
  const { cut } = t;
  const look = selected ? `bg-accent/30 text-fg ${rounded}` : "text-muted hover:bg-raised";
  const common = { id, "data-t": index, role: "option", "aria-selected": selected, "aria-label": cutLabel(cut), title: `${cutLabel(cut)}. Double-click to restore.` } as const;
  if (cut.words.length > 0)
    return (
      <span {...common} className={`cursor-pointer line-through decoration-from-font ${selected ? "" : "rounded-sm"} ${look}`}>
        {cut.words.join(" ")}
      </span>
    );
  const chip = cut.kind === "hesitation" ? `Hesitation ${formatDuration(cut.durationUs)}` : formatDuration(cut.durationUs);
  return (
    <span {...common} className={`tabular cursor-pointer whitespace-nowrap rounded px-1 text-[11px] line-through ${cut.kind === "hesitation" ? "border border-dashed" : "border"} ${selected ? `border-transparent ${look}` : "border-white/15 text-muted hover:bg-raised"}`}>
      {chip}
    </span>
  );
}

/** One paragraph; re-renders only when the current word, the selection, the word being corrected, the zooms, the key words or the takes change. */
const Paragraph = memo(function Paragraph({
  tokens,
  from,
  blocks,
  active,
  lo,
  hi,
  editing,
  onEdited,
  zoomOf,
  marks,
  keyed,
  takes,
  onChoose,
  chooseBlocker,
}: {
  tokens: Token[];
  from: number;
  blocks: Block[];
  active: number;
  lo: number;
  hi: number;
  editing: number;
  onEdited: (text: string | null) => void;
  zoomOf: number[];
  marks: ZoomMark[];
  /** The key word colour of each token from `from` that a caption shows as a key word, else empty, joined by spaces:
   * a string, so an edit that changes no key word does not draw the paragraph again. */
  keyed: string;
  takes: TakeGroup[];
  onChoose: (g: number, k: number) => void;
  /** Why no take can be chosen now, or null. */
  chooseBlocker: string | null;
}) {
  const keys = keyed.split(" ");
  /** The tokens of `run`, with the spaces between them. */
  const tokensOf = ({ from: first, to: last }: Run) => {
    const items = [];
    for (let i = first; i <= last; i++) {
      const t = tokens[i];
      const selected = i >= lo && i <= hi;
      const playing = i === active;
      const mark = zoomOf[i] >= 0 ? marks[zoomOf[i]] : null;
      const key = keys[i - from];
      // The token before belongs to the same suggested zoom.
      const joined = !!mark && i > first && zoomOf[i - 1] === zoomOf[i];
      const spaceSelected = i > lo && i <= hi;
      // Accent text on the accent selection is hard to read, so there the word playing is black on accent.
      const look = selected ? (playing ? "bg-accent text-black" : "bg-accent/30 text-fg") : playing ? "text-accent" : "";
      items.push(
        <Fragment key={i}>
          {/* The space between two selected tokens is filled too, so the selection reads as one band. Before a
              chip it does not break, so a chip never starts a line on its own. */}
          {i > first && (spaceSelected || joined ? <span className={`${spaceSelected ? "bg-accent/30" : ""} ${joined ? MARK : ""}`}>{wraps(t) ? " " : "\u00a0"}</span> : wraps(t) ? " " : "\u00a0")}
          {mark && !joined && (
            <span aria-hidden title={`Suggested zoom, ${zoomLabel(mark.scale)}`} className="tabular mr-1 inline-flex items-center gap-0.5 text-[11px] text-accent">
              <ZoomIn size={11} />
              {zoomLabel(mark.scale)}
            </span>
          )}
          {t.kind === "cut" ? (
            <CutToken t={t} id={optionId(i)} index={i} selected={selected} rounded={`${i === lo ? "rounded-l-sm" : ""} ${i === hi ? "rounded-r-sm" : ""}`} />
          ) : t.kind === "word" && i === editing ? (
            <WordField word={t.text} onDone={onEdited} />
          ) : t.kind === "word" ? (
            <span
              id={optionId(i)}
              data-t={i}
              data-zoom={mark ? zoomOf[i] : undefined}
              role="option"
              aria-selected={selected}
              title={t.original ? `Recognised as “${t.original}”` : undefined}
              aria-description={[mark && `Suggested zoom ${zoomLabel(mark.scale)}`, key && "Key word"].filter(Boolean).join(", ") || undefined}
              style={key ? keyLook(key, selected, playing) : undefined}
              className={`cursor-text ${selected ? `${i === lo ? "rounded-l-sm" : ""} ${i === hi ? "rounded-r-sm" : ""}` : "rounded-sm hover:bg-raised"} ${mark ? MARK : t.original ? "underline decoration-muted decoration-dotted underline-offset-3" : ""} ${look}`}
            >
              {t.text}
            </span>
          ) : t.kind === "sped" ? (
            <span
              id={optionId(i)}
              data-t={i}
              role="option"
              aria-selected={selected}
              aria-label={`Pause sped up ${speedText(t.speed)}, ${formatDuration(t.wasUs)}`}
              title={`Pause sped up ${speedText(t.speed)}: ${formatDuration(t.wasUs)} now plays in ${formatDuration(t.endUs - t.startUs)}. Delete cuts it.`}
              className={`tabular cursor-pointer whitespace-nowrap rounded px-1 py-px text-[11px] ${selected ? look : `bg-raised hover:bg-line ${playing ? "text-accent" : "text-muted"}`}`}
            >
              {/* Inline, so the chip stays on the line of the word before it as a pause's does. */}
              <Gauge size={11} aria-hidden className="mr-0.5 inline align-[-1px]" />
              {speedText(t.speed)}
            </span>
          ) : t.kind === "pause" ? (
            <span
              id={optionId(i)}
              data-t={i}
              role="option"
              aria-selected={selected}
              aria-label={`Pause, ${formatDuration(t.gapUs)}`}
              title={`Pause of ${formatDuration(t.gapUs)}`}
              className={`tabular cursor-pointer whitespace-nowrap rounded px-1 py-px text-[11px] ${selected ? look : `bg-raised hover:bg-line ${playing ? "text-accent" : "text-muted"}`}`}
            >
              {formatDuration(t.gapUs)}
            </span>
          ) : (
            <span
              id={optionId(i)}
              data-t={i}
              role="option"
              aria-selected={selected}
              aria-label={`Hesitation, ${formatDuration(t.endUs - t.startUs)}`}
              title={`Hesitation of ${formatDuration(t.endUs - t.startUs)}, a sound such as “um” or “eee” that is not in the text`}
              className={`tabular cursor-pointer whitespace-nowrap rounded border border-dashed px-1 text-[11px] ${selected ? `border-transparent ${look}` : `border-white/25 hover:bg-raised ${playing ? "text-accent" : "text-muted"}`}`}
            >
              Hesitation {formatDuration(t.endUs - t.startUs)}
            </span>
          )}
        </Fragment>,
      );
    }
    return items;
  };
  return (
    // The timecode has its own column, so wrapped lines start under the text rather than under the time.
    <div data-paragraph className="mb-3 grid grid-cols-[40px_1fr] text-[13px] leading-[22px] text-fg/90">
      <span className="tabular text-[11px] text-muted">{formatTime(tokens[from].startUs, false)}</span>
      <div>
        {blocks.map((block) =>
          "g" in block ? (
            <TakeChoice key={`g${block.rows[0].from}`} block={block} group={takes[block.g]} tokensOf={tokensOf} onChoose={onChoose} blocker={chooseBlocker} />
          ) : (
            <span key={block.from}>{tokensOf(block)}</span>
          ),
        )}
      </div>
    </div>
  );
});

/**
 * A sentence said more than once: a row per take with a radio button that keeps it and cuts the others. The take that
 * stays is checked, or until the others are cut the best one, which says why; the others say what keeps them from it.
 */
function TakeChoice({
  block,
  group,
  tokensOf,
  onChoose,
  blocker,
}: {
  block: TakeRows;
  group: TakeGroup | undefined;
  tokensOf: (run: Run) => ReactNode[];
  onChoose: (g: number, k: number) => void;
  blocker: string | null;
}) {
  const lock = useLockReason();
  if (!group) return null;
  const chosen = group.kept ?? group.best;
  const why = lock ?? blocker;
  return (
    <div role="radiogroup" aria-label={`Takes of “${group.takes[group.best].text}”`} className="my-1 flex flex-col">
      {block.rows.map((row) => {
        const take = group.takes[row.k];
        const best = row.k === group.best;
        const checked = row.k === chosen;
        const stays = row.k === group.kept;
        const issues = takeIssues(take);
        const title = why ?? (stays ? "This take stays" : `Keep take ${row.k + 1} of ${group.takes.length} and cut the others`);
        return (
          <div key={row.k} className="flex items-start gap-2">
            <button
              type="button"
              role="radio"
              aria-checked={checked}
              aria-label={`Take ${row.k + 1} of ${group.takes.length}${best ? `, best: ${group.why}` : issues ? `, ${issues}` : ""}`}
              title={title}
              aria-disabled={why ? true : undefined}
              onKeyDown={(e) => {
                // Space and Enter choose here; the transcript's own keys, such as Space to play, stay out of it.
                if (e.key !== "Tab") e.stopPropagation();
              }}
              onClick={why || stays ? undefined : () => onChoose(block.g, row.k)}
              className={`mt-[4px] grid size-3.5 shrink-0 place-items-center rounded-full ${checked ? "border-[4px] border-accent" : "border-[1.5px] border-subtle hover:border-muted"} ${why ? "cursor-not-allowed opacity-40" : "cursor-pointer"}`}
            />
            <span className="min-w-0">
              {tokensOf(row)}
              {(best || issues) && (
                <span className={`tabular ml-1.5 whitespace-nowrap text-[11px] ${best ? "text-accent" : "text-muted"}`}>{best ? `Best · ${group.why}` : issues}</span>
              )}
            </span>
          </div>
        );
      })}
    </div>
  );
}

/** Same tokens at the same places: only the text of a word changed, so indices still hold. */
const sameShape = (a: Token[], b: Token[]) => a.length === b.length && a.every((t, n) => t.kind === b[n].kind && t.startUs === b[n].startUs);

/**
 * The transcript as text. Click a word to jump there, drag or Shift-click to select a range,
 * triple-click to select its sentence, Delete cuts it from the timeline unless `blocker` says why it cannot. ←/→ move word by word
 * (Shift extends), Esc clears. Double-click a word, or F2 with one word selected, to correct it.
 * K makes the selected words key words in the captions that show them, or plain again.
 */
export function TranscriptText({
  tokens,
  blocker,
  onDelete,
  onCorrect,
  marks,
  captions,
  takes,
  onChoose,
}: {
  tokens: Token[];
  blocker: string | null;
  onDelete: (lo: number, hi: number) => Promise<boolean>;
  /** The view's sentences said more than once, which `tokens` mark (`Token.take`). */
  takes: TakeGroup[];
  /** Keeps take `k` of group `g` and cuts the others. */
  onChoose: (g: number, k: number) => Promise<unknown>;
  /** `i` is the word's index in the view. */
  onCorrect: (i: number, text: string, shown: string) => Promise<boolean>;
  marks?: ZoomMark[] | null;
  /** The caption words said in each token. */
  captions?: CaptionWordRef[][];
}) {
  const [sel, setSel] = useState<Selection | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  // The word as the field opened on it: a transcript refreshed meanwhile may read it otherwise, and
  // the correction must then be refused, not land on the new text.
  const opened = useRef<Token | null>(null);
  // Clicks in the field since it opened: only the first can end the triple-click that opened it.
  const fieldClicks = useRef(0);
  // The token the last double-click was on: the field it opens can wrap away from under the pointer before the third click.
  const doubled = useRef<number | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const dragging = useRef(false);
  const lock = useLockReason();
  // Re-renders when the word playing changes, not on every frame.
  const active = useEditor((s) => tokenAt(tokens, s.timeUs));
  const playing = useEditor((s) => s.playing);
  const paras = useMemo(() => layout(tokens, takeRows(tokens)), [tokens]);
  const choose = useRef(onChoose);
  choose.current = onChoose;
  // A take asked for: a second click before the text shows it chosen asks for nothing.
  const choosing = useRef(false);
  const onChooseTake = useCallback(async (g: number, k: number) => {
    if (choosing.current) return;
    choosing.current = true;
    try {
      await choose.current(g, k);
    } finally {
      choosing.current = false;
    }
  }, []);
  const zooms = marks ?? NO_MARKS;
  // The suggested zoom each token lies in, or -1.
  const zoomOf = useMemo(() => tokens.map((t) => zooms.findIndex((z) => t.startUs >= z.startUs && t.endUs <= z.endUs)), [tokens, zooms]);
  const shownIn = captions ?? NO_CAPTIONS;
  const keyed = useMemo(() => tokens.map((_, i) => shownIn[i]?.find((r) => r.key)?.color ?? ""), [tokens, shownIn]);
  // Fewer tokens can arrive before the effect below clears the selection.
  const live = sel && sel.anchor < tokens.length && sel.focus < tokens.length ? sel : null;
  const lo = live ? Math.min(live.anchor, live.focus) : -1;
  const hi = live ? Math.max(live.anchor, live.focus) : -1;

  // Indices change with the words or the pause length; a corrected word keeps them, and so does a
  // word being corrected.
  const shown = useRef(tokens);
  // Cuts already asked back: a second double-click before the text shows them back asks for nothing.
  const restoring = useRef(new Set<string>());
  useEffect(() => {
    restoring.current.clear();
    if (!sameShape(shown.current, tokens)) {
      setSel(null);
      setEditing(null);
    }
    shown.current = tokens;
  }, [tokens]);

  // A word asked for elsewhere, as the tour asks for the first one: selected and played from, ready for Delete.
  const pick = useWordPick((s) => s.startUs);
  useEffect(() => {
    const i = pick === null ? -1 : tokens.findIndex((t) => t.kind === "word" && t.startUs === pick);
    if (i < 0) return;
    useWordPick.setState({ startUs: null });
    setSel({ anchor: i, focus: i });
    useEditor.getState().seek(tokens[i].startUs);
    box.current?.querySelector(`[data-t="${i}"]`)?.scrollIntoView({ block: "nearest" });
  }, [pick, tokens]);

  // An AI run that starts meanwhile closes the field without saving.
  useEffect(() => {
    if (lock) setEditing(null);
  }, [lock]);

  // Toasts move above the Delete bar while it shows, so an Undo toast never covers Delete.
  const barShown = lo >= 0;
  // The line on how to select more shows only while the text keeps two lines beside it, so in a short panel it never
  // pushes Delete past the panel's edge. Measured with the line counted in, so it does not come and go.
  const hint = useRef<HTMLParagraphElement>(null);
  const [roomy, setRoomy] = useState(true);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setRoomy(el.clientHeight - (hint.current ? 0 : HINT_PX) >= ROOM_PX);
    measure();
    const resized = new ResizeObserver(measure);
    resized.observe(el);
    return () => resized.disconnect();
  }, []);
  const hinted = lo >= 0 && lo === hi && roomy;
  useLayoutEffect(() => {
    const el = bar.current;
    if (!barShown || !el) return;
    const lift = () => useEditor.setState({ toastLift: el.offsetHeight });
    lift();
    const resized = new ResizeObserver(lift);
    resized.observe(el);
    return () => {
      resized.disconnect();
      useEditor.setState({ toastLift: 0 });
    };
  }, [barShown]);

  useEffect(() => {
    if (playing && active >= 0) box.current?.querySelector(`[data-t="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active, playing]);

  const indexAt = (el: EventTarget | null) => {
    const t = el instanceof Element ? el.closest("[data-t]") : null;
    return t ? Number(t.getAttribute("data-t")) : null;
  };
  const seekTo = (i: number) => useEditor.getState().seek(tokens[i].startUs);

  /** Opens the word for correcting, unless the AI is editing: then the notice says so. */
  const startEdit = (i: number) => {
    if (tokens[i]?.kind !== "word") return;
    if (lock) {
      aiLocked();
      return;
    }
    setSel({ anchor: i, focus: i });
    setEditing(i);
    opened.current = tokens[i];
    fieldClicks.current = 0;
  };

  // Stable, so paragraphs without the field do not re-render with each word played.
  const finish = useRef<(text: string | null) => void>(() => {});
  finish.current = (text) => {
    const t = editing === null ? null : opened.current;
    setEditing(null);
    box.current?.focus();
    const typed = text?.trim();
    if (t?.kind === "word" && typed && typed !== t.text) void onCorrect(t.i, typed, t.text);
  };
  const onEdited = useCallback((text: string | null) => finish.current(text), []);

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || e.target instanceof HTMLInputElement) return;
    box.current?.focus();
    const i = indexAt(e.target);
    if (i === null) return;
    e.preventDefault();
    dragging.current = true;
    const stop = () => (dragging.current = false);
    followPointer({ up: stop, cancel: stop });
    if (e.shiftKey && live) setSel({ anchor: live.anchor, focus: i });
    else {
      setSel({ anchor: i, focus: i });
      seekTo(i);
    }
  };

  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (!dragging.current || !live) return;
    const i = indexAt(e.target);
    if (i !== null && i !== live.focus) setSel({ anchor: live.anchor, focus: i });
  };

  /** The third click of a triple-click: the sentence of the word, also when the double-click opened it for correcting. */
  const onClick = (e: MouseEvent<HTMLDivElement>) => {
    const inField = e.target instanceof HTMLInputElement;
    if (inField) fieldClicks.current++;
    if (e.detail !== 3 || (inField && fieldClicks.current > 1)) return;
    const i = doubled.current ?? indexAt(e.target);
    if (i === null) return;
    setEditing(null);
    box.current?.focus();
    const [from, to] = sentenceAt(tokens, i);
    setSel({ anchor: from, focus: to });
    seekTo(from);
  };

  const remove = async () => {
    if (lo >= 0 && (await onDelete(lo, hi))) setSel(null);
  };

  /** Brings the cuts back as one step; while the AI edits, the notice says why not. */
  const restore = async (cuts: Extract<Token, { kind: "cut" }>[]) => {
    if (lock) {
      aiLocked();
      return;
    }
    const asked = distinctCuts(cuts).filter((t) => !restoring.current.has(t.cut.id));
    if (asked.length === 0) return;
    asked.forEach((t) => restoring.current.add(t.cut.id));
    const kinds = new Set(asked.map((t) => t.cut.kind));
    const what = `${cutCount(asked.length, kinds.size === 1 ? asked[0].cut.kind : null)} (${formatDuration(asked.reduce((s, t) => s + t.cut.durationUs, 0))})`;
    if (await restoreCuts(asked.map((t) => t.cut.id), what)) setSel(null);
    else asked.forEach((t) => restoring.current.delete(t.cut.id));
  };

  /** Delete cuts the words and never falls through to deleting the selected timeline clips. */
  const onDeleteKey = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key !== "Delete" && e.key !== "Backspace") return false;
    e.preventDefault();
    e.stopPropagation();
    if (lo >= 0 && uncut.length === 0) useEditor.getState().toast({ kind: "info", text: "Struck-through words are cut already. Restore brings them back (R)." });
    else if (blocker) useEditor.getState().toast({ kind: "info", text: `${blocker}.` });
    else remove();
    return true;
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (onDeleteKey(e)) return;
    if ((e.key === "k" || e.key === "K") && !e.ctrlKey && !e.metaKey && !e.altKey && live) {
      e.preventDefault();
      e.stopPropagation();
      toggleKey();
      return;
    }
    if ((e.key === "r" || e.key === "R") && !e.ctrlKey && !e.metaKey && !e.altKey && struck.length > 0) {
      e.preventDefault();
      e.stopPropagation();
      void restore(struck);
      return;
    }
    const key = e.key;
    if (tokens.length === 0) return;
    if (key === "ArrowRight" || key === "ArrowLeft" || key === "Home" || key === "End") {
      // Word by word here; the playhead's frame keys apply elsewhere.
      e.preventDefault();
      e.stopPropagation();
      const n = tokens.length;
      const from = live?.focus ?? (active >= 0 ? active : key === "ArrowRight" ? -1 : n);
      const to = key === "Home" ? 0 : key === "End" ? n - 1 : Math.max(0, Math.min(n - 1, from + (key === "ArrowRight" ? 1 : -1)));
      setSel(e.shiftKey && live ? { anchor: live.anchor, focus: to } : { anchor: to, focus: to });
      if (!e.shiftKey) seekTo(to);
      box.current?.querySelector(`[data-t="${to}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (key === " ") {
      // Plays without dropping focus, so Delete keeps acting on the words.
      e.preventDefault();
      e.stopPropagation();
      useEditor.getState().togglePlay();
    } else if (key === "F2" && live && lo === hi) {
      e.preventDefault();
      e.stopPropagation();
      startEdit(lo);
    } else if (key === "Escape" && live) {
      e.stopPropagation();
      setSel(null);
    } else if (key === "Enter" && live) {
      e.preventDefault();
      seekTo(live.focus);
    }
  };

  const picked = lo >= 0 ? tokens.slice(lo, hi + 1) : [];
  const under = lo >= 0 ? shownIn.slice(lo, hi + 1).flat() : [];
  // Without captions the bar keeps to Delete; K still says what to do.
  const captioned = shownIn.some((refs) => refs.length > 0);
  const allKey = under.length > 0 && under.every((r) => r.key);
  /** Makes every caption word under the selection key, or plain when all of them are. */
  function toggleKey() {
    if (under.length === 0) useEditor.getState().toast({ kind: "info", text: "No caption shows these words. Generate captions first." });
    else markKeyWords(under, !allKey);
  }
  const struck = distinctCuts(picked.filter((t): t is Extract<Token, { kind: "cut" }> => t.kind === "cut"));
  const uncut = picked.filter((t) => t.kind !== "cut");
  const struckUs = struck.reduce((s, t) => s + t.cut.durationUs, 0);
  const lengthUs = uncut.length > 0 ? uncut[uncut.length - 1].endUs - uncut[0].startUs : struckUs;
  const kinds = new Set(struck.map((t) => t.cut.kind));
  const summary = [uncut.length > 0 ? tokenCounts(uncut) : null, struck.length > 0 ? cutCount(struck.length, kinds.size === 1 ? struck[0].cut.kind : null) : null]
    .filter((p) => p !== null)
    .join(", ");

  return (
    <>
      <div
        ref={box}
        role="listbox"
        aria-label="Transcript"
        aria-multiselectable
        aria-activedescendant={live && editing === null ? optionId(live.focus) : undefined}
        tabIndex={0}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onClick={onClick}
        onDoubleClick={(e) => {
          const i = indexAt(e.target);
          const t = i === null ? null : tokens[i];
          doubled.current = t?.kind === "cut" ? null : i;
          if (t?.kind === "cut") void restore([t]);
          else if (i !== null) startEdit(i);
        }}
        onKeyDown={onKeyDown}
        className="scroll-shown min-h-0 flex-1 overflow-y-auto px-3.5 pt-3 pb-6 focus-visible:-outline-offset-2!"
      >
        {paras.map(({ from, to, blocks }) => (
          <Paragraph
            key={from}
            tokens={tokens}
            from={from}
            blocks={blocks}
            takes={takes}
            onChoose={onChooseTake}
            chooseBlocker={blocker}
            active={active >= from && active < to ? active : -1}
            lo={hi >= from && lo < to ? lo : -1}
            hi={hi >= from && lo < to ? hi : -1}
            editing={editing !== null && editing >= from && editing < to ? editing : -1}
            onEdited={onEdited}
            zoomOf={zoomOf}
            marks={zooms}
            keyed={keyed.slice(from, to).join(" ")}
          />
        ))}
      </div>
      {lo >= 0 && (
        <div ref={bar} className="shrink-0 border-t border-white/[.07] px-3.5 py-2" onKeyDown={onDeleteKey}>
          {hinted && (
            <p ref={hint} className="mb-1.5 truncate text-[12px] text-muted" title={MORE}>
              Drag or Shift-click to select more words
            </p>
          )}
          <div className="flex items-center gap-2">
            <span className="tabular min-w-0 flex-1 truncate text-[12px] text-muted" title={lo === hi ? MORE : `${summary} · ${formatDuration(lengthUs)}`}>
              {summary} · {formatDuration(lengthUs)}
            </span>
            {struck.length > 0 && (
              <Button className="h-7 px-2.5" title="Bring the struck-through words back onto the timeline (R)" onClick={() => void restore(struck)}>
                <RotateCcw size={14} /> Restore
              </Button>
            )}
            {captioned && uncut.length > 0 && (
              <Button
                className="h-7 px-2.5"
                aria-pressed={allKey}
                disabled={under.length === 0}
                disabledReason="No caption shows these words"
                title={allKey ? "Show plain in the captions (K)" : "Show as key words in the captions (K)"}
                style={allKey ? pressedKey(under[0].color) : undefined}
                onClick={toggleKey}
              >
                Key word
              </Button>
            )}
            {uncut.length > 0 && (
              <Button variant="danger" className="h-7" disabled={!!blocker} disabledReason={blocker ?? undefined} title="Cut from the timeline (Delete)" onClick={remove}>
                <Trash2 size={14} /> Delete
              </Button>
            )}
          </div>
        </div>
      )}
    </>
  );
}
