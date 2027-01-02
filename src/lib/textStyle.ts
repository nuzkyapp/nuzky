/** How texts and captions are styled, and the edits that do it. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import { transformAtPlayhead } from "./keyframes";
import { wordsShown } from "./keywords";
import { CAPTION_STYLES, KEYWORD_COLOR, canvasUnit, scaleStyle } from "./presets";
import { isSpeechCaptionTrack } from "./project";
import type { Animation, CaptionPreset, Clip, EditCmd, KeyLine, Keywords, LetterCase, Project, TextPreset, TextShadow, TextStyle, Track } from "./types";

/** What the engine draws when a text has no font set. */
export const DEFAULT_FONT = "Inter";

export const WEIGHT_NAMES: Record<number, string> = {
  100: "Thin",
  200: "Extra Light",
  300: "Light",
  400: "Regular",
  500: "Medium",
  600: "Semibold",
  700: "Bold",
  800: "Extra Bold",
  900: "Black",
};

export const ALL_WEIGHTS = Object.keys(WEIGHT_NAMES).map(Number);

/** The one of the weights `list` drawn for `wanted`: the nearest, the heavier of two as near. */
export const nearestWeight = (list: number[], wanted: number) => (list.length ? list.reduce((a, b) => (Math.abs(b - wanted) <= Math.abs(a - wanted) ? b : a)) : wanted);

export const CASES: { id: LetterCase; short: string; title: string }[] = [
  { id: "none", short: "", title: "As typed" },
  { id: "upper", short: "AB", title: "All caps" },
  { id: "lower", short: "ab", title: "All small letters" },
  { id: "title", short: "Ab", title: "Each word capitalised" },
];

/** CapCut's own shadow, as it starts when turned on. */
export const SHADOW: TextShadow = { color: "#000000", opacity: 0.9, blur: 15, distance: 5, angle: -45 };
/** A box as it starts when turned on: black at 70 %. */
export const BOX = "#000000b3";
/** The word being said, as it is coloured when that is turned on. */
export const HIGHLIGHT = "#ffe14d";

/** The opacity of a `#rrggbbaa` box, 1 for `#rrggbb`. */
export const boxOpacity = (box: string) => (box.length >= 9 ? parseInt(box.slice(7, 9), 16) / 255 : 1);
const withOpacity = (box: string, opacity: number) => box.slice(0, 7) + Math.round(opacity * 255).toString(16).padStart(2, "0");

/** A change to a style, or one worked out from the style as it is when the edit goes out. */
export type StylePatch = Partial<TextStyle> | ((style: TextStyle, scale: number) => Partial<TextStyle>);

/** A function patch also gets the text's `textScale`. */
export function patched(style: TextStyle, patch: StylePatch, scale = 1): TextStyle {
  return { ...style, ...(typeof patch === "function" ? patch(style, scale) : patch) };
}

/** How many times larger than its font size the renderer draws a text at the playhead. */
export function textScale(clip: Clip, timeUs: number): number {
  return transformAtPlayhead(clip, timeUs).scale;
}

/**
 * The sizes a text drawn `scale` times its font size, changed together with texts at `scales`, can be drawn at while every
 * font size stays in the range it always had; `patch` sets one of them. `unit` is the canvas's `canvasUnit`.
 */
export function sizeRange(scale: number, scales: number[], unit: number, maxSize = 300) {
  const ks = [scale, ...scales];
  const max = maxSize * unit * Math.min(...ks);
  const min = Math.min(12 * unit * Math.max(...ks), max);
  const patch = (size: number): StylePatch => (ks.every((k) => k === scale) ? { fontSize: size / scale } : (_, k) => ({ fontSize: size / k }));
  return { min, max, patch };
}

