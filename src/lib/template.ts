import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { useAgent } from "./agent";
import { useDock } from "./dock";
import { changeStyle, loadStyle, useStyle } from "./style";
import { undoAction, useEditor } from "./store";
import type { JobEvent, TemplatePreview, TemplateView } from "./types";

/** Where the panel was opened: the editor, for the open project and the style, or Your style, for the style alone. */
export type TemplateMode = "project" | "style";

type TemplateState = {
  /** The editor's Cut like a video dialog. */
  open: boolean;
  /** Where the latest measuring was started, so the top bar and its toast open it there again. */
  mode: TemplateMode;
  /** The video being measured or measured: a file's path or a link, and what to call it meanwhile. */
  source: { path: string | null; link: string | null; name: string } | null;
  jobId: string | null;
  view: TemplateView | null;
  /** Titles of the rules turned off in each panel; null until the user turns one on or off there. */
  leaveOut: Record<TemplateMode, string[] | null>;
  /** The style as adding would make it, with the measuring, the panel and the rules left out it was made from. */
  preview: (TemplatePreview & { jobId: string; mode: TemplateMode; leaveOut: string[] }) | null;
  /** Why measuring failed or could not start, as the backend said it. */
  error: string | null;
  /** A link waiting for the user to agree to the rights, as Video from YouTube asks once. */
  rights: string | null;
  /** yt-dlp downloading, 0 to 1, before a link is measured. */
  installing: number | null;
  busy: boolean;
  /** The style's version adding made, and the panel whose rules it added, while those rules and that version stand. */
  added: { version: number; mode: TemplateMode } | null;
};

export const useTemplate = create<TemplateState>(() => ({
  open: false,
  mode: "project",
  source: null,
  jobId: null,
  view: null,
  leaveOut: { project: null, style: null },
  preview: null,
  error: null,
  rights: null,
  installing: null,
  busy: false,
  added: null,
}));

const toast = (...args: Parameters<ReturnType<typeof useEditor.getState>["toast"]>) => useEditor.getState().toast(...args);
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export function openTemplate() {
  useTemplate.setState({ open: true });
}

/** Measures a file or a link; a link the first time asks about the rights first. */
export async function measure(source: { path: string } | { link: string }, mode: TemplateMode) {
  const path = "path" in source ? source.path : null;
  const link = "link" in source ? source.link.trim() : null;
  if (link !== null && !link) return;
  const named = { path, link, name: path ? fileName(path) : "Linked video" };
  useTemplate.setState({ mode, error: null, rights: null, preview: null });
  try {
    if (link && !(await api.soundSettings()).youtubeRights) return useTemplate.setState({ rights: link });
    const jobId = await api.startTemplateLearning(path, link);
    useTemplate.setState({ jobId, view: null, leaveOut: { project: null, style: null }, added: null, source: named });
  } catch (e) {
    useTemplate.setState({ error: errorText(e), source: named });
  }
}

export async function answerRights(agree: boolean) {
  const { rights, mode } = useTemplate.getState();
  useTemplate.setState({ rights: null });
  if (!agree || !rights) return;
  try {
    await api.confirmYoutubeRights();
    await measure({ link: rights }, mode);
  } catch (e) {
    useTemplate.setState({ error: errorText(e) });
  }
}

/** Downloads Nuzky's own yt-dlp, then measures the link again. */
export async function installYtdlp() {
  const { source, mode } = useTemplate.getState();
  useTemplate.setState({ installing: 0, error: null });
  try {
    await api.installYtdlp();
    useTemplate.setState({ installing: null });
    if (source?.link) await measure({ link: source.link }, mode);
  } catch (e) {
    useTemplate.setState({ installing: null, error: errorText(e).startsWith("CANCELLED") ? null : errorText(e) });
  }
}

export function chooseAnother() {
  useTemplate.setState({ jobId: null, view: null, source: null, error: null, preview: null, leaveOut: { project: null, style: null }, added: null });
}

/** One video's length is no rule for every video, so on Your style it starts turned off. */
const FIRST_LEFT_OUT: Record<TemplateMode, string[]> = { project: [], style: ["Format and length"] };

/** The rules turned off in the panel opened in `mode`: the user's choice there, else where that panel starts. */
export function leftOut(state: Pick<TemplateState, "leaveOut" | "view">, mode: TemplateMode): string[] {
  return state.leaveOut[mode] ?? FIRST_LEFT_OUT[mode].filter((title) => state.view?.rules.some((r) => r.title === title));
}

export function toggleRule(title: string, on: boolean, mode: TemplateMode) {
  useTemplate.setState((s) => {
    const off = leftOut(s, mode);
    return {
      leaveOut: { ...s.leaveOut, [mode]: on ? off.filter((t) => t !== title) : [...off, title] },
      preview: s.preview?.mode === mode ? null : s.preview,
      added: s.added?.mode === mode ? null : s.added,
    };
  });
}

