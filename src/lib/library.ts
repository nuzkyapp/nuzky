import { useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { pickFiles } from "./pick";
import { api, errorText, plainError } from "./api";
import { noteNewProject } from "./nextMove";
import { runAutomatically } from "./plugins";
import { fold } from "./projectList";
import { pickedFormat } from "./screen";
import { allClips, blobUrl, openLibrary, stopAiRun, switchProject, useEditor } from "./store";
import type { Collection, Library, LibraryProject, Project, Said, Snapshot } from "./types";
import { MEDIA_EXTENSIONS, VIDEO_EXTENSIONS, toastImport } from "../components/panel/assets";
import { TRASH } from "./system";
import { inShownTeam, moveVideo } from "./teams";

export { fold, matches, periodOf } from "./projectList";

type Sort = "opened" | "name";
const SORT_KEY = "nuzky.homeSort";

/** What opening another project asks while an agent is editing this one. */
export interface PendingSwitch {
  /** "open “Croatia day 3”" or "start a new project". */
  what: string;
  verb: "open" | "start";
  /** `allowServers`: those the user has just agreed to connect to (`serversAsked`). */
  run: (allowServers?: string[]) => Promise<Snapshot>;
  /** Where to put the playhead once it is open. */
  atUs?: number;
  /** What to show once it is open, such as Reels from a long video. */
  then?: () => void;
  /** Called instead when it did not open. */
  stayed?: () => void;
  /** The project it opens, to ask about it when a newer Nuzky saved it (`newer`) or its media is on a server (`serversAsked`). */
  project?: { path: string; name: string };
}

/** A project a newer Nuzky saved, which this one does not open to edit, with why. */
export interface NewerProject {
  path: string;
  name: string;
  why: string;
}

interface LibraryState {
  /** null until the first list arrived. */
  projects: LibraryProject[] | null;
  collections: Collection[];
  /** "all" or a collection id. */
  filter: string;
  /** What the home screen shows: the projects, the templates, the creator's style, CapCut's drafts, or Team home. */
  page: "projects" | "templates" | "style" | "drafts" | "team";
  sort: Sort;
  /** Paths of the selected projects on the home screen. */
  selection: string[];
  /** The poster of each project, by path, with the poster key it was drawn for (null for a draft cover, asked for again) and its width over height. */
  posters: Record<string, { version: string | null; url: string | null; ratio: number | null }>;
  pendingSwitch: PendingSwitch | null;
  newer: NewerProject | null;
  /** Opening the project `name` would connect to these servers, which the user has to allow first. */
  serversAsked: { name: string; servers: string[]; pending: PendingSwitch } | null;
  /** A card to focus once it is listed, e.g. a duplicate. */
  focusPath: string | null;
  /** A project being renamed on its card. */
  renaming: string | null;
  /** Why the projects could not be listed, until a list arrives. */
  loadError: string | null;
  /** A search the palette hands to the home screen with Show all results. */
  handoffQuery: string | null;
}

export const useLibrary = create<LibraryState>(() => ({
  projects: null,
  collections: [],
  filter: "all",
  page: "projects",
  sort: localStorage.getItem(SORT_KEY) === "name" ? "name" : "opened",
  selection: [],
  posters: {},
  pendingSwitch: null,
  newer: null,
  serversAsked: null,
  focusPath: null,
  renaming: null,
  loadError: null,
  handoffQuery: null,
}));

export function setSort(sort: Sort) {
  localStorage.setItem(SORT_KEY, sort);
  useLibrary.setState({ sort });
}

const toast = (...args: Parameters<ReturnType<typeof useEditor.getState>["toast"]>) => useEditor.getState().toast(...args);
const failed = (e: unknown) => toast({ kind: "error", text: plainError(errorText(e)) });

let noticeShown = false;
let listing: Promise<void> | null = null;
let listAgain = false;
let listedAt = 0;

/** The list, listed once more while a newer one was asked for on its way: that one may predate a change. */
async function newestList(): Promise<Library> {
  for (;;) {
    listAgain = false;
    const library = await api.library().catch((e) => {
      if (!listAgain) throw e;
      return null;
    });
    if (library && !listAgain) return library;
  }
}

/**
 * Lists the projects again. A call made while a list is on its way lists once more after it, and
 * only that newer list shows, so a list started before a move to the Trash does not bring the
 * project back. `ifOlderThan` skips a list that fresh and shares one on its way.
 */
export function refreshLibrary(ifOlderThan = 0): Promise<void> {
  if (ifOlderThan > 0 && Date.now() - listedAt < ifOlderThan) return Promise.resolve();
  if (listing) {
    if (ifOlderThan === 0) listAgain = true;
    return listing;
  }
  listing = newestList()
    .then(
      (library) => {
        listedAt = Date.now();
        const paths = new Set(library.projects.map((p) => p.path));
        useLibrary.setState((s) => ({
          projects: library.projects,
          collections: library.collections,
          loadError: null,
          selection: s.selection.filter((p) => paths.has(p)),
          filter: s.filter === "all" || library.collections.some((c) => c.id === s.filter) ? s.filter : "all",
        }));
        if (library.notice && !noticeShown) {
          noticeShown = true;
          toast({ kind: "warning", text: library.notice });
        }
      },
      (e) => useLibrary.setState({ loadError: plainError(errorText(e)) }),
    )
    .finally(() => (listing = null));
  return listing;
}

/**
 * Ctrl+Z on the home screen: the newest toast's Undo, while it still applies. Trash, Move to
 * collection and Delete collection put one there.
 */
export function undoLastToast(): boolean {
  const { toasts, dismissToast } = useEditor.getState();
  const last = [...toasts].reverse().find((t) => t.action?.label === "Undo" && (t.action.valid?.() ?? true));
  if (!last?.action) return false;
  last.action.run();
  dismissToast(last.id);
  return true;
}

// --- Posters ------------------------------------------------------------------------------------

const posterQueue: LibraryProject[] = [];
const requested = new Map<string, string>();
/** The data URL of each draft cover shown, so the same draft coming back leaves the card's image as it is. */
const drafts = new Map<string, string>();
let postersLoading = 0;

/** Asks for the project's poster once per poster key, a draft cover again at each list; two render at a time. */
export function loadPoster(p: LibraryProject) {
  if (unreadable(p) || p.state === "empty") return;
  if (useLibrary.getState().posters[p.path]?.version === p.poster || requested.get(p.path) === p.poster) return;
  requested.set(p.path, p.poster);
  posterQueue.push(p);
  pumpPosters();
}

function pumpPosters() {
  while (postersLoading < 2 && posterQueue.length > 0) {
    const p = posterQueue.shift()!;
    postersLoading++;
    api
      .projectPoster(p.path)
      .catch(() => null)
      .then((poster) => {
        if (poster?.provisional) requested.delete(p.path);
        if (poster?.provisional && drafts.get(p.path) === poster.url) return;
        if (poster?.provisional) drafts.set(p.path, poster.url);
        else drafts.delete(p.path);
        const old = useLibrary.getState().posters[p.path]?.url;
        if (old?.startsWith("blob:")) URL.revokeObjectURL(old);
        const version = poster?.provisional ? null : p.poster;
        const ratio = poster?.height ? poster.width / poster.height : null;
        useLibrary.setState((s) => ({ posters: { ...s.posters, [p.path]: { version, url: poster ? blobUrl(poster.url) : null, ratio } } }));
      })
      .finally(() => {
        postersLoading--;
        pumpPosters();
      });
  }
}

// --- Text ---------------------------------------------------------------------------------------

/** Why a project cannot be opened here, for its card and its tooltip. */
export function blocked(p: LibraryProject): string | null {
  if (p.state === "busy") return "This project is open in another Nuzky window or an AI agent is editing it. Close it there first.";
  if (p.state === "newer") return plainError(p.error ?? "");
  if (p.state === "broken") return `This file is damaged, so it can't be opened. ${p.error ?? ""}`.trim();
  return null;
}

/** Nothing of the project can be read: a damaged file, or one only a newer Nuzky reads. */
export const unreadable = (p: LibraryProject) => p.state === "broken" || p.state === "newer";

/** What a card or a row says in place of the details of a project that cannot be read. */
export const unreadableLabel = (p: LibraryProject) => (p.state === "newer" ? "Needs a newer Nuzky" : "Damaged file");

/** Nothing in it yet: what New project and the first start create. */
function pristine(project: Project) {
  return project.name === "Untitled project" && project.assets.length === 0 && allClips(project).length === 0;
}

/** No projects but the empty one Nuzky made: the home screen offers formats to start with. */
export function onlyPristine(projects: LibraryProject[] | null, snap: Snapshot | null) {
  return projects !== null && projects.every((p) => !!snap && p.path === snap.path && pristine(snap.project));
}

// --- Opening and creating -----------------------------------------------------------------------

/** Back to the open project, at `atUs` when given; words found there show in the Transcript tab. */
export function showEditor(atUs?: number) {
  useEditor.setState({ view: "editor", launcherOpen: false });
  if (atUs !== undefined) {
    useEditor.getState().seek(atUs);
    openLibrary("transcript");
  }
}

export function showHome() {
  if (useEditor.getState().playing) void api.pause();
  useEditor.setState({ view: "home", launcherOpen: false });
}

/** While an agent edits, asks what happens to its changes first (`resolveSwitch`). */
function switchTo(pending: PendingSwitch) {
  if (useEditor.getState().aiRun) useLibrary.setState({ pendingSwitch: pending });
  else void finishSwitch(pending);
}

let switching: Promise<void> = Promise.resolve();

/** One switch at a time, in the order asked, so the project chosen last is the one left open. */
function finishSwitch(pending: PendingSwitch): Promise<void> {
  switching = switching.then(() => runSwitch(pending)).catch(failed);
  return switching;
}

async function runSwitch(pending: PendingSwitch) {
  const filter = useLibrary.getState().filter;
  try {
    await switchProject(pending.run);
  } catch (e) {
    const text = errorText(e);
    if (pending.project && text.startsWith("NEWER_PROJECT:")) useLibrary.setState({ newer: { ...pending.project, why: plainError(text) } });
    else if (pending.project && text.startsWith("NETWORK_MEDIA:")) await askServers(pending, pending.project).catch(failed);
    else failed(e);
    pending.stayed?.();
    void refreshLibrary();
    return;
  }
  useEditor.setState({ timeUs: 0 });
  showEditor(pending.atUs);
  const path = useEditor.getState().snap?.path;
  if (pending.verb === "start" && path) noteNewProject(path);
  pending.then?.();
  // A project started while a collection is shown belongs to it.
  if (pending.verb === "start" && filter !== "all" && path) await api.setCollection([path], filter).catch(failed);
  void refreshLibrary();
}

/** The answer to `pendingSwitch`: keep or undo the agent's changes, then switch; or stay. */
export async function resolveSwitch(choice: "keep" | "undo" | "cancel") {
  const pending = useLibrary.getState().pendingSwitch;
  useLibrary.setState({ pendingSwitch: null });
  if (!pending) return;
  if (choice === "cancel") return pending.stayed?.();
  if (await stopAiRun(choice === "undo")) await finishSwitch(pending);
  else pending.stayed?.();
}

export function openProject(p: Pick<LibraryProject, "path" | "name">, atUs?: number, then?: () => void) {
  if (useEditor.getState().snap?.path === p.path) {
    showEditor(atUs);
    return then?.();
  }
  switchTo({ what: `open “${p.name}”`, verb: "open", run: (allow) => api.openProject(p.path, false, allow), atUs, then, project: { path: p.path, name: p.name } });
}

async function askServers(pending: PendingSwitch, { path, name }: NonNullable<PendingSwitch["project"]>) {
  useLibrary.setState({ serversAsked: { name, servers: await api.projectServers(path), pending } });
}

/** The answer to `serversAsked`: connect, now and from now on, and open the project; or leave it closed. */
export function resolveServers(connect: boolean) {
  const asked = useLibrary.getState().serversAsked;
  useLibrary.setState({ serversAsked: null });
  if (asked && connect) switchTo({ ...asked.pending, run: () => asked.pending.run(asked.servers) });
}

/** The answer to `newer`: look at the project without changing it, edit a copy of it, or neither. */
export function resolveNewer(choice: "look" | "copy" | "cancel") {
  const newer = useLibrary.getState().newer;
  useLibrary.setState({ newer: null });
  if (!newer || choice === "cancel") return;
  if (choice === "look") switchTo({ what: `open “${newer.name}”`, verb: "open", run: (allow) => api.openProject(newer.path, true, allow), project: newer });
  else void editCopy(newer.path, newer.name);
}

/** A copy of the project next to the other projects, opened to edit; the project itself stays as it is. */
export async function editCopy(path: string, name: string) {
  try {
    const copy = await api.duplicateProject(path);
    openProject({ path: copy, name: `${name} copy` });
  } catch (e) {
    failed(e);
  }
}

/** An empty untitled project open now takes the format instead of leaving a second empty file. */
export function newProject(width: number, height: number) {
  const { snap, aiRun, edit } = useEditor.getState();
  if (snap && !aiRun && !snap.readOnly && pristine(snap.project)) {
    const filter = useLibrary.getState().filter;
    void edit({ type: "setCanvas", width, height });
    pickedFormat();
    noteNewProject(snap.path);
    moveVideo(inShownTeam()?.team ?? null).catch(failed);
    if (filter !== "all") void api.setCollection([snap.path], filter).then(() => refreshLibrary(), failed);
    return showEditor();
  }
  switchTo({ what: "start a new project", verb: "start", run: () => api.newProject(width, height, inShownTeam()), then: pickedFormat });
}

/** A project of these videos, in this order, in the format of the first one; `stayed` when it did not open. */
export function newProjectFromMedia(paths: string[], then?: () => void, stayed?: () => void) {
  switchTo({
    what: "start a new project",
    verb: "start",
    stayed,
    run: async () => {
      const result = await api.newProjectFromMedia(paths, inShownTeam());
      toastImport(result);
      return result.snapshot;
    },
    then: () => {
      then?.();
      void runAutomatically("import");
    },
  });
}

/** A new project that `run` makes of the CapCut draft `name` and opens; the draft stays as it was. */
export function newProjectFromDraft(name: string, run: () => Promise<Snapshot>, then?: () => void) {
  switchTo({ what: `open “${name}” from CapCut`, verb: "start", run, then });
}

/** A new project that `run` makes of the template `name` and opens, with its shots empty. */
export function newProjectFromTemplate(name: string, run: () => Promise<Snapshot>, then?: () => void) {
  switchTo({ what: `start from the template “${name}”`, verb: "start", run, then });
}

/** Makes a project of each of `makes` in turn without showing it, then opens the project open before again. Returns what failed, by its place in `makes`. */
export function makeProjects(makes: (() => Promise<Snapshot>)[]): Promise<Map<number, string>> {
  const failures = new Map<number, string>();
  const run = async () => {
    const before = useEditor.getState().snap?.path;
    for (const [i, make] of makes.entries()) await switchProject(make).catch((e) => void failures.set(i, plainError(errorText(e))));
    if (before && useEditor.getState().snap?.path !== before) await switchProject(() => api.openProject(before));
    await refreshLibrary();
  };
  switching = switching.then(run).catch(failed);
  return switching.then(() => failures);
}

export async function pickVideosForNewProject() {
  const picked = await pickFiles({ multiple: true, filters: [{ name: "Video, audio and images", extensions: MEDIA_EXTENSIONS }] });
  if (picked && picked.length > 0) newProjectFromMedia(Array.isArray(picked) ? picked : [picked]);
}

/** A project of the one video picked, then `then`: Reels opens on finding its reels, Get set up on its transcript. */
export async function pickOneVideo(then: () => void) {
  const picked = await pickFiles({ multiple: false, filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }] });
  if (typeof picked === "string") newProjectFromMedia([picked], then);
}

