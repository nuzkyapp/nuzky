import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ownTransform } from "../../lib/keyframes";
import { create } from "zustand";
import { AlignCenter, AlignLeft, AlignRight, ChevronDown, CircleSlash, RotateCcw } from "lucide-react";
import { LIMITS } from "../../lib/limits";
import { BOX_RADIUS, KEYWORD_COLOR, KEYWORD_PICKS, TEXT_GROUPS, TEXT_PRESETS, isLook, sameStyle, scaleStyle, weightOf } from "../../lib/presets";
import { languageName } from "../../lib/speech";
import { applyCaptionLook, captionLookCmds, editClip, endPreview, showPastEntry, isCaptionTrack, patched, placeCaptions, presetOver, previewHandlers, restyleCaptions, useCanvasUnit, useEditor, useTextScales, type StylePatch } from "../../lib/store";
import type { Animation, CaptionPreset, Clip, EditCmd, LetterCase, Project, TextAlign, TextPreset, TextShadow, TextStyle, Track, Transform } from "../../lib/types";
import { FontPicker } from "../FontPicker";
import { useSpeechLanguage } from "../panel/CaptionLanguages";
import { MyStyles, StyleTile, builtInStyles, forTrack, useMyStyles, useRestyleSource, type Tile } from "./CaptionStyles";
import { ALL_WEIGHTS, DEFAULT_FONT, WEIGHT_NAMES, useFontWeights } from "../../lib/fonts";
import { Button, Checkbox, Chip, ColorInput, Disclosure, LockReason, PictureGrid, ROW_LABEL, Section, Segmented, Slider, TextSwatch, lockedProps, parseNumber, useLockReason } from "../ui";
import { MoreFold } from "./More";
import { captionKeys, keyAsText, markKeyWords } from "../../lib/keywords";

/** Which text folds are open and whether a caption's inspector styles every caption, for this session, wherever they show. */
export const useStyleUi = create<{ more: boolean; position: boolean; allCaptions: boolean; allTitleStyles: boolean; style: boolean }>(() => ({
  more: false,
  position: false,
  allCaptions: true,
  allTitleStyles: false,
  style: true,
}));

/** A label above a full-width control, like the sliders' in the inspector. */
export function FieldRow({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="truncate text-[12px] leading-4 font-medium text-muted">{label}</span>
      {/* A row, so a control that fills it with flex-1 keeps its own height. */}
      <div className="flex">{children}</div>
    </div>
  );
}

const TALLEST_TEXT = 5 * 20 + 2 * 10 + 2;

/**
 * The clip's text. While it has focus the field shows what was typed, not the confirmed project,
 * which arrives a moment later and would move the caret or drop keys typed in between.
 */
