import type { TimelineFormat } from "./types";

// The cut as a file other editors open, for the desktop's export dialog and the phone's export screen, so nothing here
// may reach for Tauri, the page or the store.

/** Each editor with the file it reads most reliably. */
export const TIMELINE_FORMATS: { id: TimelineFormat; label: string; title: string; facts: string; file: string }[] = [
  { id: "xml", label: "Premiere Pro", title: "Final Cut Pro 7 XML, which every version of Premiere Pro opens", facts: "Premiere Pro XML", file: "Premiere Pro XML" },
  { id: "fcpxml", label: "Final Cut, Resolve", title: "FCPXML 1.10, which Final Cut Pro and DaVinci Resolve 18 and later open", facts: "FCPXML 1.10", file: "Final Cut Pro XML" },
  { id: "otio", label: "OpenTimelineIO", title: "For DaVinci Resolve, Premiere Pro 26.5 and later, Kdenlive, and opening it in Nuzky again", facts: "OpenTimelineIO", file: "OpenTimelineIO" },
];
export const NO_CLIPS = "The timeline has no video, photo or sound clips; another editor gets only those.";

/** A line of what did not come over, its count apart: "Text shadows (12 times)" is ["Text shadows", "12"]. */
export function leftOutLine(line: string): { what: string; count: string | null; missing: boolean } {
  const counted = /^(.*) \((\d+) (?:times|clips)\)$/.exec(line);
  const what = counted ? counted[1] : line;
  const missing = /^(Missing media|Media Nuzky cannot open|Media that is not a file on this computer|A picture Nuzky cannot show):/.test(what);
  return { what, count: counted ? (line.endsWith("clips)") ? `${counted[2]} clips` : `${counted[2]}×`) : null, missing };
}
