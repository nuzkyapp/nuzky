import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type CSSProperties, type RefObject } from "react";
import { flushSync } from "react-dom";
import { ArrowDownToLine, Copy, Layers, Link2, Link2Off, ListVideo, Magnet, Mic, Music2, PanelLeftClose, PanelRightClose, RotateCw, Scissors, Snowflake, Trash2, UnfoldHorizontal, ZoomIn, ZoomOut } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import {
  MAIN_TRACK,
  MIN_ZOOM,
  allClips,
  contentEnd,
  deleteSelection,
  deleteSide,
  detachAudio,
  detachBlocker,
  displayTracks,
  duplicateSelection,
  editClip,
  findClip,
  isCaptionTrack,
  mainClips,
  projectDuration,
  replaceBlocker,
  restackEdit,
  splitAtPlayhead,
  splitBlocker,
  toggleTrackLink,
  freezeAtPlayhead,
  freezeBlocker,
  AI_EDITING,
  useLockWhy,
  useEditor,
} from "../../lib/store";
import { useDockLayout } from "../../lib/dock";
import { blockFloor, blockLength, blockSpan, blockStart, mainInsertIndex, mainSlot, packs, snap } from "../../lib/moves";
import { heardUs } from "../../lib/soundPlace";
import { fillsShot, shotOf } from "../../lib/shots";
import { US, formatDuration, formatTime, tickStep } from "../../lib/time";
import type { Clip, EditCmd, Project, Track } from "../../lib/types";
import { candidateReason, thumbnailOf, useCandidates, useCover } from "../../lib/cover";
import { describePeek, type PeekMark } from "../../lib/peek";
import { SLIDE, playRelease, useAgentCursor } from "../../lib/agentCursor";
import { usePlugins } from "../../lib/plugins";
import { usePreview } from "../../lib/preview";
import { addDropResolver, pickAndReplace, type DropMedia } from "../panel/assets";
import { AiRunCapsule } from "../AiRunCapsule";
import { IconButton, LockReason, RangeInput } from "../ui";
import { ClipMenu, type MenuAt } from "./ClipMenu";
import { CLIP_INSET, ClipView, SOUND_H, clipTrack, continuesOn } from "./ClipView";
import { CutMarkers } from "./CutMarkers";
import { BAND_H, ChapterBand, useChapterBandShown } from "./ChapterBand";
import { chaptersBlocked, openChapters, useChapters } from "../../lib/chapters";
import { HistoryButton, type Peek } from "./HistoryButton";
import { OverlayButton } from "./OverlayButton";
import { TimelineTabs, NewTimelineButton } from "./TimelineTabs";
import { openTimelineOf, scrolled, shownText, viewOf } from "../../lib/timelineViews";
import { TrackHeader } from "./TrackHeader";
import { SNAP_PX, dragFade, dragResult, isFade, keepSelection, useTimelineGestures, type Drag } from "./useTimelineGestures";
import { useKeyLabels } from "../../lib/keys";
import { EASE, GLIDE_MS, ease, fromFirstFrame, headRuns, lessMotion, useGlide, zipTimes } from "../../lib/glide";
import { useIntro, useIntroRuns, useMove } from "../../lib/intro";
import { offersSong, pausesIn, useDraws, useNextMove, wholeLength } from "../../lib/nextMove";
import { CaptionGhosts, PauseGhosts, PlainHeader, Shorter, SongLane, Unheard } from "../intro/Ghosts";
import { NextMove } from "../intro/NextMove";
import { labelWidth } from "../../lib/textWidth";
import { closeVoiceover, openVoiceover, useMicLevel, useVoiceover } from "../../lib/voiceover";
import { MAC } from "../../lib/system";

const HEADER_COL = 146;
const LANE_PAD = 7;
const HEADER_W = HEADER_COL + LANE_PAD;
const RULER_H = 37;
const TICKS_BOTTOM = 4;
const ROW_GAP = 6;
/** How far into each end of a clip dropped media still goes in beside it instead of replacing it, in px. */
const REPLACE_END = 24;
const OVERLAY_LANE_H = 20;
const END_TIP = "The video ends here. Sound after this point is not exported.";
const LABEL = "@max-[680px]/edit:hidden";
const TOOL = "h-7 w-[35px] aria-disabled:hover:bg-white/20";
const HISTORY = "h-7 w-8 aria-disabled:hover:bg-white/20";
const QUIET = "text-muted! not-aria-disabled:hover:text-fg!";
const ON = "inset-ring inset-ring-accent/35 [&>svg]:text-accent-light";
const LABELLED = "group/tool h-7 w-auto gap-[7px] pr-2.5 pl-2.5 font-medium aria-disabled:hover:bg-white/20 @max-[680px]/edit:w-[35px] @max-[680px]/edit:p-0";
const TOOL_LABEL = `${LABEL} text-fg/90 group-hover/tool:text-fg`;
const TOOL_KEY = "ml-px flex h-[22px] items-center rounded-[6px] bg-raised px-[7px] text-[12px] font-semibold text-fg shadow-[0_1px_0_rgb(0_0_0/.6),inset_0_0_0_1px_rgb(255_255_255/.12)]";
const DIVIDER = "mx-1 h-[18px] w-px shrink-0 bg-white/[.08]";
const EDITS = "@max-[342px]/edit:hidden";
const CLIP_TOOLS = "@max-[472px]/edit:hidden";
const SNAP = "@max-[134px]/edit:hidden";
const TOOLS_MIN = 80;
const GAP_X = 6;
const SLIDER = "@max-[740px]:hidden group-data-[running]/tools:@max-[960px]:hidden";
const ZOOM = "@max-[700px]:hidden";
const SIDE_TOOLS = "group-data-[running]/tools:@max-[1200px]:hidden";
const RIGHT = "group-data-[running]/tools:@max-[800px]:hidden";

/**
 * The take being recorded, as a red clip that grows from where it started, on a lane of its own under the tracks;
 * Stop puts it on an audio track there.
 */
function RecordingLane({ zoom }: { zoom: number }) {
  const startUs = useVoiceover((s) => s.startUs);
  const shown = useVoiceover((s) => s.phase === "recording" || s.phase === "stopping");
  const recordedUs = useMicLevel((s) => s.level?.recordedUs ?? 0);
  const lane = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (shown) lane.current?.scrollIntoView({ block: "nearest" });
  }, [shown]);
  if (!shown) return null;
  return (
    <div ref={lane} className="relative flex shrink-0" style={{ height: 58 + ROW_GAP }}>
      <div className="sticky left-0 z-[47] flex shrink-0 items-center gap-1.5 bg-well pr-2 pl-[9px] text-[13px] font-medium text-muted" style={{ width: HEADER_COL }}>
        <Mic size={16} className="shrink-0" />
        Recording
      </div>
      <div className="relative flex-1" style={{ marginBlock: ROW_GAP / 2, marginLeft: LANE_PAD }}>
        <div
          data-recording-clip
          className="absolute inset-y-0 flex items-start gap-1.5 overflow-hidden rounded-[7px] bg-danger/20 px-2 pt-1.5 text-[12px] leading-[14px] font-medium whitespace-nowrap text-fg shadow-[inset_0_0_0_1.5px_rgb(255_69_58/.9)]"
          style={{ left: (startUs / US) * zoom, width: Math.max(4, (recordedUs / US) * zoom) }}
        >
          <span aria-hidden className="mt-[3px] h-2 w-2 shrink-0 rounded-full bg-danger" />
          Voiceover <span className="timecode text-muted">{formatDuration(recordedUs)}</span>
        </div>
      </div>
    </div>
  );
}

function rowHeight(track: Track, compact: boolean) {
  if (track.id === MAIN_TRACK) return compact ? 56 : 70;
  if (track.kind === "video") return compact ? 34 : 40;
  if (track.kind === "audio") return compact ? 40 : 58;
  return compact ? 28 : 36;
}

const shortWindow = matchMedia("(max-height: 720px)");
const onShortWindow = (changed: () => void) => {
  shortWindow.addEventListener("change", changed);
  return () => shortWindow.removeEventListener("change", changed);
};

type Timing = { startUs: number; durationUs: number };

/**
 * The main track as the drag in progress would leave it, so neighbours move live: a moved clip, or the selected
 * main-track clips moved together, open a slot where they would go in (`slotUs`, null when it leaves the track)
 * and the gaps they left close; a trim of the end moves everything after it with the edge. A trim of the start
 * leaves the track still, so the edge stays under the pointer as in CapCut; the gap closes when it lands.
 */
function mainLayout(project: Project, d: Drag | null, minUs: number): { timing: Map<string, Timing>; slotUs: number | null } | null {
  if (!d?.moved) return null;
  const main = mainClips(project);
  const timing = new Map<string, Timing>();
  const r = dragResult(d, minUs);
  if (d.mode === "move") {
    const dest = d.target === undefined ? d.trackId : d.target;
    if (d.trackId !== MAIN_TRACK && dest !== MAIN_TRACK) return null;
    const moving = d.block ?? [d.clip];
    const block = d.block ? { ...d, block: d.block } : null;
    const { others, at, slotUs } = mainSlot(main, new Set(moving.map((c) => c.id)), block ? blockStart(block) : r.startUs, block ? blockFloor(block) : 0);
    const length = blockLength(moving);
    let t = 0;
    others.forEach((c, i) => {
      if (i === at && dest === MAIN_TRACK) t += length;
      timing.set(c.id, { startUs: t, durationUs: c.durationUs });
      t += c.durationUs;
    });
    return { timing, slotUs: dest === MAIN_TRACK ? slotUs : null };
  }
  if (d.trackId !== MAIN_TRACK || d.mode === "trimL") return null;
  const shift = r.durationUs - d.clip.durationUs;
  for (const c of main)
    timing.set(c.id, c.id === d.clip.id ? { startUs: c.startUs, durationUs: r.durationUs } : { startUs: c.startUs > d.clip.startUs ? c.startUs + shift : c.startUs, durationUs: c.durationUs });
  return { timing, slotUs: null };
}

/** How far a time is from a clip: 0 inside it. */
const distance = (c: Clip, t: number) => (t < c.startUs ? c.startUs - t : Math.max(0, t - c.startUs - c.durationUs));

/**
 * The clip an arrow key moves keyboard focus to: ←/→ the previous or next clip on the same track,
 * ↑/↓ the clip nearest in time on the track above or below that has clips. Null at an edge.
 */
function neighbour(tracks: Track[], track: Track, from: Clip, key: string): Clip | null {
  if (key === "ArrowLeft" || key === "ArrowRight") {
    const clips = [...track.clips].sort((a, b) => a.startUs - b.startUs);
    return clips[clips.findIndex((c) => c.id === from.id) + (key === "ArrowLeft" ? -1 : 1)] ?? null;
  }
  const rows = tracks.filter((t) => t.clips.length > 0);
  const next = rows[rows.findIndex((t) => t.id === track.id) + (key === "ArrowUp" ? -1 : 1)];
  const mid = from.startUs + from.durationUs / 2;
  return next ? next.clips.reduce((best, c) => (distance(c, mid) < distance(best, mid) ? c : best)) : null;
}

/**
 * Alt+←/→ moves a clip by a frame (Shift: a second), stopping at its neighbours so it never jumps to
 * a new track; on the magnetic main track it trades places with the clip beside it. A selected clip
 * takes the rest of the selection off the main track along, as a drag does. A burst of presses is
 * one undo step.
 */
function nudge(clipId: string, dir: -1 | 1, second: boolean) {
  editClip(
    clipId,
    (c, track, project): EditCmd | null => {
      if (track.id === MAIN_TRACK) {
        const main = [...track.clips].sort((a, b) => a.startUs - b.startUs);
        const other = main[main.findIndex((m) => m.id === c.id) + dir];
        if (!other) return null;
        // The engine puts a moved clip before the first other clip whose middle is later.
        return { type: "moveClip", clipId: c.id, trackId: MAIN_TRACK, startUs: dir < 0 ? other.startUs : Math.round(other.startUs + other.durationUs / 2) };
      }
      const selection = useEditor.getState().selection;
      const group = selection.length > 1 && selection.includes(c.id);
      const moving = group ? project.tracks.filter((t) => t.id !== MAIN_TRACK).flatMap((t) => t.clips.filter((o) => selection.includes(o.id)).map((o) => [o, t] as const)) : [[c, track] as const];
      const ids = new Set(moving.map(([m]) => m.id));
      let [lo, hi] = [-Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER];
      for (const t of new Set(moving.map(([, t]) => t))) {
        // Each moved clip stops at the nearest clip of its track that stays, so walk the track in time order.
        const clips = [...t.clips].sort((a, b) => a.startUs - b.startUs);
        let end = 0;
        for (const o of clips) {
          if (ids.has(o.id)) lo = Math.max(lo, end - o.startUs);
          else end = Math.max(end, o.startUs + o.durationUs);
        }
        let start = Number.MAX_SAFE_INTEGER;
        for (const o of clips.reverse()) {
          if (ids.has(o.id)) hi = Math.min(hi, start - o.startUs - o.durationUs);
          else start = Math.min(start, o.startUs);
        }
      }
      const step = second ? US : US / project.canvas.fps;
      const offsetUs = Math.round(Math.max(lo, Math.min(hi, dir * step)));
      if (offsetUs === 0) return null;
      return group ? { type: "moveClips", clipIds: moving.map(([m]) => m.id), offsetUs } : { type: "moveClip", clipId: c.id, trackId: track.id, startUs: c.startUs + offsetUs };
    },
    `nudge:${clipId}`,
  );
}