function TextField({ clipId, text }: { clipId: string; text: string }) {
  const edit = useEditor((s) => s.edit);
  const [draft, setDraft] = useState<string | null>(null);
  const lock = useLockReason();
  const field = useRef<HTMLTextAreaElement>(null);
  const shown = draft ?? text;
  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight + 2, TALLEST_TEXT)}px`;
  }, [shown]);
  return (
    <textarea
      ref={field}
      aria-label="Text"
      disabled={!!lock}
      title={lock ?? undefined}
      value={shown}
      rows={1}
      onChange={(e) => {
        setDraft(e.target.value);
        edit({ type: "updateClip", clipId, text: e.target.value }, `${clipId}:text`);
      }}
      onBlur={() => setDraft(null)}
      className="min-h-[52px] shrink-0 resize-none rounded-lg border border-white/[.07] bg-well px-3 pt-2.5 pb-5 text-[16px] leading-5 font-bold tracking-[0.03em] text-fg outline-offset-0 focus:border-accent disabled:opacity-40"
    />
  );
}

/**
 * Why no word of a karaoke caption lights up, or null when they do: the engine highlights words only
 * while the text is exactly them joined by single spaces.
 */
function unlitReason(clip: Clip, text: string) {
  const words = clip.content.type === "text" ? (clip.content.words ?? []) : [];
  if (words.length === 0) return "This caption has no word timing. Regenerate captions to add it.";
  if (words.map((w) => w.text).join(" ") !== text) return "Words were added or removed, so none lights up. Regenerate captions to bring it back.";
  return null;
}

const SCOPES = [
  { id: "all", label: "All captions", title: "Style changes go to every caption" },
  { id: "this", label: "This caption", title: "Style changes go to this caption only" },
] as const;

/** Where a caption's style changes go. It only changes what the controls below edit, so it works while the AI edits. */
function ApplyTo() {
  const all = useStyleUi((s) => s.allCaptions);
  return (
    <FieldRow label="Apply style to">
      <div className="min-w-0 flex-1">
        <LockReason.Provider value={null}>
          <Segmented label="Apply style to" value={all ? "all" : "this"} onChange={(id) => useStyleUi.setState({ allCaptions: id === "all" })} options={[...SCOPES]} />
        </LockReason.Provider>
      </div>
    </FieldRow>
  );
}

const textStyles = (clips: Clip[]) => clips.flatMap((c) => (c.content.type === "text" ? [c.content.style] : []));

/**
 * Style tiles use the presets and names of the Text tab, or of the Captions tab for a caption, with the user's own
 * styles under them. A caption's style goes to every caption of its track unless Apply to says This caption; its text
 * is always its own.
 */
export function TextSection({ clip, text, style, caption }: { clip: Clip; text: string; style: TextStyle; caption: boolean }) {
  const all = useStyleUi((s) => s.allCaptions) && caption;
  // The captions of this caption's track, which an agent may have made beside another captions track, or a translation.
  const track = useEditor((s) => (caption ? s.snap?.project.tracks.find((t) => t.clips.some((c) => c.id === clip.id)) : undefined));
  const everyCaption = all && track ? track.clips : null;
  // A translation has no spoken words, so nothing lights up or is a key word in it.
  const spoken = caption && !track?.translation;
  // Built from the latest confirmed style, so two quick changes to different properties both stick.
  const setStyle: SetStyle = everyCaption
    ? (patch, key) => restyleCaptions(patch, `captions:style:${key}`, track?.id)
    : (patch, key) =>
        editClip(clip.id, (c) => (c.content.type === "text" ? { type: "updateClip", clipId: c.id, style: patched(c.content.style, patch) } : null), `${clip.id}:style:${key}`);
  const texts = everyCaption?.filter((c) => c.content.type === "text");
  const styles = texts ? textStyles(texts) : undefined;
  const [scale, ...scales] = useTextScales([clip, ...(texts ?? [])]);
  const unit = useCanvasUnit();
  const unlit = unlitReason(clip, text);
  const timed = clip.content.type === "text" && !!clip.content.words?.length;
  const open = useStyleUi((s) => s.style);
  const more = useStyleUi((s) => s.more);
  return (
    <>
      <TextField clipId={clip.id} text={text} />
      {caption && (
        <Section>
          <CaptionTracks clip={clip} />
          <ApplyTo />
        </Section>
      )}
      <Section title="Style" fold={{ open, onToggle: () => useStyleUi.setState({ style: !open }), summary: styleSummary(style), set: true }}>
        <MainStyle style={style} styles={styles} setStyle={setStyle} unit={unit} scale={scale} scales={texts && scales} />
        {caption ? (
          <CaptionLooks clip={clip} style={style} everyCaption={everyCaption} trackId={track?.id} translation={!spoken} unit={unit} />
        ) : (
          <TitleLooks clip={clip} style={style} unit={unit} />
        )}
      </Section>
      {spoken && (
        <Section title="Karaoke">
          <HighlightRows style={style} styles={styles} setStyle={setStyle} />
          {style.highlight && unlitReason(clip, text) && <p className="text-[12px] text-muted">{unlitReason(clip, text)}</p>}
        </Section>
      )}
      {spoken && (
        <Section title="Key words">
          <KeywordRows style={style} styles={styles} setStyle={setStyle} clips={everyCaption ?? [clip]} />
          {/* Without word timing, as captions brought from CapCut, the line shows only once a pick is on. */}
          {unlit ? (timed || !!style.keywords?.pick) && <p className="text-[12px] text-muted">{unlit}</p> : <WordMarks clip={clip} />}
        </Section>
      )}
      {everyCaption && <CaptionPosition clips={everyCaption} trackId={track?.id} title="Position of all captions" />}
      <MoreFold title="More style" summary={MORE_SUMMARY} open={more} onToggle={() => useStyleUi.setState({ more: !more })}>
        <Section>
          <MoreStyle style={style} styles={styles} setStyle={setStyle} unit={unit} />
        </Section>
      </MoreFold>
    </>
  );
}

const MORE_SUMMARY = "Outline, box, shadow, spacing, alignment";

function styleSummary(style: TextStyle) {
  return `${style.fontFamily || DEFAULT_FONT} ${WEIGHT_NAMES[weightOf(style)] ?? ""}`.trim();
}

/** A text's style: its look, with the animations the style brings; the text keeps its own font when the style has none. */
function titleCmds(p: TextPreset, clip: Clip, style: TextStyle, unit: number): EditCmd[] {
  const animate = (slot: "in" | "out", animation: Animation | null | undefined): EditCmd[] => (animation ? [{ type: "setAnimation", clipId: clip.id, slot, animation }] : []);
  return [{ type: "updateClip", clipId: clip.id, style: presetOver(p.style, style, unit) }, ...animate("in", p.animIn), ...animate("out", p.animOut)];
}

/**
 * The Text tab's styles for a text that is not a caption: the first group, and the text's own style when it is in
 * another, until Show all lists every group. Pointing at a tile draws the text in it in the preview.
 */
function TitleLooks({ clip, style, unit }: { clip: Clip; style: TextStyle; unit: number }) {
  const edit = useEditor((s) => s.edit);
  const all = useStyleUi((s) => s.allTitleStyles);
  useEffect(() => endPreview, []);
  const current = TEXT_PRESETS.find((p) => sameStyle(p.style, style, unit));
  const tile = (p: TextPreset) => {
    const cmds = titleCmds(p, clip, style, unit);
    return <LookTile key={p.name} preset={p} selected={p === current} onApply={() => void edit(cmds).then((done) => done && showPastEntry(clip.startUs, p.animIn))} preview={cmds} />;
  };
  const quick = QUICK_LOOKS.map((name) => TEXT_PRESETS.find((p) => p.name === name)).filter((p): p is TextPreset => !!p);
  const shown = current && !quick.includes(current) ? [...quick.slice(0, -1), current] : quick;
  return (
    <>
      {all ? (
        TEXT_GROUPS.map((g) => (
          <div key={g.name} role="group" aria-label={g.name} className="flex flex-col gap-1.5">
            <span className="text-[12px] text-muted">{g.name}</span>
            <div className="grid grid-cols-4 gap-2">{g.presets.map(tile)}</div>
          </div>
        ))
      ) : (
        <div className="grid grid-cols-4 gap-2">{shown.map(tile)}</div>
      )}
      {/* It only changes what the list shows, so it stays open while an agent edits. */}
      <LockReason.Provider value={null}>
        <Button variant="ghost" className="h-7 w-full text-[12px] text-accent! hover:text-accent!" aria-expanded={all} onClick={() => useStyleUi.setState({ allTitleStyles: !all })}>
          {all ? "Show fewer styles" : `Show all ${TEXT_PRESETS.length} styles`}
        </Button>
      </LockReason.Provider>
    </>
  );
}

const QUICK_LOOKS = ["Title", "Yellow", "Tall", "Label"];

function LookTile({ preset, selected, onApply, preview }: { preset: TextPreset; selected: boolean; onApply: () => void; preview: EditCmd[] }) {
  const lock = useLockReason();
  const shown = previewHandlers(lock ? null : preview);
  return (
    <button
      type="button"
      aria-pressed={selected}
      title={lock ?? `Apply ${preset.name} style`}
      aria-disabled={lock ? true : undefined}
      onClick={lock ? undefined : onApply}
      {...shown}
      className={`flex h-12 min-w-0 items-center justify-center overflow-hidden rounded-lg border transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed ${
        selected ? "border-[1.5px] border-accent bg-white/[.06]" : "border-white/[.06] bg-white/[.04] enabled:hover:border-white/25 aria-disabled:hover:border-white/[.06]"
      }`}
    >
      <TextSwatch style={{ ...preset.style, fontSize: 25, letterCase: "none" }} label="Aa" size={25} />
    </button>
  );
}

/**
 * A caption's style tiles, the built-in ones and the user's own, as the Captions tab offers them for its track: on All
 * captions a tile gives every caption of the track its look, animations included, else the selected caption alone.
 */
function CaptionLooks({
  clip,
  style,
  everyCaption,
  trackId,
  translation,
  unit,
}: {
  clip: Clip;
  style: TextStyle;
  everyCaption: Clip[] | null;
  trackId?: string;
  translation: boolean;
  unit: number;
}) {
  const edit = useEditor((s) => s.edit);
  const lock = useLockReason();
  const mine = useMyStyles();
  useEffect(() => endPreview, []);
  const captionLook = (look: CaptionPreset) => ({ style: look.style, animIn: look.animIn ?? null, animOut: look.animOut ?? null });
  const animate = (slot: "in" | "out", animation: Animation | null | undefined): EditCmd => ({ type: "setAnimation", clipId: clip.id, slot, animation: animation ?? null });
  const thisCaption = (look: CaptionPreset): EditCmd[] => [{ type: "updateClip", clipId: clip.id, style: presetOver(look.style, style, unit) }, animate("in", look.animIn), animate("out", look.animOut)];
  const apply = (look: CaptionPreset) => (everyCaption ? void applyCaptionLook(captionLook(look), look.name, trackId) : edit(thisCaption(look)));
  // What a tile under the pointer draws in the preview: the edits its click makes.
  const preview = (look: CaptionPreset) => (everyCaption ? (project: Project) => captionLookCmds(project, captionLook(look), trackId) : thisCaption(look));
  const restyled = useRestyleSource(clip);
  // Only the captions the tile plays need the look: the edits for the others would only slow drawing it down.
  const tileCmds = (look: CaptionPreset) => (project: Project, from: number, until: number) =>
    everyCaption ? captionLookCmds(project, captionLook(look), trackId, (c) => c.startUs < until && c.startUs + c.durationUs > from) : thisCaption(look);
  const tile: Tile = (original, own) => {
    const look = forTrack(original, translation, !!own);
    const current = (everyCaption ?? [clip]).every((c) => c.content.type === "text" && isLook(look, c.content.style, c.animIn, c.animOut, unit));
    return (
      <StyleTile
        key={original.name}
        preset={look}
        source={restyled(captionLook(look), everyCaption ? "all" : "this", tileCmds(look))}
        current={current}
        disabled={!!lock}
        title={lock ?? (everyCaption ? `Apply ${look.name} to all captions` : `Apply ${look.name} style`)}
        onApply={() => apply(look)}
        preview={preview(look)}
        own={own}
      />
    );
  };
  return (
    <>
      <PictureGrid>{builtInStyles(translation).map((p) => tile(p))}</PictureGrid>
      {/* Saved like the built-in ones, for 1080p, so a style looks the same on any canvas. */}
      <MyStyles look={{ style: scaleStyle(style, 1 / unit), animIn: clip.animIn ?? null, animOut: clip.animOut ?? null }} mine={mine} tile={tile} />
    </>
  );
}

/**
 * Which captions the inspector shows, while the project has more than one track of them, such as the speech's and its
 * English translation. Picking another selects that track's caption on screen when this one starts, else the one
 * starting nearest it. It only changes the selection, so it works while the AI edits.
 */
function CaptionTracks({ clip }: { clip: Clip }) {
  const tracks = useEditor((s) => s.snap?.project.tracks);
  const captions = (tracks ?? []).filter((t) => isCaptionTrack(t) && t.clips.length > 0);
  if (captions.length < 2) return null;
  return <CaptionTrackPicker clip={clip} tracks={captions} />;
}

function CaptionTrackPicker({ clip, tracks }: { clip: Clip; tracks: Track[] }) {
  const speech = tracks.filter((t) => !t.translation);
  const language = useSpeechLanguage(speech[0]) ?? "Captions";
  const name = (t: Track) => (t.translation ? languageName(t.translation) : speech.indexOf(t) > 0 ? `${language} ${speech.indexOf(t) + 1}` : language);
  const current = tracks.find((t) => t.clips.some((c) => c.id === clip.id))?.id ?? null;
  const pick = (id: string) => {
    const to = tracks.find((t) => t.id === id)?.clips;
    if (!to?.length || id === current) return;
    const at = clip.startUs;
    const shown = to.find((c) => c.startUs <= at && at < c.startUs + c.durationUs);
    const next = shown ?? to.reduce((a, b) => (Math.abs(b.startUs - at) < Math.abs(a.startUs - at) ? b : a));
    useEditor.getState().select([next.id]);
    // The inspector shows the other caption anew; the keyboard stays on the choice that showed it.
    window.setTimeout(() => document.querySelector<HTMLElement>(`aside[aria-label=Inspector] [role=group][aria-label=Language] [data-seg="${CSS.escape(id)}"]`)?.focus(), 0);
  };
  return (
    <FieldRow label="Language">
      <div className="min-w-0 flex-1">
        <LockReason.Provider value={null}>
          <Segmented label="Language" value={current} onChange={pick} options={tracks.map((t) => ({ id: t.id, label: name(t), title: `Show the ${name(t)} captions` }))} />
        </LockReason.Provider>
      </div>
    </FieldRow>
  );
}

export type SetStyle = (patch: StylePatch, key: string) => void;

/** `styles`: every text the controls change, `style` being the one they show; a dash shows where they differ. */
/** `unit` is the canvas's `canvasUnit`: sizes are canvas pixels, and the size and outline sliders reach as far on the picture at any resolution. */
/** `scale` is the shown text's `textScale` and `scales` those of `styles`, so Size shows and sets the size each text is drawn at. */
type StyleProps = { style: TextStyle; styles?: TextStyle[]; setStyle: SetStyle; unit?: number; scale?: number; scales?: number[] };

function across(style: TextStyle, styles: TextStyle[] = [style]) {
  const json = (v: unknown) => JSON.stringify(v ?? null);
  return {
    differ: (get: (s: TextStyle) => unknown) => styles.some((s) => json(get(s)) !== json(get(style))),
    all: (has: (s: TextStyle) => boolean) => styles.every(has),
    on: (has: (s: TextStyle) => boolean) => ({ checked: styles.every(has), mixed: styles.some(has) && !styles.every(has) }),
  };
}

/** What a text needs most, then the rest folded under More style. */
export function StyleSection({ style, styles, setStyle, unit, scale, scales, maxSize = 300 }: StyleProps & { maxSize?: number }) {
  return (
    <>
      <Section title="Style">
        <MainStyle style={style} styles={styles} setStyle={setStyle} unit={unit} scale={scale} scales={scales} maxSize={maxSize} />
      </Section>
      <MoreStyleFold style={style} styles={styles} setStyle={setStyle} unit={unit} />
    </>
  );
}

const CASES: { id: LetterCase; label: React.ReactNode; title: string }[] = [
  {
    id: "none",
    label: (
      <span className="flex items-center justify-center">
        <CircleSlash size={14} aria-hidden />
        <span className="sr-only">As typed</span>
      </span>
    ),
    title: "As typed",
  },
  { id: "upper", label: "AB", title: "All caps" },
  { id: "lower", label: "ab", title: "All small letters" },
  { id: "title", label: "Ab", title: "Each word capitalised" },
];

/** Font, size, colour and case: what a text needs most. */
export function MainStyle({ style, styles, setStyle, unit = 1, scale = 1, scales, maxSize = 300 }: StyleProps & { maxSize?: number }) {
  const { differ } = across(style, styles);
  const drawn = (s: TextStyle, k: number) => Math.round(s.fontSize * k * 100);
  const sizeMixed = scales ? (styles ?? [style]).some((s, i) => drawn(s, scales[i]) !== drawn(style, scale)) : differ((s) => s.fontSize);
  // Sizes every edited text can draw at while its font size stays in the range it always had.
  const ks = [scale, ...(scales ?? [])];
  const sizeMax = maxSize * unit * Math.min(...ks);
  const sizeMin = Math.min(12 * unit * Math.max(...ks), sizeMax);
  const setSize = (v: number) => setStyle(ks.every((k) => k === scale) ? { fontSize: v / scale } : (_, k) => ({ fontSize: v / k }), "size");
  return (
    <>
      <FieldRow label="Font">
        <div className="flex min-w-0 flex-1 gap-2">
          <FontPicker value={style.fontFamily} weight={weightOf(style)} mixed={differ((s) => s.fontFamily)} onChange={(fontFamily) => setStyle({ fontFamily }, "font")} />
          <WeightSelect style={style} mixed={differ(weightOf)} fonts={differ((s) => s.fontFamily)} onChange={(fontWeight) => setStyle({ fontWeight, bold: fontWeight >= 600 }, "weight")} />
        </div>
      </FieldRow>
      <Slider label="Size" stacked mixed={sizeMixed} value={style.fontSize * scale} min={sizeMin} max={sizeMax} step={1} format={(v) => String(Math.round(v))} onChange={setSize} />
      <ColorInput label="Color" mixed={differ((s) => s.color)} value={style.color} onChange={(v) => setStyle({ color: v }, "color")} />
      <div className="flex min-h-[26px] items-center gap-2">
        <span data-row-label className={`${ROW_LABEL} text-muted`}>
          Case
        </span>
        <div className="min-w-0 flex-1">
          <Segmented label="Case" value={differ((s) => s.letterCase ?? "none") ? null : (style.letterCase ?? "none")} onChange={(letterCase) => setStyle({ letterCase }, "case")} options={CASES} />
        </div>
      </div>
    </>
  );
}

/**
 * The weights the text's font has, each named; the engine draws a weight the font lacks as its nearest one. Until
 * the project confirms a pick the menu shows the pick, so arrow keys pressed quickly each move one step on.
 */
function WeightSelect({ style, mixed, fonts, onChange }: { style: TextStyle; mixed: boolean; /** The texts have different fonts. */ fonts: boolean; onChange: (weight: number) => void }) {
  const lock = useLockReason();
  const own = useFontWeights(style.fontFamily);
  // Each text draws the weight nearest the pick that its own font has.
  const list = fonts ? ALL_WEIGHTS : own;
  const [draft, setDraft] = useState<number | null>(null);
  const confirmed = weightOf(style);
  if (draft !== null && draft === confirmed && !mixed) setDraft(null);
  const wanted = draft ?? confirmed;
  const shown = list?.length ? list.reduce((a, b) => (Math.abs(b - wanted) <= Math.abs(a - wanted) ? b : a)) : wanted;
  const single = list?.length === 1 ? `${style.fontFamily || DEFAULT_FONT} has only one weight` : null;
  return (
    <div className="w-[104px] shrink-0">
      <span className="relative flex has-[:disabled]:opacity-40">
        <select
          aria-label="Weight"
          disabled={!!lock || !list || !!single}
          title={lock ?? single ?? undefined}
          value={mixed && draft === null ? "" : shown}
          onChange={(e) => {
            setDraft(Number(e.target.value));
            onChange(Number(e.target.value));
          }}
          onBlur={() => setDraft(null)}
          className="h-7 min-w-0 flex-1 appearance-none rounded-lg bg-white/[.05] pr-7 pl-2.5 text-[13px] text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] transition-colors duration-[120ms] ease-out enabled:hover:bg-white/[.08] disabled:cursor-not-allowed"
        >
          {mixed && draft === null && (
            <option value="" disabled>
              —
            </option>
          )}
          {(list ?? [shown]).map((w) => (
            <option key={w} value={w}>
              {WEIGHT_NAMES[w] ?? w}
            </option>
          ))}
        </select>
        <ChevronDown size={14} aria-hidden className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 text-muted" />
      </span>
    </div>
  );
}

/** A caption's karaoke: the word being said in its own colour. */
export function HighlightRows({ style, styles, setStyle }: StyleProps) {
  const { differ, all, on } = across(style, styles);
  return (
    <>
      <Checkbox label="Highlight spoken word" {...on((s) => !!s.highlight)} onChange={(v) => setStyle((s) => ({ highlight: v ? (s.highlight ?? "#ffe14d") : null }), "highlight")} />
      {all((s) => !!s.highlight) && <ColorInput label="Highlight color" mixed={differ((s) => s.highlight)} value={style.highlight ?? "#ffe14d"} onChange={(highlight) => setStyle({ highlight }, "highlightColor")} />}
    </>
  );
}

/**
 * Which words of a caption are key, and their colour. Manual keeps a colour other than the default, so words marked by
 * hand in `clips` keep it; the colour shows while a pick is on or such a word is there.
 */
export function KeywordRows({ style, styles, setStyle, clips }: StyleProps & { clips?: Clip[] }) {
  const { differ, all } = across(style, styles);
  const pick = differ((s) => s.keywords?.pick ?? "off") ? null : (style.keywords?.pick ?? "off");
  const marked = !!clips?.some((c) => c.content.type === "text" && c.content.words?.some((w) => w.marked));
  const manual = (s: TextStyle) => (!s.keywords || s.keywords.color.toLowerCase() === KEYWORD_COLOR ? null : { ...s.keywords, pick: null });
  return (
    <>
      <Segmented
        label="Key words"
        value={pick}
        onChange={(id) => setStyle((s) => ({ keywords: id === "off" ? manual(s) : { color: s.keywords?.color ?? KEYWORD_COLOR, pick: id } }), "keywords")}
        options={KEYWORD_PICKS}
        compact
      />
      {(all((s) => !!s.keywords?.pick) || marked) && (
        <ColorInput
          label="Key word color"
          mixed={differ((s) => s.keywords?.color ?? KEYWORD_COLOR)}
          value={style.keywords?.color ?? KEYWORD_COLOR}
          onChange={(color) => setStyle((s) => ({ keywords: { color, pick: s.keywords ? s.keywords.pick : null } }), "keywordColor")}
        />
      )}
    </>
  );
}

/** The caption's words: clicking one makes it a key word or plain again, whatever the pick above says. */
function WordMarks({ clip }: { clip: Clip }) {
  const lock = useLockReason();
  const keys = captionKeys(clip);
  if (!keys) return null;
  return (
    <FieldRow label="Mark words">
      <div role="group" aria-label="Key words of this caption" className="flex min-w-0 flex-1 flex-wrap gap-1.5">
        {keys.words.map((w, i) => {
          const ref = keys.refs[i];
          return (
            <Chip
              key={i}
              pressed={ref.key}
              tint={keys.color}
              title={ref.key ? `Make “${w.text}” plain` : `Make “${w.text}” a key word`}
              onClick={() => markKeyWords([ref], !ref.key)}
              style={ref.key && keyAsText(keys.color) ? { color: keys.color } : undefined}
              className="max-w-full truncate"
              {...lockedProps(lock)}
            >
              {w.text}
            </Chip>
          );
        })}
      </div>
    </FieldRow>
  );
}

/** More style, folded until someone opens it, and open wherever it shows once they have. */
export function MoreStyleFold({ flush, ...props }: StyleProps & { flush?: boolean }) {
  const open = useStyleUi((s) => s.more);
  return (
    <Disclosure title="More style" summary={MORE_SUMMARY} open={open} onToggle={() => useStyleUi.setState({ more: !open })} flush={flush}>
      <MoreStyle {...props} />
    </Disclosure>
  );
}

const ALIGNS: { id: TextAlign; label: React.ReactNode; title: string }[] = [
  { id: "left", label: <AlignIcon icon={AlignLeft} name="Left" />, title: "Align left" },
  { id: "center", label: <AlignIcon icon={AlignCenter} name="Center" />, title: "Center" },
  { id: "right", label: <AlignIcon icon={AlignRight} name="Right" />, title: "Align right" },
];

function AlignIcon({ icon: Icon, name }: { icon: typeof AlignLeft; name: string }) {
  return (
    <span className="flex items-center justify-center">
      <Icon size={14} aria-hidden />
      <span className="sr-only">{name}</span>
    </span>
  );
}

/** CapCut's own shadow, as it starts when turned on. */
const SHADOW: TextShadow = { color: "#000000", opacity: 0.9, blur: 15, distance: 5, angle: -45 };
/** A box as it starts when turned on: black at 70 %. */
const BOX = "#000000b3";

const percent = (v: number) => String(Math.round(v));
const degrees = (s: string) => ((((parseNumber(s) + 180) % 360) + 360) % 360) - 180;
/** The opacity of a `#rrggbbaa` box, 1 for `#rrggbb`. */
const boxOpacity = (box: string) => (box.length >= 9 ? parseInt(box.slice(7, 9), 16) / 255 : 1);
const withOpacity = (box: string, opacity: number) => box.slice(0, 7) + Math.round(opacity * 255).toString(16).padStart(2, "0");

