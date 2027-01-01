import { Channel } from "@tauri-apps/api/core";
import { create } from "zustand";
import { useAgent } from "./agent";
import { api, errorText } from "./api";
import { reportBug } from "./diagnostics";
import { showEditor } from "./library";
import { useSounds } from "./sounds";
import { useEditor, whenIdle } from "./store";
import { stored } from "./stored";
import type { JobEvent, UpdateWay } from "./types";
import { hasNotes, openWhatsNew, releasedOn, versionsBefore } from "./whatsNew";

/**
 * Whether a newer Nuzky was released, and installing it. A check asks the backend, which reads only
 * the version on the latest GitHub release. Automatic checks run 10 s after start and then at most
 * once a day, also across launches, and say nothing when they fail; Check for updates always answers.
 * Only Update downloads anything: the backend keeps the package once its signature matches the key
 * built into Nuzky, and installs it and restarts once it is downloaded if the user left Nuzky alone meanwhile, otherwise
 * only when they choose Restart to update. Going back to an earlier version takes the same way.
 */
type Updates = {
  /** This Nuzky's version. */
  version: string;
  /** False when update checks are turned off for this installation; nothing is asked then. */
  enabled: boolean;
  /** How this copy gets another version: Nuzky's own updater, with the .rpm or not, Flathub, or a newer .flatpak installed over it. */
  way: UpdateWay;
  /** Check by itself, as the user chose; on unless turned off. */
  auto: boolean;
  /** A newer released version, or null. */
  latest: string | null;
  /** This copy can install `latest` itself; otherwise the release page has its installers. */
  canInstall: boolean;
  /** A check in flight; one the user asked for shows until it answers. */
  checking: "auto" | "manual" | null;
  /** Installing `back ?? latest`: downloading (the percentage, null until the size is known), downloaded and waiting for a restart, being installed, or installed and waiting for a restart. */
  install: { stage: "downloading"; percent: number | null } | { stage: "ready" | "installing" | "installed" } | null;
  /** The earlier version `install` goes back to; null for an update. */
  back: string | null;
  /** While Go back to an earlier version is open: the versions it offers, newest first, whether this copy can install them itself, and whether the terminal's `nuzky` would then open the window of one that has no command. */
  choosing: { versions: { version: string; date: string | null }[]; canInstall: boolean; commandStays: boolean } | null;
};

type Saved = { auto: boolean; checkedAt: number; latest: string | null; canInstall: boolean; /** The version that checked; another one checks anew. */ by: string };

/** What the restarted Nuzky gets from the one that installed the update (`take_note` in updates.rs). */
type Note = { /** The version it updated from; the restarted one itself after going back, as an older Nuzky would say it was updated. */ from: string; wentBack?: boolean; view: "home" | "editor"; draft: string };

const KEY = "nuzky.updates";
const FIRST_CHECK_MS = 10_000;
const DAY_MS = 24 * 60 * 60 * 1000;
const HOUR_MS = 60 * 60 * 1000;
const VERSIONS_BACK = 3;

function load(): Partial<Saved> {
  const v = stored<Partial<Saved>>(KEY);
  return v && typeof v === "object" ? v : {};
}

let checkedAt = 0;
let started = false;

export const useUpdates = create<Updates>(() => ({ version: "", enabled: false, way: "nuzky", auto: true, latest: null, canInstall: false, checking: null, install: null, back: null, choosing: null }));

/**
 * While Nuzky goes back, the state is left as the earlier version's own check of this moment that found nothing newer:
 * that version reads it at start, whatever its age, so its automatic check waits a day before it offers an update.
 */
function save() {
  const { version, auto, latest, canInstall, back } = useUpdates.getState();
  const saved: Saved = back ? { auto, checkedAt: Date.now(), latest: null, canInstall, by: back } : { auto, checkedAt, latest, canInstall, by: version };
  localStorage.setItem(KEY, JSON.stringify(saved));
}

/** Once per launch, after boot. `note` comes from the Nuzky that restarted to update; only one boot gets it. */
export function startUpdates(version: string, enabled: boolean, way: UpdateWay, note: string | null) {
  if (note) restarted(version, note);
  if (started) return;
  started = true;
  const saved = load();
  const same = saved.by === version;
  checkedAt = same && Number.isFinite(saved.checkedAt) ? Number(saved.checkedAt) : 0;
  useUpdates.setState({ version, enabled, way, auto: saved.auto !== false, latest: same && typeof saved.latest === "string" ? saved.latest : null, canInstall: same && saved.canInstall === true });
  if (!enabled) return;
  window.setTimeout(checkIfDue, FIRST_CHECK_MS);
  window.setInterval(checkIfDue, HOUR_MS);
  useUpdates.subscribe(announce);
  useEditor.subscribe(announce);
  announce();
}

