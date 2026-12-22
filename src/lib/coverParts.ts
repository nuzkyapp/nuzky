import presets from "../../assets/presets/thumbnails.json";
import { DEFAULT_TRANSFORM } from "./presets";
import { projectDuration } from "./project";
import { US } from "./time";
import type { Asset, CoverCandidate, Project, TextStyle, Thumbnail, ThumbnailBackground, ThumbnailFormat, ThumbnailText, Transform } from "./types";

// What covers start with and where their parts go, without the app around them: the phone's cover editor
// (mobile/app/cover.tsx) uses these too, so nothing here may reach for Tauri, the page or the store.

export const COVER_FORMATS: { id: ThumbnailFormat; label: string; short: string; noun: string; width: number; height: number }[] = [
  { id: "cover_9x16", label: "9:16 Cover", short: "9:16", noun: "cover", width: 1080, height: 1920 },
  { id: "youtube_16x9", label: "16:9 YouTube", short: "16:9", noun: "YouTube thumbnail", width: 1280, height: 720 },
];

export const coverFormat = (id: ThumbnailFormat) => COVER_FORMATS.find((f) => f.id === id)!;

/** Text looks for covers, shared with the engine's agents (assets/presets/thumbnails.json). Unlike text presets they carry their font. */
export const COVER_PRESETS: { name: string; behind: boolean; style: TextStyle }[] = presets;
/** The look a new text starts in: in front it reads over any picture. */
const OUTLINED = COVER_PRESETS.find((p) => p.name === "Outlined")!;

/** The most images a cover takes, as the engine allows. */
export const MAX_OVERLAYS = 10;

/** The largest size a cover's text is drawn at, in thumbnail pixels. */
export const maxTextSize = (format: ThumbnailFormat) => (format === "cover_9x16" ? 400 : 300);

/** A text the person covers more of than this gets a warning: the hook should still read at a glance. */
export const COVERED_TOO_MUCH = 0.3;

export function thumbnailOf(project: Project | undefined, format: ThumbnailFormat): Thumbnail | undefined {
  return project?.thumbnails?.find((t) => t.format === format);
}

export const otherFormat = (format: ThumbnailFormat): ThumbnailFormat => (format === "cover_9x16" ? "youtube_16x9" : "cover_9x16");

/** The cover the editor opens on: the 9:16 one, or the YouTube one when only it exists. */
export const firstFormat = (project: Project | undefined): ThumbnailFormat =>
  thumbnailOf(project, "cover_9x16") || !thumbnailOf(project, "youtube_16x9") ? "cover_9x16" : "youtube_16x9";

/** The last frame time a cover can have: the frame shown when the playhead rests on the end. */
export const lastCoverFrame = (project: Project) => Math.max(0, projectDuration(project) - Math.ceil(US / project.canvas.fps));

/** Whether the cover's frame was cut out of the video, so there is none to draw until another is chosen. */
export const frameGone = (project: Project, cover: Thumbnail) => !cover.image && cover.timeUs >= projectDuration(project);

/** The frame a cover at the playhead `timeUs` takes, for the draft shown and the cover made from it alike. */
export const frameAt = (project: Project, timeUs: number) => Math.round(Math.min(timeUs, lastCoverFrame(project)));

const isVertical = (project: Project) => project.canvas.height > project.canvas.width;

/** Whether a cover of `format` is a YouTube thumbnail of a vertical video, laid out with the person beside the text. */
const besidePerson = (format: ThumbnailFormat, project: Project) => format === "youtube_16x9" && isVertical(project);

/**
 * A YouTube thumbnail of a vertical video is laid out as agents lay it out: the frame larger, on the left third,
 * its top at the top so the cut of the shoulders falls below the bottom edge, and the hook over the other two
 * thirds. With the person cut out, the frame blurred and dimmed fills the rest and a white line goes round them.
 */
const WIDE_FRAME: Transform = { ...DEFAULT_TRANSFORM, scale: 1.4, x: -1 / 6, y: 0.2 };
const WIDE_TEXT = { x: 1 / 6, y: -0.1, maxWidth: 760 };

/** Where across the cover its texts stand: in the middle, or beside the person. */
export const textX = (format: ThumbnailFormat, project: Project) => (besidePerson(format, project) ? WIDE_TEXT.x : 0);

/** The line around the person as it starts when turned on. */
export const newOutline = (format: ThumbnailFormat) => ({ color: "#ffffff", width: format === "youtube_16x9" ? 10 : 14 });

/** What is behind the person: the frame as filmed or blurred, or a colour. Blurred and Color need the person cut out. */
export type CoverLook = "filmed" | "blurred" | "color";

export const lookOf = (b: ThumbnailBackground): CoverLook => (!b.picture ? "color" : b.blur > 0 || b.dim > 0 ? "blurred" : "filmed");

export const lookPatch = (look: CoverLook): Partial<ThumbnailBackground> =>
  look === "filmed" ? { picture: true, blur: 0, dim: 0 } : look === "blurred" ? { picture: true, blur: 1, dim: 0.2 } : { picture: false, blur: 0, dim: 0 };

