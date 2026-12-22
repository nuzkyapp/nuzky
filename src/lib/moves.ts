import { MAIN_TRACK, findClip, mainClips } from "./project";
import { isRetimed, retime } from "./retime";
import { stepFrame } from "./time";
import type { Clip, EditCmd, Project, Track } from "./types";

// Where clips go when they are moved and trimmed on the timeline, as the engine will put them: the desktop's timeline
// and the phone's (mobile/src/editor/Timeline.tsx) draw a drag with these and send the edits they make.

/** Clips being moved along the timeline. */
export interface Moving {
  clip: Clip;
  trackId: string;
  dxUs: number;
  /** undefined: same track, null: a new track, string: another track, `below`: a new track right below that one. */
  target: string | null | { below: string } | undefined;
  /** Set when a selected clip moves the selection: the selected clips on the other tracks off the main track, which
   * it takes along by the same time on their tracks. Grabbed off the main track, selected main-track clips stay, as
   * they sit back to back. */
  group: Clip[] | null;
  /** Set when a selected clip moves the selection: the selected clips of its track in their order, the grabbed one
   * among them. They go onto `target` together keeping the time between them; without one, main-track clips go in
   * together where the first of them lands and other clips move along their track like `group`. */
  block: Clip[] | null;
}

/** Where the engine puts a clip moved or added to the magnetic main track: before the first other clip whose middle is later. */
export function mainInsertIndex(others: Clip[], startUs: number) {
  const i = others.findIndex((c) => c.startUs + c.durationUs / 2 > startUs);
  return i < 0 ? others.length : i;
}

/**
 * Where main-track clips moved to `startUs` go in: before `others[at]`, the clips that stay, from `slotUs` on, and
 * not before `fromUs`.
 */
export function mainSlot(main: Clip[], moving: ReadonlySet<string>, startUs: number, fromUs = 0) {
  const others = main.filter((c) => !moving.has(c.id));
  let at = mainInsertIndex(others, startUs);
  let slotUs = others.slice(0, at).reduce((t, c) => t + c.durationUs, 0);
  for (; slotUs < fromUs && at < others.length; at++) slotUs += others[at].durationUs;
  return { others, at, slotUs };
}

/** Whether a drag of several clips puts the selected main-track clips back in together where the first of them lands. */
export const packs = <T extends Moving>(d: T): d is T & { block: Clip[] } => !!d.block && d.target === undefined && d.trackId === MAIN_TRACK;

/** How early the selected main-track clips may go in so the selected clips that follow them stop at the start no sooner. */
export const blockFloor = (d: Moving & { block: Clip[] }) => (d.group?.length ? d.block[0].startUs - Math.min(...d.group.map((c) => c.startUs)) : 0);

export const blockLength = (block: Clip[]) => block.reduce((t, c) => t + c.durationUs, 0);

/** From the start of the first of the clips to the end of the last, as they keep the time between them. */
export const blockSpan = (block: Clip[]) => block[block.length - 1].startUs + block[block.length - 1].durationUs - block[0].startUs;

/** Where the selected main-track clips would start put back to back around the grabbed one, which stays in place. */
export const blockLead = (block: Clip[], grabbed: Clip) => grabbed.startUs - blockLength(block.slice(0, Math.max(0, block.findIndex((c) => c.id === grabbed.id))));

/** Where a drag of several main-track clips has the first of them, back to back with the others. */
export const blockStart = (d: Moving & { block: Clip[] }) => Math.max(0, blockLead(d.block, d.clip) + d.dxUs);

/**
 * The edits that put the main-track clips `ids` together, in their order, right before the main-track clip
 * `before` (at the end without one), and move the clips `along` off the main track by the time the first of them
 * moves. The engine puts each moved clip before the first other clip whose middle is later and packs the track
 * after every move, so each clip goes in at the start `before` has by then. Every move also shortens transitions to
 * the clips before them for the moment, so the transitions are set again once the clips are in place; the first clip
 * cannot take one, so clips at the start that are already in place do not move. Null when nothing would change.
 */