/** Whether the styles `styles`, of which the controls show `style`, differ in something, and which of them have it. */
export function across(style: TextStyle, styles: TextStyle[] = [style]) {
  const json = (v: unknown) => JSON.stringify(v ?? null);
  return {
    differ: (get: (s: TextStyle) => unknown) => styles.some((s) => json(get(s)) !== json(get(style))),
    all: (has: (s: TextStyle) => boolean) => styles.every(has),
    on: (has: (s: TextStyle) => boolean) => ({ checked: styles.every(has), mixed: styles.some(has) && !styles.every(has) }),
  };
}

/** Merged into each shadow as it is when the edit goes out, so quick changes to two of its settings both stick. */
export const shadowPatch =
  (patch: Partial<TextShadow>): StylePatch =>
  (s) =>
    s.shadow ? { shadow: { ...s.shadow, ...patch } } : {};

/** The box in another colour at the opacity it has, or turned on in it. */
export const boxColorPatch =
  (color: string): StylePatch =>
  (s) => ({ background: color.slice(0, 7) + (s.background ?? BOX).slice(7) });

export const boxOpacityPatch =
  (opacity: number): StylePatch =>
  (s) =>
    s.background ? { background: withOpacity(s.background, opacity) } : {};

/** Which words are key words. Manual, `null`, keeps a colour other than the default, so words marked by hand keep it. */
export const keyPickPatch =
  (pick: Keywords["pick"]): StylePatch =>
  (s) => {
    if (pick) return { keywords: { ...s.keywords, color: s.keywords?.color ?? KEYWORD_COLOR, pick } };
    return { keywords: !s.keywords || (!s.keywords.line && s.keywords.color.toLowerCase() === KEYWORD_COLOR) ? null : { ...s.keywords, pick: null } };
  };

export const keyColorPatch =
  (color: string): StylePatch =>
  (s) => ({ keywords: { ...s.keywords, color, pick: s.keywords ? s.keywords.pick : null } });

/** A key word's own line as it starts when turned on. */
export const KEY_LINE: KeyLine = { size: 2, weight: 900, upper: true };
/** What letters sharpen out of when that is turned on. */
export const ARRIVE_FROM = "#e8152e";

/** Letters that sharpen out of `color` and words that fade in are two ways for a text to come in, so each turns the other off. */
export const arriveFromPatch = (color: string) => ({ arriveFrom: color, wordFade: false });
export const wordFadePatch = (on: boolean) => (on ? { wordFade: true, arriveFrom: null } : { wordFade: false });

/** Key words on a line of their own, changed by `patch`, or back in the text with `null`. */
export const keyLinePatch =
  (patch: Partial<KeyLine> | null): StylePatch =>
  (s) => {
    const keywords = s.keywords ?? { color: KEYWORD_COLOR, pick: null };
    return { keywords: { ...keywords, line: patch && { ...KEY_LINE, ...keywords.line, ...patch } } };
  };

/** Whether a word of the captions `clips` was made key or plain by hand. */
export const markedByHand = (clips: Clip[]) => clips.some((c) => c.content.type === "text" && c.content.words?.some((w) => w.marked));

/**
 * Why no word of a karaoke caption lights up, or null when they do: the engine highlights words only
 * while the text is exactly them joined by single spaces or line breaks.
 */
export function unlitReason(clip: Clip, text: string) {
  const words = clip.content.type === "text" ? (clip.content.words ?? []) : [];
  if (words.length === 0) return "This caption has no word timing. Regenerate captions to add it.";
  if (!wordsShown(text, words)) return "Words were added or removed, so none lights up. Regenerate captions to bring it back.";
  return null;
}

/**
 * `preset` over `style`: a preset brings a whole look, but one without its own font or case keeps the text's,
 * so a font, capitals or a number of lines picked separately survive it. The text keeps where it wraps. `unit` is the canvas's `canvasUnit`.
 */
export function presetOver(preset: TextStyle, style: TextStyle, unit: number): TextStyle {
  return { ...scaleStyle(preset, unit), fontFamily: preset.fontFamily ?? style.fontFamily, letterCase: preset.letterCase ?? style.letterCase, maxWidth: style.maxWidth, maxLines: preset.maxLines ?? style.maxLines, evenLines: style.evenLines, language: style.language };
}