/** Whether drawing the cover cuts the person out of its frame, as the engine's `Thumbnail::needs_mask`. */
export const needsPerson = ({ outline, texts, background }: Thumbnail) => !!outline || texts.some((t) => t.behind) || lookOf(background) !== "filmed";

/** A new cover from the frame at `timeUs`: the frame fills the thumbnail as it would on the canvas. */
function newCover(format: ThumbnailFormat, project: Project, timeUs: number, canCutOut: boolean): Thumbnail {
  const wide = besidePerson(format, project);
  const cutOut = wide && canCutOut;
  return {
    format,
    timeUs: Math.round(timeUs),
    frame: wide ? WIDE_FRAME : DEFAULT_TRANSFORM,
    background: { picture: true, blur: cutOut ? 1 : 0, dim: cutOut ? 0.2 : 0, color: "#000000" },
    texts: [],
    outline: cutOut ? newOutline(format) : null,
  };
}

/** How far above or below the middle of a cover texts taken over from the other format are put at most. */
const TEXT_REACH = 0.4;

/**
 * How far down a cover of `format` each text of `from` stands, drawn `k` times as large. Going to one `place` across the
 * cover, they start there and stand under each other as they did, at least a line apart; without one they stay where they
 * were, and only those that would now run into the text above move down.
 */
function textRows({ texts, format: was }: Thumbnail, format: ThumbnailFormat, k: number, place: { y: number } | null): number[] {
  const { height } = coverFormat(format);
  const grown = (k * coverFormat(was).height) / height;
  const size = (t: ThumbnailText) => t.style.fontSize * t.transform.scale * k;
  const order = texts.map((_, i) => i).sort((a, b) => texts[a].transform.y - texts[b].transform.y);
  const down = texts.map(() => 0);
  for (let n = 1; n < order.length; n++) {
    const [above, text] = [texts[order[n - 1]], texts[order[n]]];
    const line = (1.25 * (size(above) + size(text))) / 2 / height;
    const by = text.transform.y - above.transform.y;
    down[order[n]] = down[order[n - 1]] + (place ? Math.max(line, by * grown) : Math.max(by, Math.min(line, by * grown)));
  }
  const ys = texts.map((t) => t.transform.y);
  const start = place?.y ?? Math.min(...ys);
  const [top, bottom] = [Math.min(start, -TEXT_REACH), Math.max(place ? start : Math.max(...ys), TEXT_REACH)];
  const all = Math.max(...down);
  const first = Math.max(top, Math.min(start, bottom - all));
  return down.map((d) => first + d * Math.min(1, (bottom - top) / all));
}

/**
 * The cover the editor offers before there is one, from the frame at `timeUs`: with the other format's texts and
 * outline when it has a cover, sized and placed for this format. `canCutOut`: the models that cut the person out are here.
 */
export function coverDraft(format: ThumbnailFormat, project: Project, timeUs: number, canCutOut: boolean): Thumbnail {
  const from = thumbnailOf(project, otherFormat(format));
  const base = newCover(format, project, timeUs, canCutOut);
  if (!from) return base;
  const wide = besidePerson(format, project);
  const k = format === "youtube_16x9" ? 2 / 3 : 3 / 2;
  // Beside the person on a YouTube thumbnail, where nothing covers them; at the top of a cover; else where they were.
  const place = wide ? WIDE_TEXT : format === "cover_9x16" ? { x: 0, y: -0.22 } : null;
  const rows = textRows(from, format, k, place);
  return {
    ...base,
    outline: base.outline ?? from.outline,
    // In this format's corner, as large for its size as they were.
    overlays: from.overlays?.flatMap((o) => {
      const asset = project.assets.find((a) => a.id === o.assetId);
      if (!asset) return [];
      const scale = (o.transform.scale * sideScale(format, asset)) / sideScale(from.format, asset);
      return [{ ...o, transform: { ...overlayPlace(format, asset, scale), rotation: o.transform.rotation, opacity: o.transform.opacity, crop: o.transform.crop } }];
    }),
    texts: from.texts.map((t, i) => ({
      ...t,
      behind: wide ? false : t.behind,
      transform: { ...t.transform, x: place?.x ?? t.transform.x, y: rows[i] },
      style: { ...t.style, fontSize: Math.round(t.style.fontSize * k), strokeWidth: t.style.strokeWidth * k, maxWidth: wide ? WIDE_TEXT.maxWidth : null },
    })),
  };
}

/**
 * A text in the look of `preset`, sized for the format: on a cover in the lower middle, on a YouTube thumbnail of a
 * vertical video beside the person.
 */
