import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { loadAgents, useAgent } from "./agent";
import { api, errorText, plainError } from "./api";
import { plural } from "./beatText";
import { listDrafts, rememberDraftFolder } from "./capcut";
import { showHome, useLibrary } from "./library";
import { loadModels, resolved, useModels } from "./models";
import { useEditor } from "./store";
import { showTeam } from "./teams";
import { aiNews, learnedNews, learnedText } from "./styleText";
import type { CapCutDraft, JobEvent, StyleAction, StylePair, StylePairResult, StyleTimelineResult, StyleView, SyncStatus, TimelinePlan } from "./types";

/** A job learning from videos: its pairs and how each ended, in order. */
export type Learning = { jobId: string; pairs: StylePair[]; results: (StylePairResult | null)[] };
export type ProjectsTab = "projects" | "capcut";
/** A job learning from projects cut in another editor, chosen on `tab`: what each was read as and how it ended. */
export type ProjectsLearning = { jobId: string; tab: ProjectsTab; plans: TimelinePlan[]; results: (StyleTimelineResult | null)[] };
/** "liked": a finished video without its recording, measured as a template. */
export type LearnTab = "videos" | ProjectsTab | "liked";

type StyleState = {
  /** null until read. */
  view: StyleView | null;
  /** Why the style could not be read. */
  error: string | null;
  learning: Learning | null;
  projectsLearning: ProjectsLearning | null;
  learnOpen: boolean;
  learnTab: LearnTab;
  /** The pairs chosen in the Learn dialog, kept while it is closed. */
  draft: StylePair[];
  /** The projects chosen in the Learn dialog, as read, kept while it is closed. */
  projects: TimelinePlan[];
  /** CapCut's drafts on this computer and those added by hand, newest first; null until looked for. */
  capcutDrafts: CapCutDraft[] | null;
  /** The drafts ticked among them, in the order ticked. */
  capcutTicked: string[];
  /** The ticked drafts, as read, in the list's order. */
  capcut: TimelinePlan[];
  /** The AI panel beside the page, to talk the style through. */
  chatOpen: boolean;
};

export const NO_PAIR: StylePair = { recording: "", cut: "" };

export const useStyle = create<StyleState>(() => ({
  view: null,
  error: null,
  learning: null,
  projectsLearning: null,
  learnOpen: false,
  learnTab: "videos",
  draft: [NO_PAIR],
  projects: [],
  capcutDrafts: null,
  capcutTicked: [],
  capcut: [],
  chatOpen: false,
}));

export const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export async function loadStyle() {
  try {
    const before = useStyle.getState().view;
    const view = await api.styleView();
    useStyle.setState({ view, error: null });
    const learned = learnedNews(before, view);
    if (learned) useEditor.getState().toast({ kind: "info", text: learned, action: { label: "Review", run: openStyle } });
    const changed = aiNews(before, view);
    if (before && changed) {
      const undo = () => void changeStyle({ type: "restore", index: before.version });
      useEditor.getState().toast({ kind: "success", text: changed, action: { label: "Undo", run: undo } });
    }
  } catch (e) {
    useStyle.setState({ error: plainError(errorText(e)) });
  }
}

/** Changes the style. A failure is a toast and leaves the page as it was; true when it happened. */
export async function changeStyle(action: StyleAction, done?: string): Promise<boolean> {
  try {
    useStyle.setState({ view: await api.styleAct(action), error: null });
    if (done) useEditor.getState().toast({ kind: "success", text: done });
    return true;
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
    return false;
  }
}

/** A toast for a change of the style, with Undo back to `version`. */
export function toastUndo(text: string, version: number) {
  useEditor.getState().toast({ kind: "success", text, action: { label: "Undo", run: () => void changeStyle({ type: "restore", index: version }) } });
}

