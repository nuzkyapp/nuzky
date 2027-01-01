import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api } from "./api";
import { useSpeech } from "./speech";
import { aiLocked, currentEpoch, enqueue, mainClips, MAIN_TRACK, undoAction, useEditor } from "./store";
import { stored } from "./stored";
import { formatDuration } from "./time";
import { DEFAULT_CUT_LEVEL } from "./transcript";
import type { Clip, EditCmd, PausesView, Project, Snapshot } from "./types";

/**
 * The next move, drawn before anybody made it: the pauses a cut would take out of the main track and an empty lane for a
 * song. Only the timeline draws it; it is in no project, export, picture, undo step or answer to an agent
 * (crates/core/src/pauses.rs finds the pauses). The intro draws it in its project, and Draw the next move in new ones.
 */

/** A pause on the timeline as it is drawn now, silence only. */
export interface Pause {
  /** The same after other cuts moved it. */
  key: string;
  startUs: number;
  endUs: number;
  /** The timeline is already cut where it starts. */
  split: boolean;
}

/** A pause in its file, which the cuts of the timeline leave where it is. */
type Source = { key: string; assetId: string; fromUs: number; toUs: number };

interface Found {
  epoch: string;
  view: PausesView;
  sources: Source[];
  /** The project the pauses were found on. */
  project: Project;
}

interface NextMove {
  /** Draw the next move, in the project inspector: for every project started while it is on. */
  on: boolean;
  /** The projects it draws in. */
  projects: string[];
  /** The project of the intro while it runs, which draws it whatever the setting says. */
  intro: string | null;
  found: Found | null;
  /** The open project's sound could not be listened to, so no more pauses come. */
  gaveUp: string | null;
}

const KEY = "nuzky.nextMove";
/** Projects remembered as started while the setting was on, the newest last. */
const KEPT = 200;
/** Two clips meet when they are this close, as in `pauses.rs`. */
const TOUCH_US = 42_000;
/** What is left of a pause after a cut inside it is not worth drawing under this, as in `pauses.rs`. */
const WORTH_US = 200_000;

const saved = stored<{ on?: unknown; projects?: unknown }>(KEY);

export const useNextMove = create<NextMove>(() => ({
  on: saved?.on === true,
  projects: Array.isArray(saved?.projects) ? saved.projects.filter((p): p is string => typeof p === "string") : [],
  intro: null,
  found: null,
  gaveUp: null,
}));
useNextMove.subscribe((s, prev) => {
  if (s.on !== prev.on || s.projects !== prev.projects) localStorage.setItem(KEY, JSON.stringify({ on: s.on, projects: s.projects }));
});

const withProject = (projects: string[], path: string) => [...projects.filter((p) => p !== path), path].slice(-KEPT);

/** Draws the next move in the project just started, while the setting is on. */
export function noteNewProject(path: string) {
  useNextMove.setState((s) => (s.on ? { projects: withProject(s.projects, path) } : {}));
}

/** The switch in the project inspector; turned on, it draws in the open project too. */
export function setDrawNextMove(on: boolean) {
  const path = useEditor.getState().snap?.path;
  useNextMove.setState((s) => ({ on, projects: on && path ? withProject(s.projects, path) : s.projects }));
}

const drawsIn = (snap: Snapshot | null, s: NextMove) => !!snap && !snap.readOnly && (s.intro === snap.path || (s.on && s.projects.includes(snap.path)));

/** Whether the open project shows the next move. */
export const useDraws = () => {
  const path = useEditor((s) => (s.snap && !s.snap.readOnly ? s.snap.path : null));
  return useNextMove((s) => path !== null && (s.intro === path || (s.on && s.projects.includes(path))));
};

/** Whether the timeline offers its empty lane for a song: a video without any other sound, in a project the setting draws in. */
export function offersSong(snap: Snapshot | null, s = useNextMove.getState()): boolean {
  if (!snap || snap.readOnly || !s.on || s.intro === snap.path || !s.projects.includes(snap.path)) return false;
  return mainClips(snap.project).length > 0 && !snap.project.tracks.some((t) => t.kind === "audio" && t.clips.length > 0);
}