export async function openProjectFile() {
  const picked = await pickFiles({ multiple: false, filters: [{ name: "Nuzky project", extensions: ["nuzky"] }] });
  if (typeof picked === "string") openProject({ path: picked, name: picked.split(/[\\/]/).pop()?.replace(/\.nuzky$/, "") ?? "project" });
}

// --- Managing -----------------------------------------------------------------------------------

const projectName = (path: string) => useLibrary.getState().projects?.find((p) => p.path === path)?.name ?? "project";
const collectionName = (id: string | null) => useLibrary.getState().collections.find((c) => c.id === id)?.name;

export async function renameProject(p: LibraryProject, name: string) {
  name = name.trim();
  if (!name || name === p.name) return;
  // The open project is renamed by an edit, so Undo in the editor takes it back.
  if (p.path === useEditor.getState().snap?.path) await useEditor.getState().edit({ type: "renameProject", name });
  else await api.renameProject(p.path, name).catch(failed);
  await refreshLibrary();
}

export async function duplicateProject(p: LibraryProject) {
  try {
    const path = await api.duplicateProject(p.path);
    useLibrary.setState({ focusPath: path, selection: [] });
  } catch (e) {
    failed(e);
  }
  await refreshLibrary();
}

/** Makes projects of a team one left personal ones; the videos stay as they are. */
export async function makePersonal(projects: LibraryProject[]) {
  const open = useEditor.getState().snap?.path;
  let made = 0;
  for (const p of projects) {
    if (blocked(p)) continue;
    await (p.path === open ? moveVideo(null) : api.makeProjectPersonal(p.path)).then(() => made++, failed);
  }
  await refreshLibrary();
  if (made > 0) toast({ kind: "success", text: made === 1 ? `“${projects.find((p) => !blocked(p))?.name}” is a personal video now.` : `${made} videos are personal now.` });
}

