import { create } from "zustand";
import { pickFiles } from "./pick";
import { api } from "./api";
import { makeProjects, newProjectFromDraft, openProject, refreshLibrary, useLibrary } from "./library";
import { inShownTeam } from "./teams";
import { blobUrl, toast, useEditor } from "./store";
import { stored } from "./stored";
import type { CapCutDraft, LibraryProject } from "./types";
import { welcomeClosed } from "./welcome";

/** Folders of drafts added by hand, besides the one CapCut keeps them in. */
const FOLDERS_KEY = "nuzky.capcutFolders";

/** What Finish with AI asks the AI panel's agent about a project opened from a draft; the guide tells it how. */
export const FINISH_DRAFT =
  "Finish this draft in my style. It came from CapCut: keep what I edited there, the captions, titles and zooms included, and carry on where I stopped. Tell me what did not come over and what you did about it.";

interface CapCutState {
  /** CapCut's drafts on this computer and in the folders added by hand, newest first; null until looked for. */
  drafts: CapCutDraft[] | null;
  /** The picture CapCut keeps of each draft, by path, with the draft's version it shows. */
  covers: Record<string, { version: number; url: string | null }>;
  showAll: boolean;
  /** The draft being opened. */
  opening: string | null;
  /** The project just opened from a draft, whose list of what did not come over shows. */
  opened: string | null;
}

export const useCapCut = create<CapCutState>(() => ({ drafts: null, covers: {}, showAll: false, opening: null, opened: null }));

function folders(): string[] {
  const saved = stored<unknown>(FOLDERS_KEY);
  return Array.isArray(saved) ? saved.filter((f): f is string => typeof f === "string") : [];
}

/** A folder of drafts added by hand, here or in Learn my style, stays on later starts. */
export function rememberDraftFolder(folder: string) {
  localStorage.setItem(FOLDERS_KEY, JSON.stringify([...new Set([...folders(), folder])]));
}

/** CapCut's drafts where CapCut keeps them and in the folders added by hand, newest first. */
export async function listDrafts(): Promise<CapCutDraft[]> {
  const lists = await Promise.all([null, ...folders()].map((folder) => api.styleCapCutDrafts(folder).catch(() => [])));
  const seen = new Set<string>();
  return lists
    .flat()
    .filter((d) => !seen.has(d.path) && !!seen.add(d.path))
    .sort((a, b) => b.modifiedMs - a.modifiedMs);
}

export async function findDrafts() {
  useCapCut.setState({ drafts: await listDrafts() });
}

/** Asks for a folder: one draft opens at once, a folder of drafts joins the list. */
export async function addDraftFolder() {
  const picked = await pickFiles({ directory: true, multiple: false, title: "Choose a CapCut draft, or the folder that holds them" });
  if (typeof picked === "string") await openDraftFolder(picked);
}

export async function openDraftFolder(picked: string) {
  const found = await api.styleCapCutDrafts(picked).catch(() => []);
  if (found.length === 0) return toast({ kind: "info", text: "No CapCut drafts in this folder. Choose a draft's folder, or the folder that holds them." });
  if (found.length === 1) return openDraft(found[0]);
  rememberDraftFolder(picked);
  useCapCut.setState({ showAll: true });
  await findDrafts();
}

/** The project opened from the draft before, if it is still in the library. */
export const projectOf = (projects: LibraryProject[] | null, draft: CapCutDraft) => projects?.find((p) => p.importedFrom === draft.path && p.state !== "broken");

/** Opens the project made of the draft before, or makes one; what did not come over shows once it is open. */
export function openDraft(draft: CapCutDraft, again = false) {
  const made = projectOf(useLibrary.getState().projects, draft);
  if (made && !again) return openProject(made);
  newProjectFromDraft(
    draft.name,
    async () => {
      useCapCut.setState({ opening: draft.path });
      try {
        return await api.openCapCutDraft(draft.path, inShownTeam());
      } finally {
        useCapCut.setState({ opening: null });
      }
    },
    () => {
      const snap = useEditor.getState().snap;
      if (snap?.project.imported?.leftOut.length) useCapCut.setState({ opened: snap.path });
      else toast({ kind: "success", text: `Opened “${draft.name}” from CapCut. Everything came over.` });
      void refreshLibrary();
    },
  );
}

/** Makes a project of each draft while the home screen or setup stays; a toast says how it went. The drafts stay as they were. */
export async function bringOverDrafts(drafts: CapCutDraft[]) {
  if (useEditor.getState().aiRun) return toast({ kind: "warning", text: "An AI agent is editing, so the CapCut drafts were not brought over. Open them from CapCut drafts once it is done." });
  const failures = await makeProjects(drafts.map((draft) => () => api.openCapCutDraft(draft.path, inShownTeam())));
  await welcomeClosed();
  const made = drafts.length - failures.size;
  const count = `${made} CapCut ${made === 1 ? "draft" : "drafts"}`;
  if (!failures.size) return toast({ kind: "success", text: `Brought over ${count}.` });
  const left = drafts.filter((_, i) => failures.has(i)).map((draft) => `“${draft.name}”`);
  const why = left.length === 1 ? ` ${[...failures.values()][0]}` : "";
  toast({ kind: "warning", text: `${made ? `Brought over ${count}. ` : ""}${left.slice(0, 3).join(", ")}${left.length > 3 ? ` and ${left.length - 3} more` : ""} could not be opened.${why}` });
}

const loading = new Set<string>();

/** Asks for the draft's picture once per version of the draft. */
export function loadCover(draft: CapCutDraft) {
  const key = `${draft.path}:${draft.modifiedMs}`;
  if (useCapCut.getState().covers[draft.path]?.version === draft.modifiedMs || loading.has(key)) return;
  loading.add(key);
  api
    .capCutDraftCover(draft.path)
    .catch(() => null)
    .then((url) => {
      const old = useCapCut.getState().covers[draft.path]?.url;
      if (old?.startsWith("blob:")) URL.revokeObjectURL(old);
      useCapCut.setState((s) => ({ covers: { ...s.covers, [draft.path]: { version: draft.modifiedMs, url: url ? blobUrl(url) : null } } }));
    })
    .finally(() => loading.delete(key));
}