/** How long the files on the main track are together, each once. The cuts take the video down from it. */
export function wholeLength(project: Project): number {
  const files = new Set(mainClips(project).flatMap((c) => (c.content.type === "media" ? [c.content.assetId] : [])));
  return project.assets.reduce((sum, a) => sum + (files.has(a.id) ? a.durationUs : 0), 0);
}

/** Where a time of its file plays on the timeline, for a clip at 1x; others keep their pauses where they were found. */
const steady = (clip: Clip) => clip.content.type === "media" && clip.content.speed === 1 && !clip.content.reverse && !clip.content.ramp?.length;

function sourcesOf(view: PausesView, project: Project): Source[] {
  const clips = new Map(mainClips(project).map((c) => [c.id, c]));
  return view.ghosts.flatMap((g): Source[] => {
    const clip = clips.get(g.clipId);
    if (!clip || clip.content.type !== "media" || !steady(clip)) return [];
    const fromUs = clip.content.sourceInUs + g.startUs - clip.startUs;
    return [{ key: g.key, assetId: clip.content.assetId, fromUs, toUs: fromUs + g.endUs - g.startUs }];
  });
}

function place(found: Found, project: Project): Pause[] {
  const clips = [...mainClips(project)].sort((a, b) => a.startUs - b.startUs);
  const byFile = new Map<string, Clip[]>();
  for (const c of clips) if (c.content.type === "media" && steady(c)) byFile.set(c.content.assetId, [...(byFile.get(c.content.assetId) ?? []), c]);
  const out: Pause[] = [];
  for (const s of found.sources) {
    let last: Pause | null = null;
    for (const c of byFile.get(s.assetId) ?? []) {
      if (c.content.type !== "media") continue;
      const from = Math.max(s.fromUs, c.content.sourceInUs);
      const to = Math.min(s.toUs, c.content.sourceInUs + c.durationUs);
      if (from >= to) continue;
      const [startUs, endUs] = [c.startUs + from - c.content.sourceInUs, c.startUs + to - c.content.sourceInUs];
      if (last && Math.abs(startUs - last.endUs) <= TOUCH_US) last.endUs = endUs;
      else out.push((last = { key: s.key, startUs, endUs, split: c.startUs > 0 && Math.abs(startUs - c.startUs) <= TOUCH_US }));
    }
  }
  return out.filter((p) => p.endUs - p.startUs >= WORTH_US).sort((a, b) => a.startUs - b.startUs);
}

const NONE: Pause[] = [];
/** The pauses known when a project was left behind by an edit, for the timeline that still draws it. */
const knownIn = new WeakMap<Project, Found>();
useEditor.subscribe((s, prev) => {
  const { found } = useNextMove.getState();
  if (found && prev.snap && prev.snap.project !== s.snap?.project) knownIn.set(prev.snap.project, found);
});
const placed = new WeakMap<Project, { found: Found; pauses: Pause[] }>();

/**
 * The pauses of `project` as far as they are known: those found last, put where their part of the file plays in it, so
 * they move with a cut, an undo or a previewed step in the same frame, before they are looked for again.
 */
export function pausesIn(project: Project | undefined): Pause[] {
  const found = project && (knownIn.get(project) ?? useNextMove.getState().found);
  if (!found) return NONE;
  const known = placed.get(project);
  if (known?.found === found) return known.pauses;
  const pauses = place(found, project);
  placed.set(project, { found, pauses });
  return pauses;
}

/** Whether every file of the main track of the open project is listened to. */
export const heardAll = (epoch: string | undefined, s = useNextMove.getState()) => !!epoch && (s.gaveUp === epoch || (s.found?.epoch === epoch && s.found.view.done));

const level = () => useSpeech.getState().cutLevel ?? DEFAULT_CUT_LEVEL;

let looking = false;
let again = false;