/** Why these projects cannot go to the Trash now. */
export function trashBlocked(paths: string[]): string | null {
  const { snap, aiRun } = useEditor.getState();
  return aiRun && paths.includes(snap?.path ?? "") ? `The AI is editing this project. Stop it first, then move it to the ${TRASH}.` : null;
}

/** The open project is about to go: the most recent other one that opens takes its place, or a new empty one. */
async function leaveOpen(paths: string[]) {
  const next = useLibrary.getState().projects?.filter((p) => !paths.includes(p.path) && !blocked(p)) ?? [];
  const { width, height } = useEditor.getState().snap!.project.canvas;
  await switchProject(async () => {
    // One a newer Nuzky saved doesn't open to edit, and one with media on a server asks first; the next one does.
    for (const p of next) {
      try {
        return await api.openProject(p.path);
      } catch (e) {
        if (!/^(NEWER_PROJECT|NETWORK_MEDIA):/.test(errorText(e))) throw e;
      }
    }
    return api.newProject(width, height, inShownTeam());
  });
}

let leaving = false;

/** The phone deleted the project open here: another one opens in its place, unless the person is in the editor with it. */
export async function makeWay(path: string) {
  const { snap, view, aiRun } = useEditor.getState();
  if (leaving || snap?.path !== path || view === "editor" || aiRun) return;
  leaving = true;
  try {
    await leaveOpen([path]);
  } catch (e) {
    failed(e);
  } finally {
    leaving = false;
  }
}