/**
 * Alt+↑/↓ moves a video or text clip a layer up or down: onto a new track right past the next video or
 * text track above or below its own. A selected clip takes the selected clips of its track along, and the
 * selection stays. Main-track clips stay, and nothing goes below the main track.
 */
function restack(clipId: string, up: boolean, moving: () => void) {
  const selection = useEditor.getState().selection;
  const done = editClip(clipId, (c, track, project): EditCmd | null => {
    const ids = selection.includes(c.id) ? track.clips.filter((o) => selection.includes(o.id)).map((o) => o.id) : [c.id];
    const edit = restackEdit(project, track, ids, up);
    if (edit) moving();
    return edit;
  });
  if (selection.length > 1 && selection.includes(clipId)) keepSelection(done);
}

/** Focuses a clip and scrolls it into view, clear of the sticky ruler, the chapters under it and the track headers. */
function focusClipIn(box: HTMLDivElement | null, id: string, lanesTop: number) {
  const el = box?.querySelector<HTMLElement>(`[data-clip-id="${id}"]`);
  if (!box || !el) return;
  el.focus({ preventScroll: true });
  const view = box.getBoundingClientRect();
  const r = el.getBoundingClientRect();
  const [left, right] = [view.left + HEADER_W, view.left + box.clientWidth];
  const [top, bottom] = [view.top + lanesTop, view.top + box.clientHeight];
  if (r.left < left) box.scrollLeft -= left - r.left + 24;
  else if (r.right > right) box.scrollLeft += Math.min(r.left - left - 24, r.right - right + 24);
  if (r.top < top) box.scrollTop -= top - r.top;
  else if (r.bottom > bottom) box.scrollTop += r.bottom - bottom;
}

/** The main track in the intro stands taller, so silence is easy to see. */
const TALL = 200;
const TALL_WITH_CAPTIONS = 170;
/** What stays free under the main track in the intro. */
const TALL_REST = 30;
const CAPTION_ROW = 36;
const SONG_ROW = 58;
/** The least the intro zooms to, in pixels per second, so a pause still shows; a longer video scrolls. */
const INTRO_ZOOM = 6;

/** One key cap for a whole chord, as the intro's tools show it: "Ctrl+B", or ⌘B on a Mac. */
const capText = (key: string) => (MAC ? key.replace("Cmd+", "⌘").replace("Option+", "⌥").replace("Shift+", "⇧") : key);

const VISIBLE_STEP = 400;
/** Longer than clips take to slide to where a change put them (`useCutMotion`, the agent's pointer). */
const SLIDES_MS = 600;

const overlayLaneShownFor = (drawn: Project, cover: unknown, peeking: boolean) =>
  !cover && !peeking && !drawn.tracks.some((t) => t.kind === "video" && t.id !== MAIN_TRACK);
const NO_PAUSES: ReturnType<typeof pausesIn> = [];
const NO_PIECES: { startUs: number; endUs: number }[] = [];
const NONE_KEPT: string[] = [];
const MINOR_TICKS = [1, 2, 3, 4, 6, 7, 8, 9];

const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

/**
 * Cuts close as they happen, as the recap video closes them. When the project changes so that clips move along their
 * track, such as a deleted piece's gap closing, a paste pushing the clips after it or an undo, they slide from where
 * they were to their new place over 200 ms instead of jumping, the next change carrying on from wherever a slide got to.
 * Not when the result is already on screen: within 1.5 s of letting go of a dragged clip, edge or box, or when Undo or
 * Redo is taken while its preview shows or within 400 ms after it closed, as a click closes it before a slow undo lands;
 * nor after a zoom, for a step under 8 px such as a nudge by a frame, or with reduced motion. Places come from the projects, so a clip that was off screen slides in too.
 */
function useCutMotion(lanes: RefObject<HTMLElement | null>, project: Project | undefined, zoom: number, held: boolean, peeking: boolean, weighty: boolean) {
  const was = useRef<{ project: Project | undefined; zoom: number; held: boolean; heldAt: number; peeking: boolean; peekedAt: number }>({ project, zoom, held, heldAt: 0, peeking, peekedAt: 0 });
  useLayoutEffect(() => {
    const before = was.current;
    const at = performance.now();
    const release = useAgentCursor.getState().release;
    // Until it is let go, however long the pointer rests.
    const heldAt = held || before.held ? at : before.heldAt;
    const peekedAt = peeking || before.peeking ? at : before.peekedAt;
    was.current = { project, zoom, held, heldAt, peeking, peekedAt };
    const quiet = at - heldAt < 1500 || at - peekedAt < 400;
    // The agent's pointer let the timeline draw its change: the clips go along with the pointer instead.
    if (release && lanes.current && before.project === release.from && project === release.to && before.zoom === zoom) {
      if (weighty) slidePauses(lanes.current, release, zoom);
      return playRelease(lanes.current, release, zoom);
    }
    // Shown at once, the clips are where a press or right-click lands, not on their way there.
    if (before.project && before.project === useAgentCursor.getState().jumped) return;
    if (!before.project || !project || before.project === project || before.zoom !== zoom || quiet || reducedMotion.matches) return;
    if (weighty) return closeGaps(lanes.current, before.project, project, zoom);
    const place = (p: Project) => new Map(p.tracks.flatMap((t) => t.clips.map((c) => [c.id, { track: t.id, startUs: c.startUs }] as const)));
    const then = place(before.project);
    const now = place(project);
    for (const el of lanes.current?.querySelectorAll<HTMLElement>("[data-clip-id]") ?? []) {
      const a = then.get(el.dataset.clipId!);
      const b = now.get(el.dataset.clipId!);
      if (!a || !b || a.track !== b.track) continue;
      const running = el.getAnimations().find((x) => x.id === "cut-slide");
      // Where it is drawn now, a slide that is still running included.
      const from = ((a.startUs - b.startUs) / US) * zoom + (running ? new DOMMatrix(getComputedStyle(el).transform).m41 : 0);
      running?.cancel();
      if (Math.abs(from) >= 8) el.animate([{ transform: `translateX(${from}px)` }, { transform: "none" }], { id: "cut-slide", duration: 200, easing: "cubic-bezier(0.2, 0, 0, 1)" });
    }
  });
}

interface Gap {
  /** Where it closed, and how much time it took out, or gave back when less than 0. */
  at: number;
  us: number;
}

/** What a cut took out of the main track. Clips are told by the part of the file they play, as a cut inside one leaves pieces with new ids. */
function gapsBetween(was: Project, now: Project): Gap[] {
  const old = mainClips(was);
  const gaps: Gap[] = [];
  let last = 0;
  for (const c of [...mainClips(now)].sort((a, b) => a.startUs - b.startUs)) {
    if (c.content.type !== "media") continue;
    const { assetId, sourceInUs } = c.content;
    const from = old.find((o) => o.content.type === "media" && o.content.assetId === assetId && o.content.sourceInUs <= sourceInUs + 1000 && sourceInUs < o.content.sourceInUs + o.durationUs);
    if (from?.content.type !== "media") continue;
    const shift = from.startUs + sourceInUs - from.content.sourceInUs - c.startUs;
    if (Math.abs(shift - last) < 1000) continue;
    gaps.push({ at: c.startUs, us: shift - last });
    last = shift;
  }
  return gaps;
}

const gapsBefore = (gaps: Gap[], us: number) => gaps.filter((g) => g.at <= us + 1000).length;
const drawnPauses = (lanes: HTMLElement, zoom: number) => [...lanes.querySelectorAll<HTMLElement>("[data-pause]")].map((el) => ({ el, startUs: (parseFloat(el.style.left) / zoom) * US }));

/**
 * The intro's cuts close with weight: what is right of a gap slides over it while the gap's outline shrinks, one gap after
 * another from the left (`zipTimes`), and the playhead rides along.
 */
function closeGaps(lanes: HTMLElement | null, was: Project, now: Project, zoom: number) {
  if (!lanes) return;
  const gaps = gapsBetween(was, now);
  if (gaps.length === 0) return strike(lanes, was, now, zoom);
  const { each, step, total } = zipTimes(gaps.length);
  const frames = gaps.length === 1 ? 1 : Math.ceil(total / 16);
  /** How far a piece with `n` gaps before it still is from its place, at a share of the time. */
  const offset = (n: number, t: number) => gaps.slice(0, n).reduce((sum, g, k) => sum + g.us * (1 - ease((t * total - k * step) / each)), 0);
  const slide = (el: Element | null | undefined, n: number) => {
    if (!el || n === 0) return;
    const px = (t: number) => `translateX(${(offset(n, t) / US) * zoom}px)`;
    if (frames === 1) el.animate([{ transform: px(0) }, { transform: "translateX(0)" }], { id: "intro-cut", duration: total, easing: EASE });
    else fromFirstFrame(el.animate(Array.from({ length: frames + 1 }, (_, i) => ({ transform: px(i / frames) })), { id: "intro-cut", duration: total }));
  };
  for (const c of mainClips(now)) slide(lanes.querySelector(`[data-clip-id="${CSS.escape(c.id)}"]`), gapsBefore(gaps, c.startUs));
  for (const p of drawnPauses(lanes, zoom)) slide(p.el, gapsBefore(gaps, p.startUs));
  const lane = lanes.querySelector<HTMLElement>(`[data-track-id="${MAIN_TRACK}"]`);
  gaps.forEach((g, k) => {
    if (!lane || g.us <= 0) return;
    const mark = document.createElement("div");
    mark.className = "pointer-events-none absolute inset-y-0 origin-left rounded-[4px] border border-dashed border-white/60 bg-[#060607]";
    const width = (g.us / US) * zoom;
    Object.assign(mark.style, { left: `${(g.at / US) * zoom}px`, width: `${width}px` });
    lane.append(mark);
    const steps = Math.max(12, frames);
    const closes = mark.animate(
      Array.from({ length: steps + 1 }, (_, i) => {
        const t = i / steps;
        return { transform: `translateX(${(offset(k, t) / US) * zoom}px) scaleX(${1 - ease((t * total - k * step) / each)})` };
      }),
      { id: "intro-cut", duration: total, fill: "forwards" },
    );
    if (frames > 1) fromFirstFrame(closes);
    closes.finished.catch(() => {}).finally(() => mark.remove());
  });
  const rest = lanes.querySelector<HTMLElement>("[data-shorter]");
  if (rest && rest.offsetWidth > 0) {
    const px = ((contentEnd(was) - contentEnd(now)) / US) * zoom;
    const left = (t: number) => ({ transform: `scaleX(${Math.max(0, rest.offsetWidth - px * (frames === 1 ? 1 - t : offset(gaps.length, t) / offset(gaps.length, 0))) / rest.offsetWidth})` });
    const makesRoom = rest.animate(Array.from({ length: frames + 1 }, (_, i) => left(i / frames)), { id: "intro-cut", duration: total, easing: frames === 1 ? EASE : "linear" });
    if (frames > 1) fromFirstFrame(makesRoom);
  }
}

/** The drawn pauses go along with the clips the agent's pointer closes a gap with. */
function slidePauses(lanes: HTMLElement, { from, to, ms }: { from: Project; to: Project; ms: number }, zoom: number) {
  const gaps = gapsBetween(from, to);
  for (const { el, startUs } of drawnPauses(lanes, zoom)) {
    const us = gaps.slice(0, gapsBefore(gaps, startUs)).reduce((sum, g) => sum + g.us, 0);
    if (us !== 0 && ms > 0) el.animate([{ transform: `translateX(${(us / US) * zoom}px)` }, { transform: "none" }], { id: "agent-slide", duration: ms, easing: SLIDE });
  }
}