/** Reads the pauses of the open project again; a call made meanwhile reads them once more after it. */
async function look() {
  const { snap, own } = useEditor.getState();
  // A version or an agent's copy on show has pauses of its own; back at the project, its snapshot has them read again.
  if (!snap || own || !drawsIn(snap, useNextMove.getState())) return;
  if (looking) return void (again = true);
  looking = true;
  try {
    const epoch = snap.sessionEpoch;
    const { revision, ...view } = await api.pausesView(level(), epoch);
    const now = useEditor.getState().snap;
    if (now?.sessionEpoch === epoch) {
      if (now.revision === revision) useNextMove.setState({ found: { epoch, view, sources: sourcesOf(view, now.project), project: now.project } });
      else again = true;
    }
  } catch {
  } finally {
    looking = false;
    if (again) {
      again = false;
      window.setTimeout(() => void look(), 30);
    }
  }
}

/** The files the open project was listened to for, so an edit that brings none does not ask again. */
let listenedFor = "";

function listenToSound(snap: Snapshot) {
  const files = mainClips(snap.project).flatMap((c) => (c.content.type === "media" ? [c.content.assetId] : []));
  const key = `${snap.sessionEpoch} ${[...new Set(files)].join(" ")}`;
  if (key === listenedFor || files.length === 0) return;
  listenedFor = key;
  const epoch = snap.sessionEpoch;
  api.findPauses(epoch).then(
    () => void look(),
    () => currentEpoch() === epoch && useNextMove.setState({ gaveUp: epoch }),
  );
}

function follow() {
  const { snap, own } = useEditor.getState();
  if (!snap || own || !drawsIn(snap, useNextMove.getState())) return;
  listenToSound(snap);
  void look();
}

useEditor.subscribe((s, prev) => {
  if (s.snap === prev.snap) return;
  if (s.snap?.sessionEpoch !== prev.snap?.sessionEpoch) useNextMove.setState({ found: null, gaveUp: null });
  follow();
});
useNextMove.subscribe((s, prev) => {
  if (s.on !== prev.on || s.intro !== prev.intro || s.projects !== prev.projects) follow();
});
useSpeech.subscribe((s, prev) => s.cutLevel !== prev.cutLevel && void look());
useEditor.subscribe((s, prev) => {
  if (s.jobs === prev.jobs) return;
  const epoch = s.snap?.sessionEpoch;
  const job = epoch && s.jobs[`pauses:${epoch}`];
  if (!job || job === prev.jobs[job.id] || job.status === "running") return;
  if (job.status === "done") void look();
  else useNextMove.setState({ gaveUp: epoch });
});

/** Follows the pauses as they are found, the first ones before the whole sound is heard. */
export function listenNextMove() {
  const off = listen<string>("pauses-changed", (e) => e.payload === currentEpoch() && void look());
  return () => void off.then((unlisten) => unlisten());
}

/** Cuts the pauses `which` picks as one undo step, exactly those drawn; resolves to null when there was nothing to cut. */
export async function cutPauses(which: (key: string) => boolean): Promise<Snapshot | null> {
  if (aiLocked()) return null;
  return enqueue(async (epoch) => {
    const { ghosts } = await api.pausesView(level(), epoch);
    const project = useEditor.getState().snap?.project;
    const ranges = ghosts.filter((g) => which(g.key)).map(({ startUs, endUs }) => ({ startUs, endUs }));
    if (ranges.length === 0 || !project) return null;
    const keepTrackIds = project.unlinked ? project.tracks.filter((t) => t.id !== MAIN_TRACK).map((t) => t.id) : null;
    const cut: EditCmd = { type: "rippleDeleteRanges", ranges, keepTrackIds };
    return api.applyEdit(cut, null, epoch);
  });
}

/** Cuts one pause drawn outside the intro, and offers Undo. */
export async function cutPause({ key, startUs, endUs }: Pause) {
  const snap = await cutPauses((k) => k === key);
  if (!snap) return;
  useEditor.getState().toast({ kind: "info", text: `Cut a pause (${formatDuration(endUs - startUs)})`, action: undoAction(snap) });
}

/** "Pause, 1.6 seconds at 0:11", as a screen reader reads a pause; `fate` says what happens to it. */
export function pauseLabel({ startUs, endUs }: Pause, fate: string) {
  const s = Math.floor(startUs / 1e6);
  return `Pause, ${((endUs - startUs) / 1e6).toFixed(1)} seconds at ${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}, ${fate}`;
}