export function presetText(format: ThumbnailFormat, preset: (typeof COVER_PRESETS)[number], wide = false, text = "YOUR HOOK"): ThumbnailText {
  // The presets are sized for the 1080 px wide cover; a YouTube thumbnail is seen smaller, about two thirds.
  const k = format === "youtube_16x9" ? 2 / 3 : 1;
  return {
    text,
    style: { ...preset.style, fontSize: Math.round(preset.style.fontSize * k), strokeWidth: preset.style.strokeWidth * k, ...(wide ? { maxWidth: WIDE_TEXT.maxWidth } : {}) },
    // Under the face of a talking head and inside the Reels safe area.
    transform: { ...DEFAULT_TRANSFORM, ...(wide ? { x: WIDE_TEXT.x, y: WIDE_TEXT.y } : { y: format === "youtube_16x9" ? -0.2 : 0.12 }) },
    behind: false,
  };
}

/** A text to type over, in front of the person: where new texts start, or a line lower for each that still stands there. */
export function newText({ format, texts }: Thumbnail, project: Project): ThumbnailText {
  const text = presetText(format, OUTLINED, besidePerson(format, project));
  const line = (1.25 * text.style.fontSize) / coverFormat(format).height;
  let { y } = text.transform;
  while (y + line < 0.5 && texts.some((t) => Math.abs(t.transform.x - text.transform.x) < 0.01 && Math.abs(t.transform.y - y) < line / 2)) y += line;
  return { ...text, transform: { ...text.transform, y } };
}

/** `style` in the look of `preset`, which keeps the text's font, case and where it wraps, as text presets do. */
export function coverLook(format: ThumbnailFormat, preset: (typeof COVER_PRESETS)[number], style: TextStyle): TextStyle {
  const look = presetText(format, preset).style;
  return { ...look, fontFamily: style.fontFamily, letterCase: look.letterCase ?? style.letterCase, maxWidth: style.maxWidth };
}

/** The cover with text `index` once more, a little lower, on top of the others. */
export function duplicateText(cover: Thumbnail, index: number): Thumbnail | null {
  const text = cover.texts[index];
  return text ? { ...cover, texts: [...cover.texts, { ...text, transform: { ...text.transform, y: text.transform.y + 0.06 } }] } : null;
}

/** The scale at which an image's longer side is as long as the thumbnail's shorter side; scale 1 fits it inside the thumbnail. */
function sideScale(format: ThumbnailFormat, { width, height }: Asset) {
  const f = coverFormat(format);
  return Math.min(f.width, f.height) / (Math.max(width, height) * Math.min(f.width / width, f.height / height));
}

/**
 * Where an image goes on a cover: in the top right corner, on a 9:16 cover inside the Reels safe area, clear of the top
 * bar and the like and comment rail. By default it covers as much as a square a fifth of the thumbnail's shorter side,
 * so a wide logo stays readable, but is no longer than two fifths of it.
 */
export function overlayPlace(format: ThumbnailFormat, asset: Asset, scale?: number): Transform {
  const f = coverFormat(format);
  const pixels = Math.min(f.width / asset.width, f.height / asset.height);
  const side = Math.min(f.width, f.height);
  scale ??= Math.min((0.2 * side) / (Math.sqrt(asset.width * asset.height) * pixels), 0.4 * sideScale(format, asset));
  const fit = pixels * scale;
  const [right, top] = format === "cover_9x16" ? [876, 274] : [f.width - 32, 32];
  return { ...DEFAULT_TRANSFORM, scale, x: (right - (asset.width * fit) / 2) / f.width - 0.5, y: (top + (asset.height * fit) / 2) / f.height - 0.5 };
}

/** The frames Pick for me found that are worth showing: those far worse than the best (a blink beside open eyes) are left out. */
export const goodFrames = <T extends { score: number }>(picks: T[]): T[] => picks.filter((c) => c.score >= (picks[0]?.score ?? 0) * 0.4);

const PART_WORDS: [string, string, number][] = [
  ["eyes_open", "eyes open", 0.8],
  ["smile", "smiling", 0.5],
  ["facing", "facing you", 0.75],
  ["sharpness", "sharp", 0.6],
  ["exposure", "well lit", 0.7],
  ["mouth", "mouth at rest", 0.8],
];

/** The candidate's strongest parts in plain words, at most three: "Eyes open, sharp, smiling". */
export function candidateReason(c: Pick<CoverCandidate, "parts" | "face">, format: ThumbnailFormat) {
  const framing = format === "cover_9x16" ? "framing_9x16" : "framing_16x9";
  const words = [...PART_WORDS, [framing, "well framed", 0.7] as [string, string, number]]
    .filter(([key, , min]) => (c.parts[key] ?? 0) >= min)
    .sort((a, b) => (c.parts[b[0]] ?? 0) - b[2] - ((c.parts[a[0]] ?? 0) - a[2]))
    .slice(0, 3)
    .map(([, word]) => word);
  if (c.face && (c.parts.eyes_open ?? 1) < 0.4) words.unshift("eyes closed");
  if (words.length === 0) return c.face ? "Face visible" : "No face, the clearest picture";
  const text = words.join(", ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** Said when no frame Pick for me found has a face. */
export const NO_FACE = "No face found in this video. These are the sharpest, best-lit frames.";