export async function startLearning(pairs: StylePair[]) {
  try {
    const jobId = await api.startStyleLearning(pairs);
    useStyle.setState({ learning: { jobId, pairs, results: pairs.map(() => null) } });
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

/** Reads timeline files into the Learn dialog's projects; a file chosen again is read again. */
export async function addProjects(paths: string[]) {
  try {
    const plans = await api.styleReadTimelines(paths);
    useStyle.setState((s) => ({ projects: [...s.projects.filter((p) => !paths.includes(p.path)), ...plans] }));
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

/** Looks for CapCut's drafts, or in `folder`: a folder of drafts joins the list, and one draft's folder is ticked too. */
export async function findDrafts(folder?: string) {
  const toast = useEditor.getState().toast;
  try {
    // The home screen and this dialog share the folders added by hand.
    const found = folder ? await api.styleCapCutDrafts(folder) : await listDrafts();
    if (folder && found.length === 0) {
      toast({ kind: "info", text: "No CapCut drafts in this folder. Choose the folder that holds them, or one draft's folder." });
      return;
    }
    if (folder && found.length > 1) rememberDraftFolder(folder);
    const paths = found.map((d) => d.path);
    const drafts = (old: CapCutDraft[]) => [...found, ...old.filter((d) => !paths.includes(d.path))].sort((a, b) => b.modifiedMs - a.modifiedMs);
    useStyle.setState((s) => ({ capcutDrafts: drafts(s.capcutDrafts ?? []) }));
    if (folder && found.length === 1) await chooseDraft(found[0].path, true);
  } catch (e) {
    useStyle.setState((s) => ({ capcutDrafts: s.capcutDrafts ?? [] }));
    toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

/** Ticks a draft to learn from and reads it at once, or leaves it out. A choice after learning ended leaves its results, which were about the others. */
export async function chooseDraft(path: string, on: boolean) {
  const others = <T>(list: T[], key: (item: T) => string) => list.filter((item) => key(item) !== path);
  useStyle.setState((s) => ({
    capcutTicked: on ? [...others(s.capcutTicked, String), path] : others(s.capcutTicked, String),
    capcut: others(s.capcut, (p) => p.path),
    projectsLearning: s.projectsLearning?.tab === "capcut" ? null : s.projectsLearning,
  }));
  if (!on) return;
  try {
    const [plan] = await api.styleReadTimelines([path]);
    // A draft left out while it was read stays out.
    if (!useStyle.getState().capcutTicked.includes(path)) return;
    const order = (useStyle.getState().capcutDrafts ?? []).map((d) => d.path);
    const place = (p: TimelinePlan) => order.indexOf(p.path);
    useStyle.setState((s) => ({ capcut: [...others(s.capcut, (p) => p.path), plan].sort((a, b) => place(a) - place(b)) }));
  } catch (e) {
    useStyle.setState((s) => ({ capcutTicked: others(s.capcutTicked, String) }));
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

export async function startProjectsLearning(plans: TimelinePlan[], tab: ProjectsTab) {
  try {
    const jobId = await api.startTimelineLearning(plans.map((p) => p.path));
    useStyle.setState({ projectsLearning: { jobId, tab, plans, results: plans.map(() => null) } });
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

/**
 * Makes what the projects taught the style, as the dialog showed it; true when it did. When the style
 * changed since, nothing is written and the projects can be learned again over the style as it is now.
 */
export async function saveLearned(jobId: string): Promise<boolean> {
  const toast = useEditor.getState().toast;
  try {
    const view = await api.styleUseLearned(jobId);
    useStyle.setState({ view, error: null, projectsLearning: null, projects: [], capcutTicked: [], capcut: [] });
    // The version before is the one replaced, or none: no style.
    const before = view.versions[1]?.index ?? 0;
    toast({ kind: "success", text: "Saved as your style", action: { label: "Undo", run: () => void changeStyle({ type: "restore", index: before }) } });
    return true;
  } catch (e) {
    const text = errorText(e);
    if (text.startsWith("STYLE_CHANGED")) {
      useStyle.setState({ projectsLearning: null });
      await loadStyle();
      toast({ kind: "info", text: "Your style changed meanwhile, so it was not replaced. Learn again to see what replacing it does." });
    } else toast({ kind: "error", text: plainError(text) });
    return false;
  }
}

export function openStyle() {
  // The person's own style, which shows only among the personal things.
  showTeam(null);
  useLibrary.setState({ page: "style", selection: [] });
  showHome();
}


let rewriting = false;

/**
 * Has a style from an older Nuzky rewritten into today's form, once. It asks again when the account has synced or the
 * style changed, as another computer may bring one; without anything to rewrite the answer costs two small reads.
 */
async function rewriteOld() {
  if (rewriting) return;
  rewriting = true;
  try {
    if (!(await api.styleIsOld())) return;
    // Which agents are here decides who the panel's is, when the creator never chose one.
    if (!useAgent.getState().agents) await loadAgents();
    const { agent } = useAgent.getState();
    if (agent !== "chatgpt" && !useModels.getState().lists[agent]) await loadModels(agent);
    await api.rewriteStyle(agent, resolved(agent).model?.slug ?? null);
  } catch (e) {
    // The style stays as it was and works as before; Nuzky tries again when it starts anew.
    console.warn("Rewriting the style:", errorText(e));
  } finally {
    rewriting = false;
  }
}

/** Keeps the style current as learning finds things, and reports a learning job that ends with its dialog closed. */
export function listenStyle() {
  void rewriteOld();
  const offs = [
    listen("style-changed", () => {
      void loadStyle();
      void rewriteOld();
    }),
    listen<SyncStatus>("sync-changed", (e) => {
      if (!e.payload.syncing) void rewriteOld();
    }),
    listen<StylePairResult>("style-pair", (e) => {
      const learning = useStyle.getState().learning;
      if (learning?.jobId !== e.payload.jobId) return;
      const results = learning.results.map((r, i) => (i === e.payload.index ? e.payload : r));
      useStyle.setState({ learning: { ...learning, results } });
    }),
    listen<StyleTimelineResult>("style-timeline", (e) => {
      const learning = useStyle.getState().projectsLearning;
      if (learning?.jobId !== e.payload.jobId) return;
      const results = learning.results.map((r, i) => (i === e.payload.index ? e.payload : r));
      useStyle.setState({ projectsLearning: { ...learning, results } });
    }),
    listen<JobEvent>("job", async (e) => {
      const job = e.payload;
      if (job.kind !== "style" || job.status === "running") return;
      await loadStyle();
      const { learning, projectsLearning, learnOpen, view } = useStyle.getState();
      const projects = projectsLearning?.jobId === job.id;
      if (learnOpen || (learning?.jobId !== job.id && !projects)) return;
      const toast = useEditor.getState().toast;
      const details = { label: "Details", run: () => useStyle.setState({ learnOpen: true, learnTab: projects ? projectsLearning.tab : "videos" }) };
      if (job.status === "done" && projects) {
        const learned = projectsLearning.results.filter((r) => r?.learned.length).length;
        const what = projectsLearning.tab === "capcut" ? "draft" : "project";
        toast({ kind: "success", text: `Learned from ${plural(learned, what)}`, action: { ...details, label: "Review" } });
      } else if (job.status === "done" && learning) {
        toast({ kind: "success", text: learnedText(learning.results, view?.suggestions.length ?? 0), action: { label: "Review", run: openStyle } });
      }
      if (job.status === "failed") toast({ kind: "error", text: plainError(job.message ?? "Learning failed"), action: details });
    }),
  ];
  return () => offs.forEach((off) => void off.then((f) => f()));
}
