import { listed, plural } from "./beatText";
import { formatLength, when, type HourCycle } from "./time";
import type { StyleConfidence, StyleFrozen, StylePairResult, StyleRuleState, StyleSource, StyleView, TemplatePreview, TemplateView } from "./types";

/** What Your style and Cut like a video say, on the computer and the phone. */

/** A moment as learning quotes it: minutes, seconds and tenths. */
export function momentClock(us: number) {
  const tenths = Math.floor(Math.max(0, us) / 100_000);
  return `${Math.floor(tenths / 600)}:${String(Math.floor(tenths / 10) % 60).padStart(2, "0")}.${tenths % 10}`;
}

/** What a confidence is called and how many of its three bars are lit. */
export const LEVEL: Record<StyleConfidence["level"], [string, number]> = { high: ["High", 3], medium: ["Medium", 2], low: ["Low", 1] };

export const seenIn = (c: StyleConfidence) => `in ${c.videos} of ${plural(c.of, "video")} · ${plural(c.moments, "moment")}`;

/** What a learned rule says when the videos learned from do not back it as it is, and why. */
export const RULE_STATE: Record<Exclude<StyleRuleState, "backed" | "fromTemplate">, [string, string]> = {
  changeSuggested: ["Change suggested", "What learning finds now differs from this rule. The change waits under Suggestions."],
  kept: ["Kept as you chose", "What learning finds now differs from this rule, and you kept it as it is. Learn again under Not learned suggests the change."],
  notSeen: ["Not seen lately", "The videos learned from no longer show this rule."],
};
export const BY_YOU = "You changed this rule by hand, so learning leaves it as it is";
export const fromTemplate = (video: string | null) => `Taken from ${video}, a video you like. Learning from your own videos can suggest changing it.`;

/** What Revert did to the rule `title`, `now` being the style after it: one that was new in the style went. */
export const revertedText = (title: string, now: StyleView | null) =>
  now?.rules.some((r) => r.title === title) ? `Put back ${title} as it was` : `Removed ${title}`;

/** Why learning leaves a rule alone. */
export const REASON: Record<StyleFrozen, string> = { rejected: "Rejected", removed: "Removed", reverted: "Put back by you", edited: "Changed by you" };

/** What a video taught from, and when. */
export function sourceText(s: StyleSource, hourCycle?: HourCycle) {
  if (s.kind === "pair") return `Your recording and finished video · matched ${Math.round((s.matched ?? 0) * 100)}%`;
  return s.kind === "timeline" ? `Your cut in another editor · ${when(s.atMs, hourCycle)}` : `Your edit of this project · ${when(s.atMs, hourCycle)}`;
}

/** A rule of the creator's with what it is about and only for, "Covers, only for Northwind", apart from what it says. */
export function ruleParts(rule: string): { about: string | null; text: string } {
  const [, about, text] = /^\*\*([^*]+):\*\*\s*(.*)$/s.exec(rule) ?? [];
  return about && text ? { about, text } : { about: null, text: rule };
}

/**
 * A team's rule in two parts: what it is about, which its text may say itself ("**Covers:** …", its heading again, or
 * "Ending: …" where it has none), and what it says.
 */
export function ruleWords(heading: string, text: string): { about: string; text: string } {
  const parts = ruleParts(text);
  if (parts.about) return { about: parts.about, text: parts.text };
  const bare = heading === "General";
  const [, about, rest] = /^([^:.,]{1,40}):\s+(\S[\s\S]*)$/.exec(text) ?? [];
  if (about && (bare ? about.split(/\s+/).length <= 4 : about.toLowerCase() === heading.toLowerCase())) return { about: bare ? about : heading, text: rest };
  return { about: bare ? "" : heading, text };
}

/** What Your style says once Nuzky rewrote it by itself after an update. */
export const REWRITTEN = {
  title: "Nuzky rewrote your style so it reads better",
  detail: "The rules mean the same and come first. What learning measured now stands at the end, as evidence.",
};