/** Hides them at once; Undo in the toast brings them back until they really go to the Trash. */
export async function trashProjects(paths: string[]) {
  if (paths.length === 0) return;
  const reason = trashBlocked(paths);
  if (reason) return toast({ kind: "info", text: reason });
  const text =
    paths.length === 1 ? `Moved “${projectName(paths[0])}” to the ${TRASH}. Your videos stay where they are.` : `Moved ${paths.length} projects to the ${TRASH}. Your videos stay where they are.`;
  try {
    if (paths.includes(useEditor.getState().snap?.path ?? "")) await leaveOpen(paths);
    await api.trashProjects(paths);
  } catch (e) {
    return failed(e);
  }
  useLibrary.setState((s) => ({ projects: s.projects?.filter((p) => !paths.includes(p.path)) ?? null, selection: s.selection.filter((p) => !paths.includes(p)) }));
  void refreshLibrary();
  toast({
    kind: "info",
    text,
    action: {
      label: "Undo",
      run: () => void api.restoreProjects(paths).then(() => refreshLibrary(), failed),
    },
  });
}

export async function moveToCollection(paths: string[], collection: string | null) {
  const before = new Map((useLibrary.getState().projects ?? []).filter((p) => paths.includes(p.path)).map((p) => [p.path, p.collection]));
  try {
    await api.setCollection(paths, collection);
  } catch (e) {
    return failed(e);
  }
  useLibrary.setState((s) => ({ projects: s.projects?.map((p) => (paths.includes(p.path) ? { ...p, collection } : p)) ?? null }));
  void refreshLibrary();
  const what = paths.length === 1 ? `“${projectName(paths[0])}”` : `${paths.length} projects`;
  const from = collectionName([...before.values()][0] ?? null);
  toast({
    kind: "success",
    text: collection ? `Moved ${what} to ${collectionName(collection)}.` : `Took ${what} out of ${from ?? "its collection"}.`,
    action: {
      label: "Undo",
      run: async () => {
        // Back to where each was, one call per collection.
        const groups = new Map<string | null, string[]>();
        for (const [path, was] of before) groups.set(was, [...(groups.get(was) ?? []), path]);
        for (const [was, group] of groups) await api.setCollection(group, was).catch(failed);
        await refreshLibrary();
      },
    },
  });
}