const STRIKE_PX = 4;
const STRIKE_MS = 220;
const FLASH_MS = 80;

/** A split in the intro is felt: light runs down the cut and the two pieces recoil from it and come back. */
function strike(lanes: HTMLElement, was: Project, now: Project, zoom: number) {
  const starts = new Set(mainClips(was).map((c) => c.startUs));
  const fresh = mainClips(now).filter((c) => !starts.has(c.startUs));
  if (fresh.length !== 1 || mainClips(now).length !== starts.size + 1) return;
  const at = fresh[0].startUs;
  const recoil = (el: Element | null, by: number) => el && fromFirstFrame(el.animate([{ transform: "none", easing: "ease-out" }, { transform: `translateX(${by}px)`, offset: 0.3, easing: EASE }, { transform: "none" }], { id: "intro-cut", duration: STRIKE_MS }));
  const left = mainClips(now).find((c) => Math.abs(c.startUs + c.durationUs - at) < 1000);
  for (const [clip, by] of [[left, -STRIKE_PX], [fresh[0], STRIKE_PX]] as const) {
    if (!clip) continue;
    recoil(lanes.querySelector(`[data-clip-id="${CSS.escape(clip.id)}"]`), by);
    for (const p of drawnPauses(lanes, zoom)) if (p.startUs >= clip.startUs - 1000 - (2 / zoom) * US && p.startUs < clip.startUs + clip.durationUs) recoil(p.el, by);
  }
  const lane = lanes.querySelector(`[data-track-id="${MAIN_TRACK}"]`)?.getBoundingClientRect();
  const content = lanes.firstElementChild;
  if (!lane || !content) return;
  const light = document.createElement("div");
  light.className = "pointer-events-none absolute z-[46] w-0.5 bg-white shadow-[0_0_8px_2px_rgb(255_255_255/.65)]";
  Object.assign(light.style, { left: `${HEADER_W + (at / US) * zoom - 1}px`, top: `${lane.top - content.getBoundingClientRect().top}px`, height: `${lane.height}px` });
  content.append(light);
  fromFirstFrame(light.animate([{ opacity: 1 }, { opacity: 1, offset: 0.7 }, { opacity: 0 }], { id: "intro-cut", duration: FLASH_MS, fill: "forwards" })).finished.catch(() => {}).finally(() => light.remove());
}

function useShortRun(bar: RefObject<HTMLDivElement | null>, right: RefObject<HTMLDivElement | null>, running: boolean) {
  const [short, setShort] = useState(false);
  useLayoutEffect(() => {
    const el = bar.current;
    if (!el || !running) return setShort(false);
    const fit = () => {
      const run = el.querySelector<HTMLElement>("[data-spot=run-bar]");
      const label = run?.querySelector<HTMLElement>("[data-run-label]");
      if (!run || !label) return;
      const full = run.offsetWidth - label.offsetWidth + Number(label.dataset.full);
      const side = right.current?.offsetWidth ? right.current.offsetWidth + GAP_X : 0;
      const pad = parseFloat(getComputedStyle(el).paddingLeft) + parseFloat(getComputedStyle(el).paddingRight);
      setShort(full > el.clientWidth - pad - TOOLS_MIN - GAP_X - side);
    };
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    const run = el.querySelector("[data-spot=run-bar]");
    if (run) ro.observe(run);
    if (right.current) ro.observe(right.current);
    return () => ro.disconnect();
  }, [bar, right, running]);
  return short;
}

const keepHeadIn = (head: HTMLElement, x: number) => {
  const over = x < 60 ? head.offsetWidth / 2 - LANE_PAD - x : 0;
  const translate = over > 0 ? `${over}px 0` : "";
  if (head.style.translate !== translate) head.style.translate = translate;
};

const coverLabels = (root: HTMLElement | null, x: number, w: number) => {
  const over = x < 60 ? w / 2 - LANE_PAD - x : 0;
  const l = x - w / 2 + Math.max(0, over) - 3;
  const r = l + w + 6;
  for (const label of root?.querySelector("[data-ruler]")?.querySelectorAll<HTMLElement>("[data-tick-label]") ?? []) {
    const covered = Number(label.dataset.r) > l && Number(label.dataset.l) < r;
    if (covered !== label.hasAttribute("data-covered")) label.toggleAttribute("data-covered", covered);
  }
};

/** Carries the playhead line on over the horizontal scrollbar, which the line itself, inside the scroller, ends above. */
function placeTail(tail: HTMLDivElement | null, scroller: HTMLDivElement | null, x: number) {
  if (tail && scroller) tail.style.transform = `translateX(${LANE_PAD + x - scroller.scrollLeft}px)`;
}

/**
 * The playhead line, the one part of the timeline that follows playback frame by frame; it keeps itself in view while playing,
 * except while `follow` is off: a box select scrolls the timeline itself.
 */
function Playhead({ zoom, scroller, tail, follow, atUs, fraction, glides }: { /** In the intro it runs to where the next move is instead of jumping there. */ glides: boolean; zoom: number; scroller: RefObject<HTMLDivElement | null>; tail: RefObject<HTMLDivElement | null>; follow: boolean; atUs: number | null; fraction: boolean }) {
  const timeUs = useEditor((s) => atUs ?? s.timeUs);
  const playing = useEditor((s) => s.playing);
  const line = useRef<HTMLDivElement>(null);
  const time = useRef<HTMLSpanElement>(null);
  const head = useRef({ x: 0, w: 0 });
  useLayoutEffect(() => {
    if (!playing && time.current) {
      time.current.textContent = formatTime(timeUs, fraction);
      head.current = { x: (timeUs / US) * zoom, w: time.current.offsetWidth };
      keepHeadIn(time.current, head.current.x);
    }
  }, [playing, timeUs, fraction, zoom]);
  useLayoutEffect(() => coverLabels(scroller.current, head.current.x, head.current.w));
  const stood = useRef({ x: 0, zoom, moves: 0 });
  useLayoutEffect(() => {
    const x = (timeUs / US) * zoom;
    const { x: from, zoom: was } = stood.current;
    stood.current = { x, zoom, moves: 0 };
    if (glides && !lessMotion() && !playing && headRuns() && was === zoom && Math.abs(from - x) >= 8)
      for (const el of [line.current, tail.current]) el?.animate([{ translate: `${from - x}px 0` }, { translate: "0 0" }], { id: "intro-head", duration: GLIDE_MS, easing: EASE });
  }, [timeUs, zoom, glides, playing, tail]);
  // Not in a layout effect: the scroller around this line has no ref yet when the line first shows.
  useEffect(() => {
    const el = scroller.current;
    const place = () => placeTail(tail.current, el, head.current.x);
    place();
    el?.addEventListener("scroll", place);
    return () => el?.removeEventListener("scroll", place);
  }, [scroller, tail, timeUs, zoom, playing]);
  // While playing, the time arrives with each frame the engine draws, 30 times a second for most phone videos, so the
  // line would move in steps of 2 px at the default zoom and 20 px at the closest. It moves on every display frame
  // instead, by the time passed since the last frame arrived, and never more than 100 ms past it, so it waits for a
  // preview that stalls rather than running ahead of the picture. It never steps back while playing on, as when a frame
  // comes late; only a jump back in time, a seek, takes it back.
  useLayoutEffect(() => {
    if (!playing) return;
    let last = { us: useEditor.getState().timeUs, at: performance.now() };
    let drawn = last.us;
    const arrived = useEditor.subscribe((s, prev) => {
      if (s.timeUs === prev.timeUs) return;
      if (s.timeUs < prev.timeUs) drawn = s.timeUs;
      last = { us: s.timeUs, at: performance.now() };
    });
    let frame = 0;
    let label = "";
    const move = (now: number) => {
      const us = (drawn = Math.max(drawn, last.us + Math.min(Math.max(0, now - last.at), 100) * 1000));
      const x = (us / US) * zoom;
      if (line.current) line.current.style.transform = `translateX(${x}px)`;
      const text = formatTime(us, fraction);
      if (text !== label && time.current) {
        const resized = text.length !== label.length;
        time.current.textContent = label = text;
        if (resized) head.current.w = time.current.offsetWidth;
        keepHeadIn(time.current, x);
      }
      head.current.x = x;
      coverLabels(scroller.current, x, head.current.w);
      placeTail(tail.current, scroller.current, x);
      frame = requestAnimationFrame(move);
    };
    move(performance.now());
    return () => {
      cancelAnimationFrame(frame);
      arrived();
    };
  }, [playing, zoom, fraction, scroller, tail]);
  useEffect(() => {
    const el = scroller.current;
    if (!el || !playing || !follow) return;
    const x = (timeUs / US) * zoom;
    const lane = el.clientWidth - HEADER_W;
    if (x > el.scrollLeft + lane - 24 || x < el.scrollLeft) el.scrollLeft = Math.max(0, x - 48);
  }, [timeUs, playing, zoom, scroller, follow]);
  return (
    <div
      ref={line}
      data-playhead
      className="pointer-events-none absolute inset-y-0 z-[45] will-change-transform"
      style={{ left: HEADER_W, transform: playing ? undefined : `translateX(${(timeUs / US) * zoom}px)` }}
    >
      <div className="absolute -left-px bottom-0 w-[2px] bg-playhead shadow-[0_0_2px_rgb(0_0_0/.7)]" style={{ top: RULER_H - TICKS_BOTTOM }} />
      <div className="sticky top-[3px] flex w-0 flex-col items-center">
        <span ref={time} className="timecode flex h-5 min-w-[54px] shrink-0 items-center justify-center rounded-[5px] bg-[#ff694d] px-1.5 text-[12px] leading-none font-bold whitespace-nowrap text-[#21120f]" />
        <svg aria-hidden width="14" height="12" viewBox="0 0 14 12" className="-mt-px shrink-0 fill-[#ff694d]">
          <path d="M14 0V4Q14 6 12 7L7 12L2 7Q0 6 0 4V0Z" />
        </svg>
      </div>
    </div>
  );
}