/** The version Nuzky rewrote that the creator has not closed the news of yet. */
export const rewrittenNews = (view: StyleView | null, closed: number) => (view?.rewritten && view.rewritten.version > closed ? view.rewritten : null);

/** The rules that changed between two versions of the style, as "own:<text>" and "rule:<title>". */
export function changedRules(before: StyleView | null, now: StyleView | null): Set<string> {
  const keys = new Set<string>();
  if (!before || !now || before.version === now.version) return keys;
  for (const rule of now.own) if (!before.own.includes(rule)) keys.add(`own:${rule}`);
  for (const rule of now.rules) {
    const was = before.rules.find((r) => r.title === rule.title);
    if (!was || was.summary !== rule.summary || was.byYou !== rule.byYou) keys.add(`rule:${rule.title}`);
  }
  return keys;
}

/** A project Nuzky learned from by itself is news when it brought new suggestions; it says what they are for, as the first export brings some. */
export function learnedNews(before: StyleView | null, now: StyleView): string | null {
  const learned = now.sources[0];
  const more = before ? now.suggestions.length - before.suggestions.length : 0;
  if (learned?.kind !== "project" || learned.atMs === before?.sources[0]?.atMs || more <= 0) return null;
  return `Nuzky noticed ${plural(more, "thing")} about how you edit. Choose what the AI should do in your next videos.`;
}

/** How learning from recordings with their finished videos ended, for when nobody watched it: one that was skipped counts. */
export function learnedText(results: (StylePairResult | null)[], suggestions: number) {
  const learned = results.filter((r) => r && !r.error).length;
  const videos = learned < results.length ? `${learned} of ${plural(results.length, "video")}` : plural(learned, "video");
  return `Learned from ${videos}: ${plural(suggestions, "suggestion")}`;
}

/** A change the AI made, in its panel or anywhere else, is news; the creator's own are not. */
export function aiNews(before: StyleView | null, now: StyleView): string | null {
  const newest = now.versions[0];
  if (!before || !newest || newest.index <= before.version || !newest.label.startsWith("AI: ")) return null;
  if (now.rewritten?.version === newest.index) return REWRITTEN.title;
  return `The AI changed your style: ${newest.label.slice(4)}`;
}

/** Where a measured video is used: the open project and the style, or the style alone. */
export type TemplateMode = "project" | "style";

/** One video's length is no rule for every video, so for the style it starts turned off. */
const FIRST_LEFT_OUT: Record<TemplateMode, string[]> = { project: [], style: ["Format and length"] };

/** The rules turned off for `mode`: the user's choice there, else where it starts. */
export function leftOut(state: { leaveOut: Record<TemplateMode, string[] | null>; view: TemplateView | null }, mode: TemplateMode): string[] {
  return state.leaveOut[mode] ?? FIRST_LEFT_OUT[mode].filter((title) => state.view?.rules.some((r) => r.title === title));
}

/** "9:16 · 0:42", or how much of a longer video was measured. */
export function measuredText(view: TemplateView) {
  const shape = view.rules.find((r) => r.title === "Format and length")?.summary.split(",")[0];
  const length = view.measuredUs < view.durationUs ? `first ${formatLength(view.measuredUs)} of ${formatLength(view.durationUs)} measured` : formatLength(view.durationUs);
  return [shape, length].filter(Boolean).join(" · ");
}

/** What adding a template changes: "Adds zoom and captions; replaces your pauses." */
export function addingText(view: TemplateView, preview: Pick<TemplatePreview, "replaces"> & { leaveOut: string[] }) {
  const added = view.rules.map((r) => r.title).filter((t) => !preview.leaveOut.includes(t) && !preview.replaces.includes(t));
  const named = (titles: string[]) => listed(titles.map((t) => t.toLowerCase()));
  const changes = [added.length > 0 && `adds ${named(added)}`, preview.replaces.length > 0 && `replaces your ${named(preview.replaces)}`].filter(Boolean).join("; ");
  return `${changes.charAt(0).toUpperCase()}${changes.slice(1)}.`;
}