export function MoreStyle({ style, styles, setStyle, unit = 1 }: StyleProps) {
  const { differ, all, on } = across(style, styles);
  const shadow = all((s) => !!s.shadow) ? style.shadow : null;
  // Merged into each shadow as it is when the edit goes out, so quick changes to two of its settings both stick.
  const setShadow = (patch: Partial<TextShadow>, key: string) => setStyle((s) => (s.shadow ? { shadow: { ...s.shadow, ...patch } } : {}), key);
  const shadowDiffers = (k: keyof TextShadow) => differ((s) => s.shadow?.[k]);
  const box = all((s) => s.background !== null) ? (style.background ?? BOX) : null;
  return (
    <>
      <Slider label="Letter spacing" mixed={differ((s) => s.letterSpacing ?? 0)} value={(style.letterSpacing ?? 0) * 100} min={-50} max={200} step={1} unit="%" format={percent} onChange={(v) => setStyle({ letterSpacing: v / 100 }, "letterSpacing")} />
      <Slider label="Line spacing" mixed={differ((s) => s.lineSpacing ?? 0)} value={(style.lineSpacing ?? 0) * 100} min={-60} max={300} step={1} unit="%" format={percent} onChange={(v) => setStyle({ lineSpacing: v / 100 }, "lineSpacing")} />
      <FieldRow label="Alignment">
        <div className="min-w-0 flex-1">
          <Segmented label="Alignment" value={differ((s) => s.align ?? "center") ? null : (style.align ?? "center")} onChange={(align) => setStyle({ align }, "align")} options={ALIGNS} />
        </div>
      </FieldRow>
      <Slider label="Outline" mixed={differ((s) => s.strokeWidth)} value={style.strokeWidth} min={0} max={20 * unit} step={0.5} format={(v) => v.toFixed(1)} onChange={(v) => setStyle({ strokeWidth: v }, "stroke")} />
      {all((s) => s.strokeWidth > 0) && <ColorInput label="Outline color" mixed={differ((s) => s.strokeColor)} value={style.strokeColor} onChange={(v) => setStyle({ strokeColor: v }, "strokeColor")} />}
      <Checkbox label="Background box" {...on((s) => s.background !== null)} onChange={(v) => setStyle((s) => ({ background: v ? (s.background ?? BOX) : null }), "bg")} />
      {box && (
        <>
          <ColorInput label="Box color" mixed={differ((s) => s.background?.slice(0, 7))} value={box} onChange={(v) => setStyle((s) => ({ background: v.slice(0, 7) + (s.background ?? "").slice(7) }), "bgColor")} />
          <div className="grid grid-cols-2 gap-2">
            <div className="min-w-0">
              <Slider label="Box opacity" narrow mixed={differ((s) => s.background && Math.round(boxOpacity(s.background) * 100))} value={boxOpacity(box) * 100} min={0} max={100} step={1} unit="%" format={percent} onChange={(v) => setStyle((s) => (s.background ? { background: withOpacity(s.background, v / 100) } : {}), "bgOpacity")} />
            </div>
            <div className="min-w-0">
              <Slider label="Corners" name="Box corners" narrow mixed={differ((s) => s.boxRadius ?? BOX_RADIUS)} value={(style.boxRadius ?? BOX_RADIUS) * 100} min={0} max={100} step={1} unit="%" format={percent} onChange={(v) => setStyle({ boxRadius: v / 100 }, "boxRadius")} />
            </div>
          </div>
        </>
      )}
      <Checkbox label="Shadow" {...on((s) => !!s.shadow)} onChange={(v) => setStyle((s) => ({ shadow: v ? (s.shadow ?? SHADOW) : null }), "shadow")} />
      {shadow && (
        <>
          <ColorInput label="Color" name="Shadow color" mixed={shadowDiffers("color")} value={shadow.color} onChange={(color) => setShadow({ color }, "shadowColor")} />
          {/* A cell each, so stacked sliders' pull towards the one above leaves these rows level. */}
          <div className="grid grid-cols-2 gap-2">
            <div className="min-w-0">
              <Slider label="Opacity" name="Shadow opacity" narrow mixed={shadowDiffers("opacity")} value={shadow.opacity * 100} min={0} max={100} step={1} unit="%" format={percent} onChange={(v) => setShadow({ opacity: v / 100 }, "shadowOpacity")} />
            </div>
            <div className="min-w-0">
              <Slider label="Blur" name="Shadow blur" narrow mixed={shadowDiffers("blur")} value={shadow.blur} min={0} max={100} step={1} unit="%" format={percent} onChange={(blur) => setShadow({ blur }, "shadowBlur")} />
            </div>
            <div className="min-w-0">
              <Slider label="Distance" name="Shadow distance" narrow mixed={shadowDiffers("distance")} value={shadow.distance} min={0} max={100} step={1} format={percent} onChange={(distance) => setShadow({ distance }, "shadowDistance")} />
            </div>
            <div className="min-w-0">
              <Slider label="Angle" name="Shadow angle" narrow mixed={shadowDiffers("angle")} value={shadow.angle} min={-180} max={180} step={1} unit="°" format={percent} parse={degrees} onChange={(angle) => setShadow({ angle }, "shadowAngle")} />
            </div>
          </div>
        </>
      )}
    </>
  );
}