/** A text's style: its look, with the animations the style brings; the text keeps its own font when the style has none. */
export function titleCmds(p: TextPreset, clip: Clip, style: TextStyle, unit: number): EditCmd[] {
  const animate = (slot: "in" | "out", animation: Animation | null | undefined): EditCmd[] => (animation ? [{ type: "setAnimation", clipId: clip.id, slot, animation }] : []);
  return [{ type: "updateClip", clipId: clip.id, style: presetOver(p.style, style, unit) }, ...animate("in", p.animIn), ...animate("out", p.animOut)];
}

/** A caption's whole look, which Generate gives every caption: its text style and its animations. */
export type CaptionLook = { style: TextStyle; animIn: Animation | null; animOut: Animation | null };

/** A translation's size beside the speech captions', as Nuzky first makes it (`TRANSLATION_SIZE` in crates/mcp/src/translate.rs). */
const TRANSLATION_SIZE = 0.7;

/** The built-in styles for a captions track: a translation has no spoken words, so none of the styles that light or colour them. */
export const builtInStyles = (translation: boolean) => (translation ? CAPTION_STYLES.filter((s) => !s.style.highlight && !s.style.keywords) : CAPTION_STYLES);

/**
 * `preset` as it goes on a captions track: a translation's stays smaller than the speech over it and has no highlight or
 * key words; a style of the user's own (`own`) keeps its size, saved as it was.
 */
export function forTrack(preset: CaptionPreset, translation: boolean, own: boolean): CaptionPreset {
  if (!translation) return preset;
  return { ...preset, style: { ...(own ? preset.style : scaleStyle(preset.style, TRANSLATION_SIZE)), highlight: null, keywords: null } };
}

/** The edits that give one caption the look, made for 1080p, its style as `presetOver` puts it and its animations. */
export function captionLookEdits(clip: Clip, look: CaptionLook, unit: number): EditCmd[] {
  if (clip.content.type !== "text") return [];
  return [
    { type: "updateClip", clipId: clip.id, style: presetOver(look.style, clip.content.style, unit) },
    { type: "setAnimation", clipId: clip.id, slot: "in", animation: look.animIn },
    { type: "setAnimation", clipId: clip.id, slot: "out", animation: look.animOut },
  ];
}

/** The captions track `trackId`, or the captions of the speech. */
export const captionTrack = (project: Project, trackId?: string) => (trackId ? project.tracks.find((t) => t.id === trackId) : project.tracks.find(isSpeechCaptionTrack));

/** `captionLookEdits` for every caption of the track; with `only`, for the captions it keeps alone. */
export function captionLookCmds(project: Project, look: CaptionLook, trackId?: string, only?: (clip: Clip) => boolean): EditCmd[] | null {
  const unit = canvasUnit(project.canvas);
  return captionTrack(project, trackId)?.clips.flatMap((c) => (only && !only(c) ? [] : captionLookEdits(c, look, unit))) ?? null;
}

/** The edit that changes part of one text's style, keeping the rest. */
export const restyleClip = (clip: Clip, patch: StylePatch, timeUs: number): EditCmd[] =>
  clip.content.type === "text" ? [{ type: "updateClip", clipId: clip.id, style: patched(clip.content.style, patch, textScale(clip, timeUs)) }] : [];

/**
 * The edits that change part of every caption's style, keeping the rest of each. A patch worked out from
 * the style is worked out for each caption, so one shadow setting leaves the rest of each caption's shadow.
 */
export const restyleCaptionEdits = (track: Track, patch: StylePatch, timeUs: number): EditCmd[] =>
  typeof patch !== "function" ? [{ type: "restyleTrack", trackId: track.id, style: patch }] : track.clips.flatMap((c) => restyleClip(c, patch, timeUs));