export function moveBlock(project: Project, ids: string[], before: string | null, along: string[]): EditCmd[] | null {
  let order = mainClips(project);
  const block = order.filter((c) => ids.includes(c.id));
  const rest = order.filter((c) => !ids.includes(c.id));
  const at = before === null ? rest.length : rest.findIndex((c) => c.id === before);
  if (block.length === 0 || at < 0) return null;
  const placed = [...rest.slice(0, at), ...block, ...rest.slice(at)];
  const kept = placed.findIndex((c, i) => c.id !== order[i].id);
  if (kept < 0) return null;
  const shiftUs = rest.slice(0, at).reduce((t, c) => t + c.durationUs, 0) - block[0].startUs;
  const cmds: EditCmd[] = [];
  for (const clip of block.filter((c) => !placed.slice(0, kept).includes(c))) {
    const startUs = before === null ? Math.max(...order.map((c) => c.startUs + c.durationUs)) : order.find((c) => c.id === before)!.startUs;
    cmds.push({ type: "moveClip", clipId: clip.id, trackId: MAIN_TRACK, startUs });
    const next = order.filter((c) => c.id !== clip.id);
    next.splice(before === null ? next.length : next.findIndex((c) => c.id === before), 0, clip);
    let t = 0;
    order = next.map((c) => ({ ...c, startUs: (t += c.durationUs) - c.durationUs }));
  }
  for (const c of order.slice(1)) if (c.transitionIn) cmds.push({ type: "setTransition", clipId: c.id, transition: c.transitionIn });
  const others = along.filter((id) => (findClip(project, id)?.track.id ?? MAIN_TRACK) !== MAIN_TRACK);
  if (others.length > 0 && shiftUs !== 0) cmds.push({ type: "moveClips", clipIds: others, offsetUs: shiftUs });
  return cmds;
}

function newTrackFor(project: Project, from: Track) {
  if (from.kind === "video") return { trackId: from.id, newTrack: "above" as const };
  const kin = project.tracks.filter((t) => (t.kind === "audio") === (from.kind === "audio"));
  return { trackId: kin[kin.length - 1].id, newTrack: from.kind === "audio" ? ("below" as const) : ("above" as const) };
}

/**
 * The edits that take the clips `ids` of the track `from` onto `target` by `offsetUs`, keeping the time between
 * them, and move the clips `along` on other tracks by the same time.
 */
export function liftBlock(project: Project, from: Track, ids: string[], along: string[], offsetUs: number, target: Exclude<Moving["target"], undefined>): EditCmd[] {
  const onto = target === null ? newTrackFor(project, from) : typeof target === "object" ? { trackId: target.below, newTrack: "below" as const } : { trackId: target };
  const cmds: EditCmd[] = along.length > 0 && offsetUs !== 0 ? [{ type: "moveClips", clipIds: along, offsetUs }] : [];
  return [...cmds, { type: "moveClips", clipIds: ids, offsetUs, ...onto }];
}

/** How far a trim can go. */
export interface TrimLimits {
  maxDurUs: number | null;
  /** How far left of its start the left edge may go, for a clip played backwards or on a ramp. */
  minLeftUs: number | null;
  /** Where the clip before it on its track ends and the one after it starts, which a trim stops at. */
  floorUs: number;
  ceilUs: number;
  sourceInUs: number | null;
  speed: number;
}