/** A toast already offered a newer version in this launch. */
let announced = false;

/**
 * Once a launch, the first time the editor shows while a newer version is out, a toast offers it,
 * so someone who edits all day sees it beside the top bar's capsule. The home screen has the sidebar's row.
 */
function announce() {
  const { enabled, latest, canInstall, checking, install } = useUpdates.getState();
  // A check the user asked for answers with the same toast.
  if (!enabled || !latest || install || checking === "manual" || announced || useEditor.getState().view !== "editor") return;
  announced = true;
  useEditor.getState().toast(available(latest, canInstall));
}

const available = (latest: string, canInstall: boolean) => ({
  kind: "info" as const,
  text: `Nuzky ${latest} is available.${(!canInstall && byHand() && ` ${byHand()}`) || ""}`,
  action: canInstall ? { label: "Update", run: () => void installUpdate(), valid: () => !useUpdates.getState().install } : { label: "Download from GitHub…", run: downloadUpdate },
});

/** Back where the update was installed from, with what was typed for the AI. */
function restarted(version: string, text: string) {
  let note: Partial<Note>;
  try {
    note = JSON.parse(text);
  } catch {
    return;
  }
  if (note.wentBack) useEditor.getState().toast({ kind: "success", text: `Went back to Nuzky ${version.replaceAll("-", "\u2011")}.` });
  else if (note.from && note.from !== version)
    useEditor.getState().toast({ kind: "success", text: `Updated to Nuzky ${version.replaceAll("-", "\u2011")}.`, action: hasNotes(version) ? { label: "What's new", run: openWhatsNew } : undefined });
  if (note.view === "editor") showEditor();
  if (note.draft && !useAgent.getState().draft) useAgent.setState({ draft: note.draft });
}

function checkIfDue() {
  if (useUpdates.getState().auto && Date.now() - checkedAt >= DAY_MS) void checkForUpdates(false);
}

/** `manual` answers with a toast, also when this is the latest version or the check failed, and also when it joins a check that was running. */
export async function checkForUpdates(manual: boolean) {
  const { enabled, checking, version, install } = useUpdates.getState();
  // While an update is installed, the version it installs stays the one offered.
  if (!enabled || install) return;
  // A check already on its way answers this one too.
  if (checking) {
    if (manual) useUpdates.setState({ checking: "manual" });
    return;
  }
  useUpdates.setState({ checking: manual ? "manual" : "auto" });
  const asked = () => useUpdates.getState().checking === "manual";
  // A failed check counts too, so an unreachable server is asked at most once a day.
  checkedAt = Date.now();
  try {
    const found = await api.checkForUpdate();
    const latest = found?.version ?? null;
    useUpdates.setState({ latest, canInstall: !!found?.canInstall });
    if (asked()) {
      const toast = useEditor.getState().toast;
      if (latest) {
        announced = true;
        toast(available(latest, !!found?.canInstall));
      } else toast({ kind: "success", text: `Nuzky ${version} is the latest version.` });
    }
  } catch (e) {
    console.warn("Update check failed", errorText(e));
    if (asked()) useEditor.getState().toast({ kind: "error", text: "Couldn't check for updates. Check your internet connection or try again later." });
  } finally {
    useUpdates.setState({ checking: null });
    save();
  }
}

export function setAutoCheck(auto: boolean) {
  useUpdates.setState({ auto });
  save();
  if (auto) checkIfDue();
}

/** The work restarting would cut short, in order, as the backend names it too (`work_of` in updates.rs). Preparing sound, a preview copy, a person outline, measured eyes, a camera's motion or what an agent reads of the picture starts again after the restart. */
const WORK: [string, (j: JobEvent) => boolean][] = [
  ["the export", (j) => j.kind === "export" || j.id.startsWith("cover-export:") || (j.kind === "agent" && j.label === "Exporting")],
  ["speech recognition", (j) => j.kind === "captions" || j.kind === "transcript" || (j.kind === "agent" && j.label === "Transcribing")],
  ["the model download", (j) => j.kind === "speech-model" || j.kind === "vision-models" || j.kind === "scene-model" || j.kind === "separation-model" || j.kind === "enhance-model" || j.kind === "object-model" || j.kind === "voice-model"],
  ["learning your style", (j) => j.kind === "style"],
  ["the analysis", (j) => j.kind !== "audio" && j.kind !== "proxy" && j.kind !== "matte" && j.kind !== "eyes" && j.kind !== "stabilize" && j.kind !== "enhance" && j.kind !== "object" && !(j.kind === "agent" && j.label === "Looking at your videos")],
];