export async function createCollection(name: string, paths: string[] = []): Promise<Collection | null> {
  try {
    const collection = await api.createCollection(name);
    if (paths.length > 0) await api.setCollection(paths, collection.id);
    await refreshLibrary();
    return collection;
  } catch (e) {
    failed(e);
    return null;
  }
}

export async function renameCollection(id: string, name: string) {
  if (!name.trim() || name.trim() === collectionName(id)) return;
  await api.renameCollection(id, name).catch(failed);
  await refreshLibrary();
}

export async function deleteCollection(id: string) {
  try {
    const deleted = await api.deleteCollection(id);
    await refreshLibrary();
    toast({
      kind: "info",
      text: `Deleted the collection “${deleted.collection.name}”. Its projects are still in All projects.`,
      action: { label: "Undo", run: () => void api.restoreCollection(deleted).then(() => refreshLibrary(), failed) },
    });
  } catch (e) {
    failed(e);
  }
}

// --- Search through what was said ----------------------------------------------------------------

/**
 * Where the words of `query` were said, in the projects of `collection` (all with null), searched
 * shortly after typing stops. `result` belongs to `query` only once it arrived; until then
 * `searching` is true and the last result stays.
 */
export function useSaidSearch(query: string, collection: string | null = null) {
  const [state, setState] = useState<{ query: string; result: Said | null; searching: boolean }>({ query: "", result: null, searching: false });
  const seq = useRef(0);
  useEffect(() => {
    const id = ++seq.current;
    if (fold(query).replace(/\s+/g, "").length < 2) {
      setState({ query, result: null, searching: false });
      return;
    }
    setState((s) => ({ ...s, searching: true }));
    const timer = window.setTimeout(() => {
      api.searchSaid(query, collection).then(
        (result) => id === seq.current && setState({ query, result, searching: false }),
        (e) => {
          if (id !== seq.current) return;
          setState({ query, result: null, searching: false });
          failed(e);
        },
      );
    }, 160);
    return () => window.clearTimeout(timer);
  }, [query, collection]);
  return state;
}