export function trimLimits(project: Project, track: Track, clip: Clip): TrimLimits {
  const media = clip.content.type === "media" ? clip.content : null;
  const asset = media && project.assets.find((a) => a.id === media.assetId);
  const timed = media && asset && asset.kind !== "image" && media.speed !== 0 ? media : null;
  // Played backwards or on a ramp, the edges stop where the clip's way through its file reaches the file's ends;
  // the engine works out the source start, from the edge's time.
  const map = timed && isRetimed(timed) ? retime(timed, clip.durationUs) : null;
  const ends = map && asset ? [map.offsetOf(0), map.offsetOf(asset.durationUs)] : null;
  const sourceInUs = timed && !ends ? timed.sourceInUs : null;
  const neighbours = track.id === MAIN_TRACK ? [] : track.clips.filter((c) => c.id !== clip.id);
  const pushes = media?.speed === 0;
  return {
    // The right edge stops where the source ends, at this clip's speed (floored like the engine).
    maxDurUs: ends ? Math.floor(Math.max(...ends)) : sourceInUs !== null && asset && media ? Math.floor((asset.durationUs - sourceInUs) / media.speed) : null,
    minLeftUs: ends ? Math.ceil(Math.min(...ends)) : null,
    floorUs: neighbours.reduce((m, c) => (c.startUs < clip.startUs ? Math.max(m, c.startUs + c.durationUs) : m), 0),
    ceilUs: pushes ? Infinity : neighbours.reduce((m, c) => (c.startUs > clip.startUs ? Math.min(m, c.startUs) : m), Infinity),
    sourceInUs,
    speed: media?.speed ?? 1,
  };
}

export type Trimmed = { startUs: number; durationUs: number; sourceInUs?: number };

/**
 * The clip with one side moved by `dxUs`. Every value is whole microseconds (the engine takes integers), rounded
 * towards the inside of the source the same way the engine clamps a trim.
 */
export function trimResult(clip: Clip, limits: TrimLimits, side: "left" | "right", dxUs: number, minUs: number): Trimmed {
  if (side === "left") {
    // The left edge stops where the source starts, at this clip's speed.
    const lower = limits.minLeftUs ?? (limits.sourceInUs !== null ? Math.ceil(-limits.sourceInUs / limits.speed) : -clip.startUs);
    const delta = Math.min(Math.max(dxUs, lower, limits.floorUs - clip.startUs), clip.durationUs - minUs);
    const speed = Math.fround(limits.speed);
    const rounded = Math.round(delta * speed);
    const shift = limits.floorUs > 0 && clip.startUs + roundAway(rounded / speed) < limits.floorUs ? Math.ceil(delta * speed) : rounded;
    const sourceInUs = limits.sourceInUs !== null ? Math.max(0, limits.sourceInUs + shift) : undefined;
    return { startUs: clip.startUs + delta, durationUs: clip.durationUs - delta, sourceInUs };
  }
  const durationUs = Math.max(minUs, Math.min(clip.durationUs + dxUs, limits.maxDurUs ?? Infinity, limits.ceilUs - clip.startUs));
  return { startUs: clip.startUs, durationUs };
}

export const trimEdit = (clip: Clip, r: Trimmed): EditCmd => ({ type: "trimClip", clipId: clip.id, startUs: r.startUs, durationUs: r.durationUs, sourceInUs: r.sourceInUs ?? null });

/** Rounds half away from zero, as Rust's `f64::round` in the engine, which keeps a clip's speed as an `f32`. */
const roundAway = (v: number) => Math.sign(v) * Math.round(Math.abs(v));

/**
 * Where the preview shows a trim's edge: the clip's first frame, where the main track packs it or where the engine
 * puts the start from the new source start, or its last frame.
 */
export function trimEdge(clip: Clip, limits: TrimLimits, side: "left" | "right", onMain: boolean, r: Trimmed, fps: number): number {
  if (side === "right") return Math.max(r.startUs, stepFrame(r.startUs + r.durationUs, -1, fps));
  if (onMain) return clip.startUs;
  if (limits.sourceInUs === null || r.sourceInUs === undefined) return r.startUs;
  return Math.max(0, clip.startUs + roundAway((r.sourceInUs - limits.sourceInUs) / Math.fround(limits.speed)));
}

/** The candidate nearest `value` within `thr`, or null. */
export function snap(value: number, candidates: number[], thr: number): number | null {
  let best: number | null = null;
  for (const c of candidates) if (Math.abs(c - value) <= thr && (best === null || Math.abs(c - value) < Math.abs(best - value))) best = c;
  return best;
}
