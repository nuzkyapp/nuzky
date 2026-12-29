import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { reportBug } from "./diagnostics";
import { useKeysQuestion } from "./keysQuestion";
import { useSetup } from "./setup";
import { useEditor } from "./store";
import type { TelemetryStatus } from "./types";
import { useWelcome, welcomedBefore } from "./welcome";

/** An example of a problem report, line by line: the failure, the media, the computer and what came before it. */
export const REPORT_EXAMPLE = [
  "Export failed: MEDIA_UNREADABLE",
  "File 1 (video, 4 clips): mov · hevc 1080×1920 29.97 fps VFR · rotated 90° · aac 48 kHz · iPhone 15 Pro",
  "Nuzky 0.2.0 · macOS 26.1 · Apple M3 · 16 GB",
  "Before it: import 2 files · user splitClip · job captions done · job export started",
];

/**
 * Help improve Nuzky: what Nuzky may send its author (src-tauri/src/telemetry.rs), and the question that asks once.
 * Setup asks it; a person who left setup without answering is asked at the next launch.
 */
export const useTelemetry = create<{
  status: TelemetryStatus | null;
  open: boolean;
  due: boolean;
  error: string | null;
  /** The crash notice still offers its report. */
  crashReport: boolean;
}>(() => ({
  status: null,
  open: false,
  due: false,
  error: null,
  crashReport: false,
}));

export const CRASHED = "Nuzky closed unexpectedly. Your project is as it was last saved.";

export function startTelemetry(status: TelemetryStatus) {
  useTelemetry.setState({ status, due: !status.asked && welcomedBefore });
  askIfDue();
}

/** Asks once nothing else is in the way: a recovered project, setup, Get set up or the keys question. */
function askIfDue() {
  const t = useTelemetry.getState();
  const { snap } = useEditor.getState();
  if (!t.due || t.open || !snap || snap.recovery || useWelcome.getState().open || useSetup.getState().open || useKeysQuestion.getState().open) return;
  useTelemetry.setState({ open: true, due: false });
}
useEditor.subscribe((s, prev) => s.snap?.recovery !== prev.snap?.recovery && window.setTimeout(askIfDue));
useWelcome.subscribe((s, prev) => s.open !== prev.open && window.setTimeout(askIfDue));
useSetup.subscribe((s, prev) => s.open !== prev.open && window.setTimeout(askIfDue));
useKeysQuestion.subscribe((s, prev) => s.open !== prev.open && window.setTimeout(askIfDue));

async function act(run: () => Promise<TelemetryStatus>) {
  useTelemetry.setState({ error: null });
  try {
    useTelemetry.setState({ status: await run() });
    return true;
  } catch (e) {
    useTelemetry.setState({ error: plainError(errorText(e)) });
    return false;
  }
}

export const setTelemetry = (problems: boolean, conversations: boolean) => act(() => api.setTelemetry(problems, conversations));
export const deleteTelemetry = () => act(api.deleteTelemetry);

/** Keeps what the person allows; true once Nuzky has saved it. Allowing nothing also counts as an answer. */
export async function keepTelemetry(choice: { problems: boolean; conversations: boolean }) {
  if (!(await setTelemetry(choice.problems, choice.conversations))) return false;
  const coversCrashNotice = choice.problems && useTelemetry.getState().crashReport;
  if (coversCrashNotice) void sendReport();
  return true;
}

/** The question's answer: Share with what was ticked, or Don't share. */
export async function answerTelemetry(choice: { problems: boolean; conversations: boolean } | null) {
  useTelemetry.setState({ open: false });
  if (!choice) {
    useTelemetry.setState((s) => ({ status: s.status && { ...s.status, asked: true } }));
    return void api.telemetryNotNow().catch(() => {});
  }
  if (!(await keepTelemetry(choice))) return void useEditor.getState().toast({ kind: "error", text: useTelemetry.getState().error ?? "Nuzky couldn't save your choice." });
  if (choice.problems || choice.conversations) useEditor.getState().toast({ kind: "success", text: "Thank you! Change it any time in Settings › Privacy." });
}

/** Send crash report: the report goes at once, whether or not Problems and usage is on, and the notice goes. */
export async function sendReport() {
  const { toast, toasts, dismissToast } = useEditor.getState();
  useTelemetry.setState({ crashReport: false });
  const notice = toasts.find((t) => t.text === CRASHED);
  if (notice) dismissToast(notice.id);
  try {
    await api.sendReport("");
    toast({ kind: "success", text: "Crash report sent. Thank you!" });
  } catch (e) {
    toast({ kind: "error", text: plainError(errorText(e)), action: { label: "Report a bug…", run: reportBug } });
  }
}