/** Makes the rules left on the open project's template: one Undo step, then the AI panel with the request in its field. */
export async function cutProjectLikeIt(): Promise<boolean> {
  const { jobId, view } = useTemplate.getState();
  const leaveOut = leftOut(useTemplate.getState(), "project");
  // The project the user clicked in; another one opened meanwhile gets nothing.
  const epoch = useEditor.getState().snap?.sessionEpoch;
  if (!jobId || !view || !epoch) return false;
  useTemplate.setState({ busy: true });
  try {
    const template = await api.templateForProject(jobId, leaveOut);
    if (useEditor.getState().snap?.sessionEpoch !== epoch) return false;
    // The revision right before it, in the edit queue: the same template set again is no step to undo.
    let before: number | undefined;
    const snap = await useEditor.getState().edit(() => {
      const now = useEditor.getState().snap;
      before = now?.revision;
      return now?.sessionEpoch === epoch ? { type: "setTemplate", template } : null;
    });
    if (!snap || snap.sessionEpoch !== epoch) return false;
    useTemplate.setState({ open: false });
    toast({ kind: "success", text: `The AI will cut this project like ${view.name}`, action: snap.revision !== before ? undoAction(snap) : undefined });
    useAgent.setState({ draft: `Cut this video like ${view.name}` });
    useDock.setState({ open: true });
    // The panel may only now be drawn.
    window.setTimeout(() => document.querySelector<HTMLTextAreaElement>('aside[aria-label="AI"] textarea')?.focus(), 0);
    return true;
  } catch (e) {
    toast({ kind: "error", text: plainError(errorText(e)) });
    return false;
  } finally {
    useTemplate.setState({ busy: false });
  }
}

export async function stopUsing() {
  const name = useEditor.getState().snap?.project.template?.name;
  const snap = await useEditor.getState().edit({ type: "setTemplate", template: null });
  if (snap && name) toast({ kind: "info", text: `The AI no longer cuts this project like ${name}`, action: undoAction(snap) });
}

/** Shows the style as adding the rules left on would make it. */
export async function previewStyle(mode: TemplateMode) {
  const { jobId } = useTemplate.getState();
  const leaveOut = leftOut(useTemplate.getState(), mode);
  if (!jobId) return;
  useTemplate.setState({ busy: true });
  try {
    const preview = await api.templatePreview(jobId, leaveOut);
    useTemplate.setState({ preview: { ...preview, jobId, mode, leaveOut } });
  } catch (e) {
    toast({ kind: "error", text: plainError(errorText(e)) });
  } finally {
    useTemplate.setState({ busy: false });
  }
}

/** Adds the rules the preview showed to the style, only over the style it showed; true when it did. */
export async function addToStyle(): Promise<boolean> {
  const { preview, view } = useTemplate.getState();
  if (!preview || !view) return false;
  const { jobId, mode, leaveOut } = preview;
  useTemplate.setState({ busy: true });
  try {
    const style = await api.templateAddToStyle(jobId, leaveOut, preview.version);
    useStyle.setState({ view: style, error: null });
    useTemplate.setState((s) => ({ preview: null, added: { version: style.version, mode }, leaveOut: { ...s.leaveOut, [mode]: leaveOut } }));
    toast({
      kind: "success",
      text: `Added what ${view.name} teaches to your style`,
      action: { label: "Undo", run: () => void changeStyle({ type: "restore", index: preview.version }) },
    });
    return true;
  } catch (e) {
    const text = errorText(e);
    if (text.startsWith("STYLE_CHANGED")) {
      await loadStyle();
      await previewStyle(mode);
      toast({ kind: "info", text: "Your style changed meanwhile, so nothing was added. The preview shows it as it is now." });
    } else toast({ kind: "error", text: plainError(text) });
    return false;
  } finally {
    useTemplate.setState({ busy: false });
  }
}

/** Takes what the template job measured when it ends, and reports one that ends while its panel is closed. */
export function listenTemplate() {
  const offs = [
    listen<JobEvent>("job", async (e) => {
      const job = e.payload;
      const { jobId, source, mode, open } = useTemplate.getState();
      if (job.id !== jobId || job.status === "running") return;
      const learn = useStyle.getState();
      const shown = mode === "project" ? open : learn.learnOpen && learn.learnTab === "liked";
      const reopen = () => (mode === "project" ? openTemplate() : useStyle.setState({ learnOpen: true, learnTab: "liked" }));
      if (job.status === "done") {
        const view = await api.templateView(job.id);
        if (useTemplate.getState().jobId !== job.id) return;
        useTemplate.setState({ view, leaveOut: { project: null, style: null }, preview: null, added: null, error: view ? null : "NOT_MEASURED: measure the video again" });
        if (!shown && view) toast({ kind: "success", text: `Measured ${view.name}`, action: { label: "Review", run: reopen } });
      } else if (job.status === "failed") {
        useTemplate.setState({ error: job.message ?? "Measuring failed." });
        if (!shown) toast({ kind: "error", text: plainError(job.message ?? `Measuring ${source?.name ?? "the video"} failed`), action: { label: "Details", run: reopen } });
      } else {
        useTemplate.setState({ jobId: null });
      }
    }),
    listen<{ id: string; progress: number }>("sound-progress", (e) => {
      if (e.payload.id === "yt-dlp") useTemplate.setState((s) => (s.installing === null ? s : { installing: e.payload.progress }));
    }),
  ];
  return () => offs.forEach((off) => void off.then((f) => f()));
}
