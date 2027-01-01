/** How a value of a style reads and is typed: `form` for what a person changes, null for one only told. */
type Form = { label: string; unit: string; min: number; max: number; step: number; read: (raw: string) => number; write: (value: number) => string };

const seconds = (label: string, max: number): Form => ({ label, unit: "s", min: 0, max, step: 0.05, read: (raw) => Number(raw) / 1e6, write: (value) => String(Math.round(value * 1e6)) });
const count = (label: string, unit: string, max: number): Form => ({ label, unit, min: 1, max, step: 1, read: Number, write: (value) => String(Math.round(value)) });

/** The rows of Settings Nuzky's tools apply by themselves, in the order a person meets them. */
export const VALUES: Record<string, Form> = {
  "edit_transcript shorten_pauses_us": seconds("Longest pause", 10),
  "edit_transcript keep_before_word_us": seconds("Pause left before a word", 1),
  "edit_transcript keep_after_word_us": seconds("Pause left after a word", 1),
  "build_captions max_words": count("Words in a caption, at most", "words", 40),
  "build_captions max_chars": count("Characters in a caption, at most", "characters", 200),
  // Kept as the offset of their middle from the frame's middle.
  "build_captions y": { label: "Caption position from the top", unit: "%", min: 5, max: 95, step: 1, read: (raw) => Math.round((Number(raw) + 0.5) * 100), write: (value) => (value / 100 - 0.5).toFixed(2) },
};

export const CAPTION_STYLE = "build_captions style";
const PUNCH = "Punch in";

export const valueName = (name: string) => VALUES[name]?.label ?? (name === CAPTION_STYLE ? "Caption style" : name === PUNCH ? "Punch in" : name);

export function valueText(name: string, raw: string): string {
  const form = VALUES[name];
  if (form?.unit === "s") return `${Number(form.read(raw).toFixed(2))} s`;
  if (form) return form.unit === "%" ? `${form.read(raw)}%` : `${raw} ${form.unit}`;
  if (name === PUNCH) return raw === "none" ? "Never" : raw.replace("x", "×");
  // A style learned from videos is a whole look, not a name.
  return raw.trim().startsWith("{") ? "As learned from your videos" : raw;
}