function workOf(aiRun: string | null, jobs: Record<string, JobEvent>): string | null {
  if (aiRun) return "an AI edit";
  const running = Object.values(jobs).filter((j) => j.status === "running");
  return WORK.find(([, is]) => running.some(is))?.[0] ?? null;
}

/** What restarting now would cut short, or null. */
export function restartBlocker(): string | null {
  if (useAgent.getState().status !== "idle") return "an AI edit";
  const { aiRun, jobs } = useEditor.getState();
  return workOf(aiRun, jobs);
}

/** `restartBlocker`, rendering again only when it changes. */
export function useRestartBlocker(): string | null {
  const agent = useAgent((s) => s.status !== "idle");
  const work = useEditor((s) => workOf(s.aiRun, s.jobs));
  return agent ? "an AI edit" : work;
}

export const waitFor = (work: string) => `Restart when ${work} finishes`;

/** Errors that trying again cannot fix; Download from GitHub can. */
const FINAL = ["UPDATE_NO_PACKAGE", "UPDATE_SIGNATURE", "UPDATE_SOURCE", "UPDATE_FOLDER"];

/**
 * Downloads the newer version and checks its signature. When the user hasn't touched Nuzky since choosing Update and
 * nothing is open or playing, Nuzky restarts into it at once; otherwise only when they choose Restart to update, so a
 * restart never cuts into what they are doing.
 */
export async function installUpdate() {
  const { latest, install, canInstall } = useUpdates.getState();
  if (!latest || install) return;
  if (!canInstall) return downloadUpdate();
  await download(latest, null);
}

/** Opens Go back to an earlier version. */
export async function chooseEarlier() {
  try {
    const [canInstall, commandStays, versions] = await Promise.all([
      api.canInstallUpdate(),
      api.terminalCommandOutlives(),
      Promise.all(earlierVersions().map(async (version) => ({ version, date: await releasedOn(version) }))),
    ]);
    if (versions.length && !useUpdates.getState().install) useUpdates.setState({ choosing: { versions, canInstall, commandStays } });
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: `Couldn't list the earlier versions: ${errorText(e)}` });
  }
}

/** The last release without an .rpm and without the `nuzky` command. */
const LAST_WITHOUT = "0.1.21-alpha";
const upToLastWithout = () => [LAST_WITHOUT, ...versionsBefore(LAST_WITHOUT)];

export const hasCommand = (version: string) => !upToLastWithout().includes(version);

/** The versions Nuzky can go back to. The .rpm goes back only to releases that have one, and a Flatpak only from a terminal. */
export function earlierVersions(): string[] {
  const { version, way } = useUpdates.getState();
  if (way === "flathub" || way === "flatpakFile") return [];
  const versions = versionsBefore(version).slice(0, VERSIONS_BACK);
  const without = way === "rpm" ? upToLastWithout() : [];
  return versions.filter((v) => !without.includes(v));
}

/** What to do with a newer version this copy can't install itself, or null. */
export const byHand = () => (useUpdates.getState().way === "flatpakFile" ? "Download its .flatpak and install it over this one." : null);

export function closeEarlier() {
  useUpdates.setState({ choosing: null });
  focusUpdateButton();
}

/** Downloads the earlier `version` and restarts into it as `installUpdate` does. */
export async function goBack(version: string) {
  if (useUpdates.getState().install) return;
  await download(version, version);
}

/** Drops the earlier version that waits for a restart. */
export function stay() {
  const { install, back } = useUpdates.getState();
  if (!back || install?.stage !== "ready") return;
  cancelUpdate();
  useUpdates.setState({ install: null, back: null });
  save();
  focusUpdateButton();
}