export function Timeline({ height }: { height: number }) {
  const { withKey, key: keyOf } = useKeyLabels();
  const snap0 = useEditor((s) => s.snap);
  const project = snap0?.project;
  // While the agent's pointer is on its way to a change, the lanes draw the project before it.
  const agentHeld = useAgentCursor((s) => s.held);
  const shownProject = agentHeld ?? project;
  const selection = useEditor((s) => s.selection);
  const cut = useEditor((s) => s.cut);
  // A string or null, so playback re-renders the timeline only when it changes.
  const splitBlocked = useEditor((s) => (s.snap ? splitBlocker(s.snap.project, s.selection, s.timeUs) : "move the playhead over a clip"));
  const freezeBlocked = useEditor((s) => (s.snap ? freezeBlocker(s.snap.project, s.selection, Math.round(s.timeUs)) : "move the playhead over a video clip to freeze its frame"));
  const zoom = useEditor((s) => s.zoom);
  const compact = useSyncExternalStore(onShortWindow, () => shortWindow.matches);
  // Media dragged from the panel, or files dragged in from the desktop.
  const assetDrag = useEditor((s) => s.assetDrag ?? s.fileDrag);
  const dragMedia = useEditor(
    useShallow((s): DropMedia | null => {
      const asset = s.assetDrag && s.snap?.project.assets.find((a) => a.id === s.assetDrag!.assetId);
      return asset ? { kind: asset.kind, hasAudio: asset.hasAudio, durationUs: asset.durationUs } : s.fileDrag?.kind ? { kind: s.fileDrag.kind, several: s.fileDrag.several } : null;
    }),
  );
  const elsewhere = useEditor((s) => s.snap?.elsewhere ?? null);
  const running = useEditor((s) => !!s.aiRun && s.lockShown);
  const locked = running || !!agentHeld || !!elsewhere;
  const lockWhy = useLockWhy() ?? AI_EDITING;
  const recent = useAgentCursor((s) => s.recent);
  // In the cover editor the timeline chooses the cover's frame: clicks and drags move the playhead, which is the frame.
  const cover = useCover((s) => s.open);
  const chapterBand = useChapterBandShown() && !cover;
  const lanesTop = RULER_H + (chapterBand ? BAND_H : 0);
  const lanesAt = useMemo(() => ({ left: HEADER_W, top: lanesTop }), [lanesTop]);
  const chaptersOpen = useChapters((s) => s.open);
  const folded = useDockLayout().folded;
  const transcriptTab = useEditor((s) => s.panelTab === "transcript" && (s.libraryOpen || !folded));
  const chaptersShown = chaptersOpen && transcriptTab;
  const lanesTopNow = useRef(lanesTop);
  lanesTopNow.current = lanesTop;
  const voiceoverOpen = useVoiceover((s) => s.phase !== "closed");
  // Stop or Cancel in the voiceover ends a take; this button only closes it between takes.
  const voiceoverBusy = useVoiceover((s) => s.phase === "countdown" || s.phase === "recording" || s.phase === "stopping");
  const coverFromImage = useEditor((s) => !!(cover && thumbnailOf(s.snap?.project, cover)?.image));
  const candidates = useCandidates();
  const { select, setZoom } = useEditor.getState();
  /** Where the playhead stood when the lanes were last drawn, which nothing drawn follows. */
  const headUs = useRef(0);
  headUs.current = useEditor.getState().timeUs;
  const scroller = useRef<HTMLDivElement>(null);
  const playheadTail = useRef<HTMLDivElement>(null);
  const toolbar = useRef<HTMLDivElement>(null);
  const rightTools = useRef<HTMLDivElement>(null);
  const shortRun = useShortRun(toolbar, rightTools, running);
  const rows = useRef(new Map<string, HTMLDivElement>());
  /** The empty lane above the main track that puts dropped media over the video. */
  const overlayLane = useRef<HTMLDivElement>(null);
  const [snapping, setSnapping] = useState(true);
  /** `outer`: with the scroll bars, which come and go with what is in it. */
  const [view, setView] = useState({ left: 0, width: 1000, outer: 0 });
  const readView = useCallback(() => {
    const el = scroller.current;
    if (el) Object.assign(scrolled, { left: el.scrollLeft, top: el.scrollTop });
    if (el) setView((v) => (v.left === el.scrollLeft && v.width === el.clientWidth && v.outer === el.offsetWidth ? v : { left: el.scrollLeft, width: el.clientWidth, outer: el.offsetWidth }));
  }, []);
  const readViewBeforePaint = useCallback(() => flushSync(readView), [readView]);
  const zoomAnchor = useRef<{ t: number; px: number } | null>(null);
  const [shownZoom, setShownZoom] = useState(zoom);
  const zoomedLeft = useRef(0);
  // Another timeline shows where the user left it.
  const openId = openTimelineOf(snap0)?.id;
  // Projects with one timeline share a key, as nothing is kept for them.
  const openKey = snap0 && snap0.timelines.length > 1 ? `${snap0.path}#${openId}` : "";
  const [shownTimeline, setShownTimeline] = useState(openKey);
  if (shownTimeline !== openKey) {
    zoomedLeft.current = (snap0 && openId ? viewOf(snap0.path, openId)?.left : 0) ?? 0;
    setShownTimeline(openKey);
    setShownZoom(zoom);
    setView({ ...view, left: zoomedLeft.current });
  } else if (shownZoom !== zoom) {
    const lane = view.width - HEADER_W;
    const t = useEditor.getState().timeUs / US;
    const px = t * shownZoom - view.left;
    const anchor = zoomAnchor.current ?? { t, px: px >= 0 && px <= lane ? px : lane / 2 };
    zoomedLeft.current = Math.max(0, anchor.t * zoom - anchor.px);
    setShownZoom(zoom);
    setView({ ...view, left: zoomedLeft.current });
  }
  const [menu, setMenu] = useState<MenuAt | null>(null);
  /** The clip keyboard focus was on last; it stays the timeline's tab stop. */
  const [focusId, setFocusId] = useState<string | null>(null);
  /** The focused clip, so focus can move on when it is deleted; null once focus left the clips. */
  const focusPlace = useRef<string | null>(null);
  /** The clip that takes the focus of a deleted one once it is drawn. */
  const focusNext = useRef<string | null>(null);
  /** A clip Alt+↑/↓ moved a layer, scrolled into view when it shows on its new track. */
  const restacked = useRef<string | null>(null);
  /** The project as last shown, where a deleted clip's neighbours are found. */
  const shown = useRef(project);
  const closeMenu = useCallback(() => setMenu(null), []);
  const fps = project?.canvas.fps ?? 30;
  const minUs = Math.ceil(US / fps);
  const timeAt = useCallback(
    (clientX: number) => {
      const el = scroller.current!;
      const rect = el.getBoundingClientRect();
      return Math.max(0, ((clientX - rect.left + el.scrollLeft - HEADER_W) / zoom) * US);
    },
    [zoom],
  );

  const { drag: gesture, box, startClipDrag, startScrub, startBoxSelect } = useTimelineGestures({ project, zoom, snapping, minUs, rows, lane: overlayLane, scroller, lanesAt, timeAt });
  // While Undo or Redo is hovered, the lanes draw the project that step would restore, with what changes marked.
  // Only the drawing: selection, focus and edits keep working on the project as it is. A box select passing over
  // the button never shows it, since the box selects the clips drawn.
  const [peek, setPeek] = useState<Peek | null>(null);
  const peekShown = peek && !locked && !box && project && peek.revision === snap0?.revision ? peek : null;
  const described = useMemo(() => {
    if (!peekShown || !project) return null;
    const elsewhere = shownText(peekShown.shown);
    // A step made on another timeline is told, as these lanes show none of it.
    if (peekShown.shown.opened) return { draw: "now" as const, marks: new Map<string, PeekMark>(), lines: [elsewhere!.replace("so it opened", "so it opens")] };
    const here = describePeek(project, peekShown.project);
    return elsewhere ? { ...here, lines: [...here.lines, elsewhere] } : here;
  }, [peekShown, project]);
  const drawn = peekShown && described?.draw === "then" ? peekShown.project : shownProject;
  const intro = useIntroRuns();
  const nextMove = useMove(drawn);
  const step = nextMove?.step ?? null;
  const draws = useDraws() && !cover;
  const found = useNextMove((s) => s.found);
  const kept = useIntro((s) => s.kept);
  const waiting = useIntro((s) => s.captions);
  const turning = useIntro((s) => s.making);
  const justDone = useIntro((s) => s.finished !== null && s.finished.epoch === snap0?.sessionEpoch && s.finished.revision === snap0?.revision);
  useNextMove((s) => (snap0 ? offersSong(snap0, s) : false));
  const songOffered = !!drawn && !cover && !peekShown && offersSong(snap0);
  const hasCaptions = !!drawn?.tracks.some((t) => isCaptionTrack(t) && t.clips.length > 0);
  const captionsWait = step === "captions" && !!drawn && !hasCaptions;
  const barH = compact ? 44 : 56;
  const captionH = compact ? 28 : CAPTION_ROW;
  const waitingRow = captionH + ROW_GAP;
  const captionRoom = captionsWait || hasCaptions ? waitingRow : 0;
  const plainH = compact ? 56 : 70;
  const roomH = height - barH - RULER_H - ROW_GAP - (compact ? 16 : TALL_REST);
  const tall = (rows: number, most: number) => Math.max(plainH, Math.min(most, roomH - rows));
  const mainH = Math.round(useGlide(intro ? tall(captionRoom, captionRoom > 0 ? TALL_WITH_CAPTIONS : TALL) : plainH, intro));
  const waitingH = useGlide(captionsWait ? waitingRow : 0, intro);
  const captionRow = hasCaptions ? 0 : waitingH;
  const overlayH = useGlide(!intro && !!drawn && overlayLaneShownFor(drawn, cover, !!peekShown) ? OVERLAY_LANE_H + ROW_GAP : 0, intro);
  const soundOf = (h: number) => Math.max(SOUND_H, Math.round((h - 70) * 0.385 + SOUND_H));
  const soundH = soundOf(mainH);
  const introRest = tall(0, TALL);
  const picturesRest = intro ? introRest - (soundOf(introRest) > SOUND_H ? soundOf(introRest) : 0) : justDone ? plainH : undefined;
  // While a plugin is open, the clips its run would change are marked where they are now; editing goes on.
  const pluginPreview = usePlugins((s) => s.preview);
  const pluginMarks = useMemo(
    () => (!peekShown && !locked && project && pluginPreview?.project && pluginPreview.revision === snap0?.revision ? describePeek(project, pluginPreview.project).marks : null),
    [peekShown, locked, project, pluginPreview, snap0?.revision],
  );

  const tracks = useMemo(() => (drawn ? displayTracks(drawn) : []), [drawn]);
  const duration = drawn ? contentEnd(drawn) : 0;
  // A shorter preview never narrows the lanes, so the scroll position survives it. Nor does anything narrow them
  // under what is on screen: zooming out at the end keeps its anchor, and a clip dragged past the end has the ruler above it.
  const lanesShown = view.width - HEADER_W;
  const laneEnd = view.left + lanesShown;
  const whole = drawn && (intro || justDone) ? Math.max(duration, wholeLength(drawn)) : 0;
  const room = view.outer - HEADER_W - 9;
  const fit = intro && whole > 0 && room > 100 ? room / (whole / US) : null;
  const introZoom = fit === null ? null : Math.max(fit, INTRO_ZOOM);
  const scrolls = fit !== null && fit < INTRO_ZOOM;
  /** Where the drawn move is made, for the row over it and a long video to scroll to. */
  const moveAt = step === "split" ? (nextMove?.next?.startUs ?? null) : step === "trim" ? (nextMove?.next?.endUs ?? null) : step === "free" ? Math.round(duration / 2) : null;
  const laneWidth = fit !== null && zoom === introZoom ? Math.max(lanesShown, (whole / US) * zoom + 9) : Math.max(view.left + lanesShown, (Math.max(duration, project ? contentEnd(project) : 0) / US) * zoom + lanesShown / 2);
  // Clips get the window they draw filmstrip tiles in. It moves in steps, with at least 200 px of margin on
  // each side, so scrolling re-renders the clips once per step instead of on every scroll event.
  const windowFrom = Math.floor(view.left / VISIBLE_STEP) * VISIBLE_STEP;
  const visible = useMemo<[number, number]>(() => [windowFrom - 200, windowFrom + view.width + VISIBLE_STEP + 200], [windowFrom, view.width]);
  // Only the clips in that window are drawn. One a change moves out of it stays until it has slid away.
  const inWindow = (at: { startUs: number; durationUs: number }) => ((at.startUs + at.durationUs) / US) * zoom >= visible[0] && (at.startUs / US) * zoom <= visible[1];
  const [settled, setSettled] = useState(drawn);
  useEffect(() => {
    const timer = window.setTimeout(() => setSettled(drawn), SLIDES_MS);
    return () => window.clearTimeout(timer);
  }, [drawn]);
  useLayoutEffect(() => {
    if (introZoom === null) return;
    const was = useEditor.getState().zoom;
    zoomAnchor.current = { t: 0, px: 0 };
    setZoom(introZoom);
    if (useEditor.getState().zoom === was) zoomAnchor.current = null;
  }, [introZoom, setZoom]);
  useLayoutEffect(() => {
    if (scrolls && moveAt !== null && scroller.current) scroller.current.scrollLeft = Math.max(0, (moveAt / US) * zoom - lanesShown * 0.35);
  }, [scrolls, moveAt, zoom, lanesShown]);
  // For every clip, also those out of view, so their pictures are there when they come into it.
  useEffect(() => {
    const files = new Map(drawn?.assets.map((a) => [a.id, a]));
    const { loadThumb, loadFilmstrip } = useEditor.getState();
    for (const id of new Set(tracks.flatMap((t) => (t.kind === "audio" ? [] : t.clips.flatMap((c) => (c.content.type === "media" ? [c.content.assetId] : [])))))) {
      const asset = files.get(id);
      if (!asset || asset.kind === "audio" || asset.emptyShot) continue;
      loadThumb(id);
      if (asset.kind === "video") loadFilmstrip(id);
    }
  }, [drawn, tracks]);
  const cameFrom = useMemo(() => (settled && settled !== drawn ? new Map(allClips(settled).map((c) => [c.id, c])) : null), [settled, drawn]);

  // Media dropped on the middle of a clip that can show or play it goes in that clip; its ends insert beside it.
  // While Undo or Redo is hovered the clips are drawn where they were, so nothing is offered.
  const peeking = !!peekShown;
  useCutMotion(scroller, shownProject, zoom, !!gesture || !!box, peeking, intro);
  const replaceTarget = useCallback(
    (x: number, y: number, media: DropMedia | null) => {
      const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-clip-id]");
      if (peeking || !media || media.several || !project || !el || !scroller.current?.contains(el)) return null;
      const r = el.getBoundingClientRect();
      const end = Math.min(r.width / 4, REPLACE_END);
      const found = findClip(project, el.dataset.clipId!);
      const c = found?.clip.content;
      if (!found || found.track.locked || c?.type !== "media" || c.speed === 0 || x < r.left + end || x > r.right - end) return null;
      const fits = found.track.kind === "video" ? media.kind !== "audio" : found.track.kind === "audio" && media.kind !== "image" && media.hasAudio !== false;
      // The engine's tolerance: one frame of the clip's source.
      const neededUs = found.track.kind === "audio" ? heardUs(project, found.clip) : found.clip.durationUs;
      const short = media.kind !== "image" && media.durationUs !== undefined && media.durationUs + minUs * c.speed < neededUs * c.speed;
      return fits ? { clipId: found.clip.id, short } : null;
    },
    [project, peeking, minUs],
  );

  /** The empty shot a point is over, the whole of it, whose clip dragged media fills; several files go on in the next ones. */
  const fillTarget = useCallback(
    (x: number, y: number, media: DropMedia | null) => {
      const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-clip-id]");
      if (peeking || media?.kind === "audio" || !project || !el || !scroller.current?.contains(el)) return null;
      const shot = shotOf(project, el.dataset.clipId!);
      return shot ? { clipId: shot.clip.id, short: !!media && !media.several && !fillsShot(media, shot) } : null;
    },
    [project, peeking],
  );

  const playing = useEditor((s) => s.playing);
  // Where media dropped at a point lands. Over a track beside the main one, which takes video at a cut, it snaps
  // like a moved clip, but not to a playing playhead, which moves on without redrawing the drop line.
  const dropAt = useCallback(
    (x: number, y: number) => {
      const el = scroller.current;
      // The full screen preview covers the timeline, which still has its place under it.
      if (!el || !project || usePreview.getState().full) return null;
      const r = el.getBoundingClientRect();
      if (x < r.left || x > r.right || y < r.top || y > r.bottom) return null;
      let trackId: string | null = null;
      for (const [id, row] of rows.current) {
        const rr = row.getBoundingClientRect();
        if (y >= rr.top && y <= rr.bottom) trackId = id;
      }
      const lane = overlayLane.current?.getBoundingClientRect();
      const over = lane && y >= lane.top && y <= lane.bottom && allClips(project).length > 0 ? ("overlay" as const) : undefined;
      const t = timeAt(x);
      const edges = [0, ...(playing ? [] : [useEditor.getState().timeUs]), ...project.tracks.flatMap((tr) => (isCaptionTrack(tr) ? [] : tr.clips.flatMap((c) => [c.startUs, c.startUs + c.durationUs])))];
      const snapped = snapping && (over || (trackId && trackId !== MAIN_TRACK)) ? snap(t, edges, (SNAP_PX / zoom) * US) : null;
      return { trackId, startUs: Math.round(snapped ?? t), over };
    },
    [project, playing, snapping, timeAt, zoom],
  );

  // Media dragged from the media panel lands here.
  useEffect(
    () =>
      addDropResolver((x, y, media) => {
        const place = dropAt(x, y);
        if (!place) return null;
        const fill = fillTarget(x, y, media)?.clipId;
        return fill ? { ...place, replaceId: null, fillId: fill } : { ...place, replaceId: replaceTarget(x, y, media)?.clipId ?? null };
      }),
    [dropAt, replaceTarget, fillTarget],
  );

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    readView();
    const ro = new ResizeObserver(readViewBeforePaint);
    ro.observe(el);
    return () => ro.disconnect();
  }, [readView, readViewBeforePaint]);

  useLayoutEffect(() => {
    zoomAnchor.current = null;
    if (scroller.current) scroller.current.scrollLeft = zoomedLeft.current;
    readView();
  }, [zoom, readView]);

  useLayoutEffect(() => {
    const el = scroller.current;
    const { snap } = useEditor.getState();
    if (!el || !snap) return;
    const there = viewOf(snap.path, openTimelineOf(snap)?.id ?? "");
    el.scrollLeft = there?.left ?? 0;
    el.scrollTop = there?.top ?? 0;
    readView();
  }, [openKey, readView]);

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) {
        const nothingBelow = el.scrollHeight <= el.clientHeight;
        if (MAC || e.shiftKey || e.deltaX || !nothingBelow) return;
        el.scrollLeft += e.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? e.deltaY : e.deltaY * 40;
        e.preventDefault();
        return;
      }
      e.preventDefault();
      const z = useEditor.getState().zoom;
      const px = e.clientX - el.getBoundingClientRect().left - HEADER_W;
      zoomAnchor.current = { t: (el.scrollLeft + px) / z, px };
      // A touchpad sends many small deltas per gesture, a mouse wheel one large delta per notch. WebKit sends a
      // trackpad pinch as 100 px per unit of magnification, so the timeline follows the fingers.
      const dy = e.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? e.deltaY : e.deltaY * 40;
      setZoom(z * Math.min(1.15, Math.max(1 / 1.15, Math.exp(-dy * 0.01))));
      // Already at the limit: nothing moves, and the next zoom anchors on the playhead again.
      if (useEditor.getState().zoom === z) zoomAnchor.current = null;
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [setZoom]);

  // A fade drag changes only the clip's fades; the ghost, the slot and the snap guide belong to moves and trims.
  const drag = gesture && !isFade(gesture.mode) ? gesture : null;
  const groupIds = useMemo(() => new Set(drag?.group?.map((c) => c.id)), [drag?.group]);
  const blockIds = useMemo(() => new Set(drag?.block?.map((c) => c.id)), [drag?.block]);
  const fading = gesture?.moved && isFade(gesture.mode) ? gesture : null;

  // When the focused clip is deleted, focus and select the clip that followed it on its track, else
  // the one before it, so the keyboard keeps its place. Neighbours come from the order shown before
  // the deletion, so a clip moved meanwhile counts where it was.
  useLayoutEffect(() => {
    const before = shown.current;
    shown.current = project;
    const id = focusPlace.current;
    if (!project || !before || !id) return;
    if (findClip(project, id)) {
      // A clip moved to another track is drawn anew there and keeps the focus.
      if (!document.activeElement || document.activeElement === document.body) {
        if (restacked.current === id) focusClipIn(scroller.current, id, lanesTopNow.current);
        else scroller.current?.querySelector<HTMLElement>(`[data-clip-id="${id}"]`)?.focus({ preventScroll: true });
      }
      restacked.current = null;
      return;
    }
    focusPlace.current = null;
    if (document.activeElement && document.activeElement !== document.body) return;
    const clips = [...(findClip(before, id)?.track.clips ?? [])].sort((a, b) => a.startUs - b.startUs);
    const at = clips.findIndex((c) => c.id === id);
    const next = [...clips.slice(at + 1), ...clips.slice(0, at).reverse()].find((c) => findClip(project, c.id));
    if (!next) return;
    select([next.id]);
    setFocusId(next.id);
    focusNext.current = next.id;
  }, [project, select]);
  // The clip after a deleted one may lie off screen, where only the tab stop is drawn.
  useLayoutEffect(() => {
    const id = focusNext.current;
    focusNext.current = null;
    if (id) scroller.current?.querySelector<HTMLElement>(`[data-clip-id="${id}"]`)?.focus({ preventScroll: true });
  }, [focusId]);

  const placed = useRef({ project, selection });
  const placedOn = useRef(openKey);
  useLayoutEffect(() => {
    const { project: prev, selection: prevSelection } = placed.current;
    placed.current = { project, selection };
    const el = scroller.current;
    if (!el || !prev || !project || prev === project || agentHeld || useEditor.getState().aiRun) return;
    if (placedOn.current !== openKey) return void (placedOn.current = openKey);
    const trackOf = (p: Project, id: string) => findClip(p, id)?.track.id;
    const id = [...(snap0?.select ?? []), ...prevSelection, ...selection].find((id) => trackOf(project, id) && trackOf(project, id) !== trackOf(prev, id));
    const lane = id && rows.current.get(trackOf(project, id)!);
    if (!lane) return;
    const view = el.getBoundingClientRect();
    const r = lane.getBoundingClientRect();
    const [top, bottom] = [view.top + lanesTopNow.current, view.top + el.clientHeight];
    if (r.top < top) el.scrollTop -= top - r.top;
    else if (r.bottom > bottom) el.scrollTop += r.bottom - bottom;
  }, [project, snap0, openKey, agentHeld, selection]);

  // A preview can take the focused clip off screen for a moment; when it ends, the clip gets focus back.
  useEffect(() => {
    const id = focusPlace.current;
    if (peeking || !id || (document.activeElement && document.activeElement !== document.body)) return;
    scroller.current?.querySelector<HTMLElement>(`[data-clip-id="${id}"]`)?.focus({ preventScroll: true });
  }, [peeking]);

  const trimAtCut = useCallback(
    (e: React.PointerEvent, clipId: string, edge: "trimL" | "trimR") => {
      const found = project && findClip(project, clipId);
      if (found) startClipDrag(e, found.clip, found.track.id, edge);
    },
    [project, startClipDrag],
  );

  const openMenu = useCallback((e: React.MouseEvent, clip: Clip) => {
    e.preventDefault();
    if (findClip(useEditor.getState().snap!.project, clip.id)?.track.locked) return;
    if (!useEditor.getState().selection.includes(clip.id)) useEditor.getState().select([clip.id]);
    setMenu({ clipId: clip.id, x: e.clientX, y: e.clientY });
  }, []);

  if (!project || !drawn) return <section className="pane shrink-0 bg-well" style={{ height }} />;

  const introTools = intro && (step === "rest" || step === "captions");
  const introRoomy = !intro || view.width >= 860;
  const introToolsW = introRoomy ? 470 : 300;
  const pausesShown = draws && step !== "captions" ? pausesIn(drawn) : draws ? pausesIn(drawn).filter((p) => kept.includes(p.key)) : NO_PAUSES;
  const listenedUs = found?.view.done || step !== "listen" ? duration : (found?.view.heardUntilUs ?? 0);
  const pieces = captionsWait ? mainClips(drawn).map((c) => ({ startUs: c.startUs, endUs: c.startUs + c.durationUs })) : NO_PIECES;

  // The video ends at its last picture or text; music running past it is cut on export.
  const videoEnd = projectDuration(drawn);
  const endX = (videoEnd / US) * zoom;
  const pastEnd = videoEnd > 0 && duration > videoEnd;
  const tick = tickStep(zoom);
  const firstTick = Math.floor(Math.max(0, view.left - 100) / zoom / tick) * tick;
  const lastTick = (view.left + view.width + 100) / zoom;
  const ticks: number[] = [];
  for (let t = firstTick; t <= lastTick; t += tick) ticks.push(Math.round(t * 1000) / 1000);

  const layout = mainLayout(project, drag, minUs);
  const fadeUs = fading ? dragFade(fading) : 0;
  const fadeContent = fading?.clip.content.type === "media" ? fading.clip.content : null;
  const fades = fading && fadeContent ? { inUs: fading.mode === "fadeIn" ? fadeUs : fadeContent.fadeInUs, outUs: fading.mode === "fadeOut" ? fadeUs : fadeContent.fadeOutUs } : undefined;
  // A main-track clip trimmed at its end shows where it ends up; elsewhere the ghost follows the pointer.
  // Selected main-track clips moved together show as one ghost of them back to back; the selected clips of another
  // track, or main-track clips taken onto another track, keep the time between them.
  const block = drag?.moved && packs(drag) ? drag : null;
  const spread = drag?.moved && !block && drag.block ? drag.block : null;
  const ghostTiming = !drag?.moved
    ? null
    : block
      ? { startUs: blockStart(block), durationUs: blockLength(block.block) }
      : spread
        ? { startUs: Math.max(0, spread[0].startUs + drag.dxUs), durationUs: blockSpan(spread) }
        : (drag.mode !== "move" && layout?.timing.get(drag.clip.id)) || dragResult(drag, minUs);
  // The selected clips on other tracks follow the time the first selected main-track clip moves when they go in.
  const groupShiftUs = !ghostTiming || !drag?.group
    ? 0
    : block && layout?.slotUs != null
      ? layout.slotUs - block.block[0].startUs
      : ghostTiming.startUs - (spread ?? [drag.clip])[0].startUs;
  const assets = new Map(project.assets.map((a) => [a.id, a]));
  const drawnAssets = drawn === project ? assets : new Map(drawn.assets.map((a) => [a.id, a]));
  const missingIds = new Set(snap0?.missing);
  const chosen = new Set(selection);
  /** What a clip's view needs of the project around it. */
  const around = (clip: Clip, track: Track, startUs = clip.startUs, from = assets) => {
    const asset = clip.content.type === "media" ? from.get(clip.content.assetId) : undefined;
    return { track: clipTrack(track), asset, missing: !!asset && missingIds.has(asset.id), follows: continuesOn(track, clip, startUs) };
  };
  /** The ghosts of what the drag carries: the clip, or the selected clips of its track at their times. */
  const carried = (track: Track, height: number) =>
    drag &&
    ghostTiming &&
    (spread ?? [drag.clip]).map((clip) => (
      <ClipView
        key={clip.id}
        clip={clip}
        {...around(clip, track, spread ? clip.startUs + groupShiftUs : ghostTiming.startUs)}
        zoom={zoom}
        height={height}
        visible={visible}
        selected
        ghost
        timing={spread ? { startUs: clip.startUs + groupShiftUs, durationUs: clip.durationUs } : ghostTiming}
      />
    ));
  const gapBelow = drag?.moved && drag.target && typeof drag.target === "object" ? drag.target.below : null;
  const ghostTrackId = drag?.moved && !gapBelow ? (drag.target === undefined ? drag.trackId : (drag.target as string | null)) : null;
  const replacing = assetDrag ? (fillTarget(assetDrag.x, assetDrag.y, dragMedia) ?? replaceTarget(assetDrag.x, assetDrag.y, dragMedia)) : null;
  // Media dropped on the magnetic main track goes in at a cut, so the line shows that cut.
  const place = assetDrag && !replacing ? dropAt(assetDrag.x, assetDrag.y) : null;
  const dropTime = !place
    ? null
    : place.trackId !== MAIN_TRACK
      ? place.startUs
      : (() => {
          const main = mainClips(project);
          const i = mainInsertIndex(main, place.startUs);
          return i < main.length ? main[i].startUs : main.reduce((end, c) => Math.max(end, c.startUs + c.durationUs), 0);
        })();
  const emptyTimeline = allClips(drawn).length === 0;
  const overlayLaneShown = overlayLaneShownFor(drawn, cover, !!peekShown);
  const dragTrack = drag ? project.tracks.find((t) => t.id === drag.trackId) : undefined;
  const dragKind = dragTrack?.kind ?? null;
  const laneOffered = !emptyTimeline && ((!!assetDrag && dragMedia?.kind !== "audio") || (!!drag?.moved && drag.mode === "move" && dragKind === "video"));
  const overLane = !locked && ((!!place?.over && dragMedia?.kind !== "audio") || !!drag?.onLane);
  const laneRow = overlayLaneShown && !intro && (
    <div key="overlay-lane" data-lane data-arrives className={`relative flex shrink-0 ${overlayH < OVERLAY_LANE_H + ROW_GAP ? "overflow-clip" : ""}`} style={{ height: overlayH }}>
      <div className="sticky left-0 z-[47] flex shrink-0 items-center bg-well pl-[5px]" style={{ width: HEADER_COL }}>
        {!emptyTimeline && <OverlayButton locked={locked} />}
      </div>
      <div ref={overlayLane} data-lane data-testid="overlay-lane" className="relative flex-1" style={{ marginBlock: ROW_GAP / 2, marginLeft: LANE_PAD }}>
        {laneOffered && (
          <div
            className={`pointer-events-none absolute inset-y-0 right-1 left-0 flex items-center rounded-[6px] border text-[12px] transition-colors duration-[120ms] ease-out ${
              overLane ? "border-accent bg-accent/15 text-fg" : "border-dashed border-white/15 text-muted"
            }`}
          >
            <span className="sticky px-3" style={{ left: HEADER_W }}>
              {locked ? lockWhy : overLane ? "Drop to put it over the video" : "Drag a video or picture here to put it over the video"}
            </span>
          </div>
        )}
        {place?.over && dropTime !== null && (
          <div data-testid="drop-line" className="pointer-events-none absolute inset-y-0 z-30 w-0.5 bg-accent" style={{ left: (dropTime / US) * zoom }} />
        )}
      </div>
    </div>
  );
  // One tab stop for all clips: the last focused, else the first selected, else the first main-track clip.
  const known = (id: string | null | undefined) => !!id && allClips(project).some((c) => c.id === id);
  const tabStop = known(focusId) ? focusId : known(selection[0]) ? selection[0] : (mainClips(project)[0]?.id ?? tracks.find((t) => t.clips.length > 0)?.clips[0]?.id ?? null);

  const focusClip = (id: string) => {
    const el = scroller.current;
    const to = findClip(project, id)?.clip;
    // Only clips in view are drawn, so the one to focus comes into view first.
    if (el && to && !el.querySelector(`[data-clip-id="${id}"]`)) {
      const x = (to.startUs / US) * zoom;
      el.scrollLeft = x < view.left ? Math.max(0, x - 24) : x - lanesShown + Math.min((to.durationUs / US) * zoom, lanesShown - 48) + 24;
      readViewBeforePaint();
    }
    focusClipIn(el, id, lanesTop);
  };

  // Arrows move between clips and select the one they reach, so Delete, S, Q, W and Ctrl+D act on
  // the clip with focus. Ctrl+arrows move focus only, to add clips with Shift+Enter; Alt+←/→
  // nudge and Alt+↑/↓ move it a layer; the Menu key or Shift+F10 opens the clip menu. The keys stop here, so the playhead does
  // not also step.
  const onClipKey = (e: React.KeyboardEvent) => {
    if (cover) return;
    const id = (e.target as HTMLElement).getAttribute?.("data-clip-id");
    const found = id ? tracks.flatMap((t) => t.clips.map((c) => [t, c] as const)).find(([, c]) => c.id === id) : undefined;
    if (!found || e.metaKey) return;
    const [track, clip] = found;
    const arrow = e.key === "ArrowLeft" || e.key === "ArrowRight" || e.key === "ArrowUp" || e.key === "ArrowDown";
    if ((e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      if (track.locked) return;
      if (!useEditor.getState().selection.includes(clip.id)) select([clip.id]);
      const r = (e.target as HTMLElement).getBoundingClientRect();
      setMenu({ clipId: clip.id, x: r.left + 8, y: r.bottom - 4 });
    } else if (e.ctrlKey) {
      if (!arrow || e.altKey || e.shiftKey) return;
      e.preventDefault();
      e.stopPropagation();
      const next = neighbour(tracks, track, clip, e.key);
      if (next) focusClip(next.id);
    } else if (arrow && e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "ArrowUp" || e.key === "ArrowDown") {
        if (!e.shiftKey) restack(clip.id, e.key === "ArrowUp", () => (restacked.current = clip.id));
      } else nudge(clip.id, e.key === "ArrowLeft" ? -1 : 1, e.shiftKey);
    } else if (arrow && !e.shiftKey) {
      e.preventDefault();
      e.stopPropagation();
      const next = neighbour(tracks, track, clip, e.key);
      if (next) {
        focusClip(next.id);
        select([next.id]);
      }
    } else if (e.key === "Enter") {
      e.preventDefault();
      const sel = useEditor.getState().selection;
      if (e.shiftKey) select(sel.includes(clip.id) ? sel.filter((s) => s !== clip.id) : [...sel, clip.id]);
      else select([clip.id]);
    }
  };
  // Changes the lanes draw out of view are named, with the side to scroll to; the timeline itself stays where it is.
  const peekLines = (() => {
    if (!described || !peekShown) return null;
    const lane: [number, number] = [view.left, view.left + view.width - HEADER_W];
    let before = 0;
    let after = 0;
    for (const t of drawn.tracks)
      for (const c of t.clips) {
        if (!described.marks.has(c.id)) continue;
        if (((c.startUs + c.durationUs) / US) * zoom < lane[0]) before++;
        else if ((c.startUs / US) * zoom > lane[1]) after++;
      }
    const off = (n: number, side: string) => `${n} changed clip${n === 1 ? "" : "s"} off screen, to the ${side}`;
    return [...described.lines, ...(before ? [off(before, "left")] : []), ...(after ? [off(after, "right")] : [])];
  })();
  // A sound clip's name has its own row, so its ghost needs an audio row's height to keep its waveform.
  const ghostHeight = dragKind === "audio" ? rowHeight(dragTrack!, compact) : 40;
  const picked = selection.flatMap((id) => {
    const found = findClip(project, id);
    return found ? [found] : [];
  });
  const detachable = picked.filter((f) => !detachBlocker(project, f.clip)).map((f) => f.clip.id);
  const detachLabel = detachable.length
    ? detachable.length === 1
      ? "Detach audio"
      : `Detach audio of ${detachable.length} clips`
    : picked.length === 1
      ? `Detach audio: ${detachBlocker(project, picked[0].clip)?.toLowerCase()}`
      : picked.length
        ? "Detach audio: none of the selected clips has sound to detach"
        : "Detach audio: select a video first";
  const toReplace = picked.length === 1 ? picked[0] : null;
  const replaceBlocked = replaceBlocker(project, selection);
  const deleteLabel = cut ? withKey("Delete transition", "delete") : selection.length ? withKey("Delete selection", "delete") : "Delete: select a clip first";
  // While the AI edits, the editing buttons say so instead of what they would need.
  const lockedLabel = (action: string) => (elsewhere ? `${action}: you're editing on ${elsewhere}` : `${action}: the AI is editing`);
  const linked = !project.unlinked;

  return (
    <section className="pane relative flex shrink-0 flex-col overflow-hidden bg-well" style={{ height }} aria-label="Timeline">
      {!cover && !intro && <TimelineTabs />}
      <div
        ref={toolbar}
        data-timeline-toolbar
        data-running={running || undefined}
        className="group/tools @container relative flex h-14 shrink-0 items-center gap-1.5 border-b border-white/[.09] px-3 pt-px [@media(max-height:720px)]:h-11"
      >
        {(!intro || introTools) && (
        <div data-arrives data-leaves={intro || undefined} className={`flex items-center ${intro ? "shrink-0" : "@container/edit flex-1 basis-0"} ${cover ? "min-w-0" : ""}`} style={cover ? undefined : { minWidth: intro ? introToolsW : TOOLS_MIN }}>
          {cover ? (
            <p className="min-w-0 truncate pl-1.5 text-[12px] text-muted">
              {coverFromImage ? "Moving the playhead keeps the image; Use frame takes this frame." : "Click or drag on the timeline to choose the cover's frame."}
            </p>
          ) : (
            <LockReason.Provider value={locked ? lockWhy : null}>
              <div
                data-timeline-tools
                data-locked={locked || undefined}
                className="flex h-9 shrink-0 items-center gap-1 rounded-full bg-white/[.045] pr-1 pl-2 shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] data-locked:bg-white/[.016] data-locked:shadow-[inset_0_0_0_1px_rgb(255_255_255/.025)]"
              >
                <HistoryButton redo={false} locked={locked} lines={peekShown && !peekShown.redo ? peekLines : null} onPeek={setPeek} className={HISTORY} />
                <HistoryButton redo locked={locked} lines={peekShown?.redo ? peekLines : null} onPeek={setPeek} className={HISTORY} />
                <span aria-hidden className={`${DIVIDER} ${EDITS}`} />
                <IconButton
                  round
                  label={locked ? lockedLabel("Split") : splitBlocked ? `Split: ${splitBlocked}` : withKey("Split at playhead", "split")}
                  disabled={!!splitBlocked}
                  onClick={splitAtPlayhead}
                  className={`${LABELLED} ${EDITS}`}
                >
                  <Scissors size={16} className="shrink-0" />
                  <span className={introRoomy ? TOOL_LABEL : "hidden"}>Split</span>
                  {intro && keyOf("split") && <span className={TOOL_KEY}>{capText(keyOf("split")!)}</span>}
                </IconButton>
                <IconButton
                  round
                  label={locked ? lockedLabel("Trim left") : splitBlocked ? `Trim left: ${splitBlocked}` : withKey("Trim left of playhead", "deleteLeft")}
                  disabled={!!splitBlocked}
                  onClick={() => deleteSide("left")}
                  className={`${LABELLED} ${EDITS}`}
                >
                  <PanelLeftClose size={16} className="shrink-0" />
                  <span className={introRoomy ? TOOL_LABEL : "hidden"}>Trim left</span>
                  {intro && keyOf("deleteLeft") && <span className={TOOL_KEY}>{capText(keyOf("deleteLeft")!)}</span>}
                </IconButton>
                <IconButton
                  round
                  label={locked ? lockedLabel("Trim right") : splitBlocked ? `Trim right: ${splitBlocked}` : withKey("Trim right of playhead", "deleteRight")}
                  disabled={!!splitBlocked}
                  onClick={() => deleteSide("right")}
                  className={`${LABELLED} ${EDITS}`}
                >
                  <PanelRightClose size={16} className="shrink-0" />
                  <span className={introRoomy ? TOOL_LABEL : "hidden"}>Trim right</span>
                  {intro && keyOf("deleteRight") && <span className={TOOL_KEY}>{capText(keyOf("deleteRight")!)}</span>}
                </IconButton>
                {!intro && (
                <>
                <IconButton
                  round
                  label={locked ? lockedLabel("Freeze frame") : freezeBlocked ? `Freeze frame: ${freezeBlocked}` : withKey("Freeze frame", "freeze")}
                  disabled={!!freezeBlocked}
                  onClick={() => void freezeAtPlayhead()}
                  className={`${TOOL} ${QUIET} ${EDITS}`}
                >
                  <Snowflake size={16} />
                </IconButton>
                <IconButton round label={locked ? lockedLabel("Delete") : deleteLabel} disabled={selection.length === 0 && !cut} onClick={deleteSelection} className={`${TOOL} ${QUIET} ${EDITS}`}>
                  <Trash2 size={16} />
                </IconButton>
                <span aria-hidden className={`${DIVIDER} ${CLIP_TOOLS}`} />
                <IconButton
                  round
                  label={locked ? lockedLabel("Duplicate") : selection.length ? withKey("Duplicate", "duplicate") : "Duplicate: select a clip first"}
                  disabled={selection.length === 0}
                  onClick={duplicateSelection}
                  className={`${TOOL} ${QUIET} ${CLIP_TOOLS}`}
                >
                  <Copy size={16} />
                </IconButton>
                <IconButton
                  round
                  label={locked ? lockedLabel("Detach audio") : detachLabel}
                  disabled={detachable.length === 0}
                  onClick={() => void detachAudio(detachable)}
                  className={`${TOOL} ${QUIET} ${CLIP_TOOLS}`}
                  data-detach-audio
                >
                  <Music2 size={16} />
                </IconButton>
                <IconButton
                  round
                  label={locked ? lockedLabel("Replace media") : replaceBlocked ? `Replace media: ${replaceBlocked.toLowerCase()}` : "Replace media…"}
                  disabled={!!replaceBlocked}
                  onClick={() => toReplace && void pickAndReplace(toReplace.clip.id, toReplace.track.kind === "audio")}
                  className={`${TOOL} ${QUIET} ${CLIP_TOOLS}`}
                  data-replace-media
                >
                  <RotateCw size={16} />
                </IconButton>
                <span aria-hidden className={`${DIVIDER} ${SNAP}`} />
                <IconButton
                  round
                  label={snapping ? "Snapping on" : "Snapping off"}
                  active={snapping}
                  onClick={() => setSnapping(!snapping)}
                  className={`${LABELLED} ${SNAP} ${snapping ? ON : ""}`}
                >
                  <Magnet size={16} className="shrink-0" />
                  <span className={TOOL_LABEL}>Snap</span>
                </IconButton>
                </>
                )}
              </div>
            </LockReason.Provider>
          )}
        </div>
        )}
        {intro && nextMove && (
          <NextMove move={nextMove} project={drawn} floating={!introTools} at={moveAt === null ? null : 1 + HEADER_W + (moveAt / US) * zoom - view.left} width={view.width + 12} />
        )}
        {!intro && <AiRunCapsule className="h-9" short={shortRun} />}
        {!intro && (
        <div ref={rightTools} data-arrives className={`flex shrink-0 items-center gap-1 ${RIGHT}`}>
          {!cover && (
            <IconButton
              round
              className={`${SIDE_TOOLS} ${QUIET}`}
              label={locked ? lockedLabel(linked ? "Unlink tracks" : "Link tracks") : linked ? "Tracks linked: main-track trims and deletes move the other tracks too" : "Tracks unlinked: main-track trims and deletes leave the other tracks in place"}
              aria-pressed={linked}
              disabled={locked}
              onClick={() => void toggleTrackLink()}
              data-track-link
            >
              {linked ? <Link2 size={16} /> : <Link2Off size={16} />}
            </IconButton>
          )}
          {!cover && <NewTimelineButton className={`${SIDE_TOOLS} ${QUIET}`} />}
          {!cover && (
            <IconButton
              round
              className={`${SIDE_TOOLS} ${chaptersShown && !voiceoverOpen ? ON : QUIET}`}
              label={voiceoverBusy ? `Chapters for YouTube: ${chaptersBlocked() ?? ""}` : "Chapters for YouTube"}
              active={chaptersShown && !voiceoverOpen}
              disabled={voiceoverBusy}
              onClick={() => (chaptersShown && !voiceoverOpen ? useChapters.setState({ open: false }) : openChapters())}
              data-chapters-timeline
            >
              <ListVideo size={16} />
            </IconButton>
          )}
          {!cover && (
            <IconButton
              round
              className={`${SIDE_TOOLS} ${voiceoverOpen ? ON : QUIET}`}
              label={voiceoverOpen ? "Close voiceover" : locked ? lockedLabel("Voiceover") : "Voiceover: record it or have text read aloud"}
              active={voiceoverOpen}
              disabled={voiceoverOpen ? voiceoverBusy : locked}
              onClick={() => void (voiceoverOpen ? closeVoiceover() : openVoiceover())}
              data-voiceover-button
            >
              <Mic size={16} />
            </IconButton>
          )}
          <IconButton round label={withKey("Zoom out", "zoomOut")} onClick={() => setZoom(zoom / 1.3)} className={`h-7 w-7 ${QUIET} ${ZOOM}`}>
            <ZoomOut size={17} />
          </IconButton>
          <RangeInput
            label="Timeline zoom"
            min={0}
            max={Math.log(600 / MIN_ZOOM)}
            step={0.01}
            value={Math.log(zoom / MIN_ZOOM)}
            valueText={`${Math.round(zoom)} pixels per second`}
            onChange={(v) => setZoom(MIN_ZOOM * Math.exp(v))}
            className={`range-zoom mx-0.5 w-[119px] ${SLIDER}`}
          />
          <IconButton round label={withKey("Zoom in", "zoomIn")} onClick={() => setZoom(zoom * 1.3)} className={`h-7 w-7 ${QUIET} ${ZOOM}`}>
            <ZoomIn size={17} />
          </IconButton>
          <IconButton
            round
            label="Fit timeline to view"
            disabled={duration === 0}
            className={`h-7 w-7 ${SIDE_TOOLS} ${QUIET}`}
            onClick={() => {
              const w = (scroller.current?.clientWidth ?? 800) - HEADER_W - 40;
              zoomAnchor.current = { t: 0, px: 0 };
              setZoom(w / Math.max(1, duration / US));
              if (useEditor.getState().zoom === zoom && scroller.current) {
                zoomAnchor.current = null;
                scroller.current.scrollLeft = 0;
              }
            }}
          >
            <UnfoldHorizontal size={16} />
          </IconButton>
        </div>
        )}
      </div>

      <div aria-hidden className="pointer-events-none absolute right-[11px] z-10 bottom-0 h-[11px] overflow-hidden" style={{ left: 1 + HEADER_COL }}>
        <div ref={playheadTail} data-playhead-tail className="absolute inset-y-0 -left-px w-[2px] bg-playhead" />
      </div>

      <div
        ref={scroller}
        data-timeline
        data-header={HEADER_W}
        className={`relative mr-[11px] mb-px ml-px min-h-0 flex-1 overflow-auto overscroll-none ${fit !== null && !scrolls ? "overflow-x-hidden!" : ""}`}
        onScroll={readViewBeforePaint}
      >
        <div className="relative flex flex-col" style={{ width: HEADER_W + laneWidth, minHeight: "100%", "--band-w": `${Math.max(0, view.width - HEADER_COL)}px` } as CSSProperties}>
          <div
            className="sticky left-0 top-0 z-[48] flex shrink-0 items-center gap-[7px] bg-well pl-2.5 text-[12px] font-medium text-muted"
            style={{ width: HEADER_COL, height: RULER_H, marginBottom: -RULER_H }}
          >
            {!intro && (
              <>
                <Layers size={16} className="shrink-0 text-subtle" />
                {tracks.length} {tracks.length === 1 ? "track" : "tracks"}
              </>
            )}
          </div>
          <div className="sticky top-0 z-40 flex shrink-0 bg-well" style={{ height: RULER_H }}>
            <div className="shrink-0" style={{ width: HEADER_COL }} />
            <div data-ruler className="relative flex-1 cursor-pointer overflow-x-clip" onPointerDown={startScrub}>
              <div className="absolute inset-y-0 right-0" style={{ left: LANE_PAD }}>
                {ticks.map((t) => {
                  const text = formatTime(t * US, tick < 1);
                  const w = labelWidth(text, 500, 11, "Geist Mono UI");
                  const l = t === 0 ? -LANE_PAD : t * zoom - w / 2;
                  const whole = l >= view.left - LANE_PAD && l + w <= view.left + view.width - HEADER_W;
                  return (
                    <div key={t} className="absolute inset-y-0" style={{ left: t * zoom }}>
                      {whole && (
                        <span
                          data-tick-label
                          data-l={l}
                          data-r={l + w}
                          className="timecode absolute top-[5px] text-[11px] leading-[13px] font-medium whitespace-nowrap text-muted data-covered:invisible"
                          style={t === 0 ? { left: -LANE_PAD } : { left: 0, transform: "translateX(-50%)" }}
                        >
                          {text}
                        </span>
                      )}
                      <div className="absolute h-2.5 w-px bg-white/30" style={{ bottom: TICKS_BOTTOM }} />
                      <div className="absolute h-1.5 w-px bg-white/30" style={{ bottom: TICKS_BOTTOM, left: (tick * zoom) / 2 }} />
                      {MINOR_TICKS.map((i) => (
                        <div key={i} className="absolute h-[3px] w-px bg-white/[.12]" style={{ bottom: TICKS_BOTTOM, left: (i * tick * zoom) / 10 }} />
                      ))}
                    </div>
                  );
                })}
                {pastEnd && (
                  <div className="absolute inset-y-0 w-2 -translate-x-1/2" style={{ left: endX }} title={END_TIP}>
                    <div className="mx-auto h-full w-0 border-l border-dashed border-muted" />
                  </div>
                )}
                {cover &&
                  candidates.map((c) => (
                    <span
                      key={c.timeUs}
                      className="absolute bottom-0.5 h-1.5 w-1.5 -translate-x-1/2 rounded-full bg-fg/60 shadow-[0_0_0_1px_rgb(0_0_0/.5)]"
                      style={{ left: (c.timeUs / US) * zoom }}
                      title={`${formatTime(c.timeUs)} · ${Math.round(c.score * 100)} · ${candidateReason(c, cover)}`}
                    />
                  ))}
              </div>
            </div>
          </div>

          {chapterBand && <ChapterBand zoom={zoom} column={HEADER_COL} header={HEADER_W} top={RULER_H} endUs={videoEnd} />}
          <div
            className="relative flex flex-1 flex-col"
            onPointerDown={(e) => (e.target as HTMLElement).hasAttribute("data-lane") && startBoxSelect(e)}
            onKeyDown={onClipKey}
            onFocus={(e) => {
              const id = (e.target as HTMLElement).getAttribute?.("data-clip-id");
              if (!id) return;
              setFocusId(id);
              focusPlace.current = id;
            }}
            // A removed element fires no blur, so a deleted clip keeps its place for the effect below.
            onBlur={(e) => e.target.isConnected && (focusPlace.current = null)}
          >
            {drag?.moved && drag.target === null && !drag.onLane && dragKind !== "audio" && <div className="h-0.5 rounded-full bg-accent" style={{ marginLeft: HEADER_W }} title="Drop to create a new track" />}
            {tracks.map((track) => {
              const isMain = track.id === MAIN_TRACK;
              const h = isMain ? mainH : rowHeight(track, compact);
              const row = (
                <div key={track.id} data-lane className="relative flex shrink-0" style={{ height: h + ROW_GAP }}>
                  {intro && (isMain || isCaptionTrack(track)) ? <PlainHeader kind={isMain ? "main" : "captions"} width={HEADER_COL} /> : <TrackHeader track={track} width={HEADER_COL} locked={locked} />}
                  <div
                    ref={(el) => {
                      if (el) rows.current.set(track.id, el);
                      else rows.current.delete(track.id);
                    }}
                    data-lane
                    data-track-id={track.id}
                    role="listbox"
                    aria-label={`${track.name || track.kind} track`}
                    aria-multiselectable
                    className={`relative flex-1 ${assetDrag && dropTime !== null && !place?.over ? "outline-1 outline-dashed outline-white/20" : ""}`}
                    style={{ marginBlock: ROW_GAP / 2, marginLeft: LANE_PAD }}
                  >
                    <div aria-hidden className="pointer-events-none absolute inset-y-0 rounded-[6px] bg-panel" style={{ left: view.left - LANE_PAD, width: "var(--band-w)" }} />
                    {isMain && emptyTimeline && !peekShown && (
                      <div className="pointer-events-none absolute inset-1 flex items-center justify-center gap-2 rounded-[7px] border border-dashed border-white/15 text-[12px] text-muted">
                        <ArrowDownToLine size={14} className="shrink-0" />
                        Drag clips here from Media to build the cut
                      </div>
                    )}
                    {track.clips.map((clip, i) => {
                      const timing = isMain ? layout?.timing.get(clip.id) : undefined;
                      const before = cameFrom?.get(clip.id);
                      const drawnHere = inWindow(timing ?? clip) || (before && inWindow(before));
                      if (!drawnHere && clip.id !== tabStop && clip.id !== focusPlace.current && clip.id !== drag?.clip.id) return null;
                      const left = ((timing ?? clip).startUs / US) * zoom + CLIP_INSET;
                      const end = laneEnd - left;
                      if (drag?.moved && (drag.clip.id === clip.id || groupIds.has(clip.id) || blockIds.has(clip.id))) {
                        // Where the main track's layout places the clip, its old spot goes; otherwise it stays outlined.
                        if (isMain && layout) return null;
                        return (
                          <div
                            key={clip.id}
                            className="absolute inset-y-0 rounded-[7px] border border-dashed border-muted/50"
                            style={{ left: (clip.startUs / US) * zoom + CLIP_INSET, width: (clip.durationUs / US) * zoom - 2 * CLIP_INSET }}
                          />
                        );
                      }
                      return (
                        <ClipView
                          key={clip.id}
                          clip={clip}
                          {...around(clip, track, (isMain ? layout?.timing.get(clip.id)?.startUs : undefined) ?? clip.startUs, drawnAssets)}
                          nth={i + 1}
                          of={track.clips.length}
                          zoom={zoom}
                          height={h}
                          visible={visible}
                          selected={!peekShown && chosen.has(clip.id)}
                          locked={locked || !!peekShown || !!track.locked}
                          mark={described?.marks.get(clip.id) ?? pluginMarks?.get(clip.id)}
                          agentMark={recent?.ids.has(clip.id) ? recent.color : undefined}
                          replacing={clip.id === replacing?.clipId ? (replacing.short ? "short" : "replace") : undefined}
                          dimmed={!!peekShown && !described?.marks.has(clip.id)}
                          tabbable={!cover && clip.id === tabStop}
                          timing={timing}
                          laneEnd={end > 0 && end < ((timing ?? clip).durationUs / US) * zoom ? Math.round(end) : undefined}
                          fades={fading?.clip.id === clip.id ? fades : undefined}
                          soundHeight={isMain ? soundH : undefined}
                          picturesRest={isMain ? picturesRest : undefined}
                          onPointerDown={peekShown ? undefined : startClipDrag}
                          onContextMenu={peekShown ? undefined : openMenu}
                        />
                      );
                    })}
                    {/* Where a moved clip would go in on the main track: its slot and an insertion bar. */}
                    {isMain && drag?.moved && layout?.slotUs != null && (
                      <>
                        <div
                          className="pointer-events-none absolute inset-y-0 rounded-[7px] border border-dashed border-muted/50"
                          style={{ left: (layout.slotUs / US) * zoom + CLIP_INSET, width: (blockLength(drag.block ?? [drag.clip]) / US) * zoom - 2 * CLIP_INSET }}
                        />
                        <div className="pointer-events-none absolute -top-0.5 -bottom-0.5 z-20 w-0.5 -translate-x-1/2 rounded-full bg-accent" style={{ left: (layout.slotUs / US) * zoom }} />
                      </>
                    )}
                    {isMain && intro && listenedUs < duration && <Unheard x={(listenedUs / US) * zoom} width={((duration - listenedUs) / US) * zoom - CLIP_INSET} />}
                    {isMain && pausesShown.length > 0 && !drag?.moved && (
                      <PauseGhosts pauses={pausesShown} kept={intro ? kept : NONE_KEPT} next={nextMove?.next?.key ?? null} step={step} zoom={zoom} height={h} sound={soundH} visible={visible} locked={locked ? lockWhy : null} playheadUs={headUs.current} />
                    )}
                    {isMain && (intro || justDone) && whole > duration && !assetDrag && !drag?.moved && <Shorter x={(duration / US) * zoom + 4} width={((whole - duration) / US) * zoom - 5} height={h} us={whole - duration} />}
                    {isMain && !intro && !drag?.moved && !peekShown && <CutMarkers project={drawn} zoom={zoom} locked={locked} visible={visible} selection={selection} onTrim={trimAtCut} />}
                    {drag?.moved && ghostTrackId === track.id && !block && carried(track, h)}
                    {isMain &&
                      ghostTiming &&
                      block?.block.map((clip, i) => (
                        <ClipView
                          key={clip.id}
                          clip={clip}
                          {...around(clip, track, ghostTiming.startUs + blockLength(block.block.slice(0, i)))}
                          zoom={zoom}
                          height={h}
                          visible={visible}
                          selected
                          ghost
                          timing={{ startUs: ghostTiming.startUs + blockLength(block.block.slice(0, i)), durationUs: clip.durationUs }}
                        />
                      ))}
                    {/* The group's ghosts keep their own times and shift together, so they do not re-render as the pointer moves.
                        The layer has no width of its own, so shifting it does not widen the lanes. */}
                    {drag?.moved && ghostTiming && drag.group && (
                      <div className="pointer-events-none absolute inset-y-0 left-0 z-30" style={{ transform: `translateX(${(groupShiftUs / US) * zoom}px)` }}>
                        {track.clips
                          .filter((clip) => groupIds.has(clip.id))
                          .map((clip) => (
                            <ClipView key={clip.id} clip={clip} {...around(clip, track)} zoom={zoom} height={h} visible={visible} selected ghost />
                          ))}
                      </div>
                    )}
                  </div>
                  {gapBelow === track.id && ghostTiming && (
                    <div
                      className="pointer-events-none absolute -bottom-0.5 z-20 h-1 rounded-full bg-accent"
                      title="Drop to create a new track here"
                      data-testid="track-gap"
                      style={{ left: HEADER_W + (ghostTiming.startUs / US) * zoom, width: Math.max(4, (ghostTiming.durationUs / US) * zoom) }}
                    />
                  )}
                </div>
              );
              const ghostRow = isMain && intro && captionRow > 1 && (
                <div key="waiting-captions" data-lane className={`relative flex shrink-0 ${captionRow < captionH ? "overflow-clip" : ""}`} style={{ height: captionRow }}>
                  <PlainHeader kind="captions" width={HEADER_COL} />
                  <div className="relative flex-1" style={{ marginTop: ROW_GAP / 2, height: captionH, marginLeft: LANE_PAD }}>
                    <div aria-hidden className="pointer-events-none absolute inset-y-0 rounded-[6px] bg-panel" style={{ left: view.left - LANE_PAD, width: "var(--band-w)" }} />
                    {captionsWait && <CaptionGhosts captions={waiting?.epoch === snap0?.sessionEpoch ? (waiting?.list ?? null) : null} pieces={pieces} zoom={zoom} height={captionH} visible={visible} turning={turning} />}
                  </div>
                </div>
              );
              return isMain ? [laneRow, ghostRow, row] : row;
            })}
            {songOffered && !assetDrag && !drag?.moved && (
              <div data-lane data-arrives className="relative flex shrink-0" style={{ height: (compact ? 40 : SONG_ROW) + ROW_GAP }}>
                <PlainHeader kind="music" width={HEADER_COL} />
                <div data-lane className="relative flex-1" style={{ marginBlock: ROW_GAP / 2, marginLeft: LANE_PAD }}>
                  <SongLane width={Math.max(24, (videoEnd / US) * zoom - 2)} height={compact ? 40 : SONG_ROW} locked={locked ? lockWhy : null} />
                </div>
              </div>
            )}
            {drag?.moved && drag.target === null && dragKind === "audio" && (
              <div data-testid="new-audio-track" className="pointer-events-none relative flex shrink-0" style={{ height: ghostHeight + ROW_GAP }}>
                <div className="sticky left-0 z-[47] shrink-0 bg-well" style={{ width: HEADER_COL }} />
                <div className="relative flex-1" style={{ marginLeft: LANE_PAD }}>
                  <div className="h-0.5 rounded-full bg-accent" />
                  {carried(dragTrack!, ghostHeight)}
                </div>
              </div>
            )}
            <RecordingLane zoom={zoom} />
            {/* The header column runs on below the last track, so nothing scrolled under it shows through. */}
            <div data-lane className="flex flex-1" style={{ minHeight: drag?.moved && drag.mode === "move" && dragKind === "audio" ? ghostHeight : undefined }}>
              <div className="sticky left-0 z-[47] shrink-0 bg-well" style={{ width: HEADER_COL }} />
            </div>
          </div>

          {/* In the cover editor the lanes only choose the frame; clips cannot be selected, moved or trimmed. */}
          {cover && <div className="absolute bottom-0 right-0 z-[41] cursor-pointer" style={{ left: HEADER_COL, top: RULER_H }} onPointerDown={startScrub} data-testid="cover-scrub" />}

          {drag?.moved && drag.target === null && dragKind !== "audio" && ghostTiming && (
            <div className="pointer-events-none absolute z-30" style={{ left: HEADER_W, top: lanesTop, height: ghostHeight, width: laneWidth }}>
              {carried(dragTrack!, ghostHeight)}
            </div>
          )}

          {/* Past the video's end: dimmed above the clips, below the track headers. */}
          {pastEnd && (
            <div
              className="pointer-events-none absolute bottom-0 z-[15] border-l border-dashed border-muted bg-black/30"
              style={{ left: HEADER_W + endX, top: lanesTop, width: laneWidth - endX }}
            />
          )}

          {box && <div data-box className="pointer-events-none absolute z-[35] rounded-[3px] border border-accent bg-accent/15 shadow-[0_0_0_1px_rgb(0_0_0/.45)]" style={box} />}

          {/* Snap guide */}
          {drag?.moved && drag.snapUs !== null && (
            <div className="pointer-events-none absolute bottom-0 top-0 z-30 w-px bg-warn shadow-[0_0_0_1px_rgba(0,0,0,0.55)]" style={{ left: HEADER_W + (drag.snapUs / US) * zoom }} />
          )}

          {/* Drop position for media dragged from the panel */}
          {dropTime !== null && !place?.over && <div data-testid="drop-line" className="pointer-events-none absolute bottom-0 top-0 z-30 w-0.5 bg-accent" style={{ left: HEADER_W + (dropTime / US) * zoom }} />}

          <Playhead zoom={zoom} scroller={scroller} tail={playheadTail} follow={!box} fraction={tick < 1} glides={intro} atUs={drag?.moved && drag.mode === "trimL" && drag.trackId === MAIN_TRACK && ghostTiming && !locked && !playing ? ghostTiming.startUs : null} />

          {drag?.moved && ghostTiming && (
            // Pinned to the edge being dragged: the start for a move or left trim, the end for a right trim.
            <div
              className={`tabular pointer-events-none absolute z-50 rounded-md bg-black/80 px-1.5 py-0.5 text-[11px] font-medium text-fg ${drag.mode === "trimR" ? "-translate-x-full" : ""}`}
              style={{ left: HEADER_W + ((drag.mode === "trimR" ? ghostTiming.startUs + ghostTiming.durationUs : ghostTiming.startUs) / US) * zoom, top: 2 }}
            >
              {drag.mode === "move" ? formatTime(layout?.slotUs ?? ghostTiming.startUs) : formatDuration(ghostTiming.durationUs)}
            </div>
          )}
          {fading && (
            // Pinned to the end of the fade, like a trim's tooltip to its edge.
            <div
              className={`tabular pointer-events-none absolute z-50 rounded-md bg-black/80 px-1.5 py-0.5 text-[11px] font-medium text-fg ${fading.mode === "fadeOut" ? "-translate-x-full" : ""}`}
              style={{ left: HEADER_W + ((fading.mode === "fadeIn" ? fading.clip.startUs + fadeUs : fading.clip.startUs + fading.clip.durationUs - fadeUs) / US) * zoom, top: 2 }}
            >
              {fading.mode === "fadeIn" ? "Fade in" : "Fade out"} {formatDuration(fadeUs)}
            </div>
          )}
        </div>
      </div>
      {menu && <ClipMenu at={menu} onClose={closeMenu} />}
    </section>
  );
}