const PLACE = ["x", "y", "scale", "rotation", "opacity"] as const;

/**
 * Where every caption sits, folded until someone opens it. A caption with keyframes keeps its own motion, as
 * the engine leaves it; the values shown are those of the captions without.
 */
export function CaptionPosition({ clips, trackId, title = "Position", flush }: { clips: Clip[]; trackId?: string; title?: string; flush?: boolean }) {
  const open = useStyleUi((s) => s.position);
  const free = clips.filter((c) => c.keyframes.length === 0);
  const keyed = clips.length - free.length;
  const field = (k: (typeof PLACE)[number]) => {
    const values = free.map((c) => ownTransform(c)[k]);
    return { value: values[0] ?? 0, mixed: values.some((v) => Math.abs(v - values[0]) > 1e-4) };
  };
  const set = (patch: Partial<Omit<Transform, "crop" | "mask">>, key: string) => placeCaptions(patch, `captions:place:${key}`, trackId);
  const none = free.length === 0;
  const why = none ? "Every caption has keyframes, which decide where it is" : undefined;
  const [x, y, scale, rotation, opacity] = PLACE.map(field);
  return (
    <Disclosure
      title={title}
      summary="Scale, position, rotation, opacity"
      open={open}
      onToggle={() => useStyleUi.setState({ position: !open })}
      flush={flush}
    >
      {keyed > 0 && !none && <p className="-mt-1 text-[12px] text-muted">{`${keyed} ${keyed === 1 ? "caption" : "captions"} with keyframes keep their own position.`}</p>}
      <Slider label="Scale" disabled={none} title={why} mixed={scale.mixed} value={scale.value * 100} min={10} max={400} step={1} unit="%" format={percent} onChange={(v) => set({ scale: v / 100 }, "scale")} />
      <Slider label="Position X" disabled={none} title={why} mixed={x.mixed} value={x.value * 100} min={-100} max={100} step={0.5} unit="%" format={(v) => v.toFixed(1)} onChange={(v) => set({ x: v / 100 }, "x")} />
      <Slider label="Position Y" disabled={none} title={why} mixed={y.mixed} value={y.value * 100} min={-100} max={100} step={0.5} unit="%" format={(v) => v.toFixed(1)} onChange={(v) => set({ y: v / 100 }, "y")} />
      <Slider label="Rotation" disabled={none} title={why} mixed={rotation.mixed} value={rotation.value} min={-180} max={180} step={1} unit="°" format={percent} onChange={(v) => set({ rotation: v }, "rotation")} />
      <Slider label="Opacity" disabled={none} title={why} mixed={opacity.mixed} value={opacity.value * 100} min={0} max={100} step={1} unit="%" format={percent} onChange={(v) => set({ opacity: v / 100 }, "opacity")} />
      <Button variant="ghost" className="h-7 self-start px-2 text-[12px]" disabled={none} disabledReason={why} onClick={() => set({ x: 0, y: LIMITS.captionY, scale: 1, rotation: 0, opacity: 1 }, "reset")}>
        <RotateCcw size={13} /> Reset
      </Button>
    </Disclosure>
  );
}
