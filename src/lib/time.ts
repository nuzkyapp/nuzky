export const US = 1_000_000;

/** When frame `index` starts, rounded to the microsecond as the engine renders it (`frame_time_us`). */
export const frameTime = (index: number, fps: number) => Math.round((index * US) / fps);

export const nearestFrame = (us: number, fps: number) => frameTime(Math.round((us * fps) / US), fps);

/** The frame start after (`dir` 1) or before (-1) `us`, so a playhead between frames lands on the next one. */
export function stepFrame(us: number, dir: 1 | -1, fps: number): number {
  let index = Math.round((us * fps) / US);
  while (dir > 0 ? frameTime(index, fps) <= us : frameTime(index, fps) >= us) index += dir;
  while (dir > 0 ? frameTime(index - 1, fps) > us : frameTime(index + 1, fps) < us) index -= dir;
  return frameTime(index, fps);
}

/** The start of the last frame not past `endUs`, so the playhead stays on a frame at the video's end. */
export const lastFrame = (endUs: number, fps: number) => stepFrame(endUs + 1, -1, fps);

/** The moment a picture of a whole video shows, just after its start and past a fade in, as the engine's `poster_time`. */
export const posterTime = (durationUs: number) => Math.min(1_500_000, Math.floor(durationUs / 10));

/** The seconds between two labels of a ruler `zoom` pixels per second, at least 72 px apart. */
export function tickStep(zoom: number): number {
  for (const s of [0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600]) if (s * zoom >= 72) return s;
  return 1200;
}

/** 00:12.40 style timecode; hours appear only when needed. */
export function formatTime(us: number, withFraction = true): string {
  const total = Math.max(0, us) / US;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = Math.floor(total % 60);
  const cs = Math.floor((total * 100) % 100);
  const base = `${h > 0 ? `${h}:` : ""}${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  return withFraction ? `${base}.${String(cs).padStart(2, "0")}` : base;
}

/** Length of a video as people read it: 0:48, 12:05, 1:02:30. */
export function formatLength(us: number): string {
  const total = Math.round(Math.max(0, us) / US);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** A length in seconds under a minute (4.8 s), and as a video's length beyond it (1:01); never 0.0 s for what lasts. */
export function formatDuration(us: number): string {
  const s = us / US;
  if (s > 0 && s < 0.05) return "<0.1 s";
  return s < 60 ? `${s.toFixed(1)} s` : formatLength(us);
}

/** 6:21.4, or 1:02:03.5 past an hour; with `places` 2, hundredths: 6:21.43. */
export function clock(us: number, places: 1 | 2 = 1) {
  const per = 10 ** places;
  const ticks = Math.round((Math.max(0, us) * per) / US);
  const h = Math.floor(ticks / (3600 * per));
  const m = Math.floor((ticks % (3600 * per)) / (60 * per));
  const s = ((ticks % (60 * per)) / per).toFixed(places).padStart(3 + places, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** Reads 6:21.4, 381.4 or 1:02:03 as whole microseconds; anything else is NaN. */
export function parseClock(text: string) {
  const parts = text.trim().split(":");
  if (parts.length > 3 || parts.some((p) => !/^\d*\.?\d+$/.test(p))) return NaN;
  return Math.round(parts.reduce((total, p) => total * 60 + Number(p), 0) * US);
}

/** 0.03 s under a second, 4.0 s under a minute, 1:30 from there. */
export const lengthText = (us: number) => (us < 60 * US ? `${(us / US).toFixed(us < US ? 2 : 1)} s` : formatLength(us));

/** The clock the phone's settings choose; the computer's is the system's own. */
export type HourCycle = "h12" | "h23";

/** The time of day, as the language writes it or on the given clock, with the date when it was not today. */
export function when(ms: number, hourCycle?: HourCycle) {
  const at = new Date(ms);
  const time = at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle });
  return at.toDateString() === new Date().toDateString() ? time : `${at.toLocaleDateString([], { day: "numeric", month: "short" })} ${time}`;
}

const DAY = 86_400_000;
const startOfDay = (ms: number) => new Date(ms).setHours(0, 0, 0, 0);
const WEEKDAY = new Intl.DateTimeFormat("en", { weekday: "long" });
const SHORT = new Intl.DateTimeFormat("en", { month: "short", day: "numeric" });
const SHORT_YEAR = new Intl.DateTimeFormat("en", { month: "short", day: "numeric", year: "numeric" });

/** How many midnights lie between `ms` and `now`: 0 today, 1 yesterday. */
export const daysAgo = (ms: number, now: number) => Math.round((startOfDay(now) - startOfDay(ms)) / DAY);

/** How long ago something was: "12 min ago", "Yesterday", "Monday", "Sep 28". */
export function whenLabel(ms: number, now = Date.now()): string {
  const days = daysAgo(ms, now);
  if (days <= 0) {
    const minutes = Math.floor((now - ms) / 60_000);
    if (minutes < 1) return "Just now";
    if (minutes < 60) return `${minutes} min ago`;
    return `${Math.floor(minutes / 60)} h ago`;
  }
  if (days === 1) return "Yesterday";
  if (days < 7) return WEEKDAY.format(ms);
  return new Date(ms).getFullYear() === new Date(now).getFullYear() ? SHORT.format(ms) : SHORT_YEAR.format(ms);
}