async function download(version: string, back: string | null) {
  const progress = new Channel<number>();
  progress.onmessage = (percent) => useUpdates.getState().install?.stage === "downloading" && useUpdates.setState({ install: { stage: "downloading", percent } });
  useUpdates.setState({ install: { stage: "downloading", percent: null }, back });
  // Written early as well: on Windows the installer ends Nuzky at once, maybe before a later write reaches the disk.
  if (back) save();
  let touched = false;
  const touch = () => (touched = true);
  addEventListener("keydown", touch, true);
  addEventListener("pointerdown", touch, true);
  try {
    await api.downloadUpdate(back, progress);
  } catch (e) {
    useUpdates.setState({ install: null, back: null });
    if (back) save();
    return failed(e, back, () => void (back ? goBack(back) : installUpdate()));
  } finally {
    removeEventListener("keydown", touch, true);
    removeEventListener("pointerdown", touch, true);
  }
  useUpdates.setState({ install: { stage: "ready" } });
  if (restartBlocker()) return;
  if (!touched && leftAlone()) return restartToUpdate();
  useEditor.getState().toast({
    kind: "info",
    text: `Nuzky ${version} is ready.`,
    // Work that starts meanwhile takes the toast away, and Restart to update waits for it.
    action: { label: "Restart now", run: () => void restartToUpdate(), valid: () => useUpdates.getState().install?.stage === "ready" && !restartBlocker() },
  });
}

/** The person is in Nuzky, with nothing playing and no dialog or menu open. */
export const leftAlone = () =>
  document.hasFocus() && !useEditor.getState().playing && !useSounds.getState().preview && !document.querySelector("dialog[open], [aria-modal='true'], [role=menu]");

/** Saves the project, installs the downloaded update and restarts; work that started meanwhile postpones the restart. */
export async function restartToUpdate() {
  const { install, latest, version, back } = useUpdates.getState();
  if (install?.stage !== "ready" && install?.stage !== "installed") return;
  const toast = useEditor.getState().toast;
  const work = restartBlocker();
  if (work) return toast({ kind: "warning", text: `${waitFor(work)}.` });
  // A field keeps what was typed until Enter or leaving it; leaving it now saves it with the project.
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  useUpdates.setState({ install: { stage: "installing" } });
  await whenIdle();
  const note: Note = { from: back ?? version, ...(back && { wentBack: true }), view: useEditor.getState().view, draft: useAgent.getState().draft };
  if (back) save();
  try {
    // Unless work started while it installed, Nuzky restarts and this page ends here.
    if (!(await api.restartToUpdate(JSON.stringify(note)))) return;
    // Restart to update waits for the work, then offers itself again.
    useUpdates.setState({ install: { stage: "installed" } });
    toast({ kind: "info", text: `Nuzky ${back ?? latest} is installed and starts at the next restart.` });
  } catch (e) {
    useUpdates.setState({ install: { stage: install.stage } });
    failed(e, back, () => void restartToUpdate());
  }
}

/** Says what went wrong and offers what can help: trying again, the installers on GitHub, or for a bad signature a bug report. */
function failed(e: unknown, back: string | null, retry: () => void) {
  focusUpdateButton();
  const error = errorText(e);
  const code = error.match(/^[A-Z_]+(?=:)/)?.[0] ?? "";
  if (code === "CANCELLED") return;
  if (!code) console.warn("Update failed", error);
  const toast = useEditor.getState().toast;
  const text = code ? error.slice(code.length + 1).trim() : "Couldn't install the update. Try again.";
  if (code === "UPDATE_LATEST") {
    useUpdates.setState({ latest: null });
    save();
    return toast({ kind: "info", text });
  }
  if (code === "UPDATE_BUSY") return toast({ kind: "warning", text });
  const download = { label: "Download from GitHub…", run: () => openRelease(back) };
  if (!FINAL.includes(code)) return toast({ kind: "error", text, action: { label: "Try again", run: retry }, secondary: download });
  // This copy can't install this version; for an update the menus offer the release page instead.
  useUpdates.setState(back ? { install: null, back: null } : { install: null, canInstall: false });
  save();
  toast({ kind: "error", text, action: code === "UPDATE_SIGNATURE" ? { label: "Report a bug…", run: reportBug } : download });
}

export function cancelUpdate() {
  void api.cancelUpdate();
}

/** Where the keyboard goes on after the download's Stop, a failure or a closed dialog took the focused control away. */
function focusUpdateButton() {
  requestAnimationFrame(() => {
    if (document.activeElement && document.activeElement !== document.body) return;
    document.querySelector<HTMLElement>(useEditor.getState().view === "home" ? "[data-version]" : "[data-update-button]")?.focus();
  });
}

/** Opens the latest release's page in the browser: what's new, and the installers. */
export const downloadUpdate = () => openRelease(null);

/** Opens the page of `version`'s release, or the latest one's. */
export function openRelease(version: string | null) {
  api.openReleasePage(version).catch((e) => useEditor.getState().toast({ kind: "error", text: `Couldn't open the download page: ${errorText(e)}` }));
}
