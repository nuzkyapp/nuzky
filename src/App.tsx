import { Suspense, lazy, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AlertCircle } from "lucide-react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { showInFolder } from "./lib/folder";
import { api, errorText, plainError } from "./lib/api";
import { setLimits } from "./lib/limits";
import { onFacesJob } from "./lib/faces";
import { onReframeJob } from "./lib/reframe";
import { loadOwnSetup, OWN_DOWNLOAD, onOwnDownload, onOwnVoiceJob } from "./lib/ownVoice";
import { onDubJob } from "./lib/dub";
import { lookOnline, useOnlineSpeech } from "./lib/onlineSpeech";
import { STOPPED, isCharged } from "./lib/onlineWords";
import { onSpeechJob, onVoiceJob } from "./lib/readAloud";
import { onSplitSoundJob } from "./lib/splitSound";
import { onFollowJob } from "./lib/follow";
import { canRetrySpeech, canTranscribeAgain, followModel, forgetHeard, loadCutLevel, offerBetterModel, onSpeechHeard, retrySpeech, shareLanguage, transcribeJobAgain, useSpeech, whileHere } from "./lib/speech";
import { SPEECH_MODEL_IDS } from "./lib/transcript";
import { useNames } from "./lib/names";
import { reportBug } from "./lib/diagnostics";
import { CRASHED, sendReport, startTelemetry, useTelemetry } from "./lib/telemetry";
import { listed } from "./lib/beatText";
import { currentEpoch, leftBehind, PLUGIN_RUN, runningExports, runWasDiscarded, type Toast, undoAction, useEditor } from "./lib/store";
import { formatDuration } from "./lib/time";
import { MOVES_SOURCE, RESTS_IN_COVER, RESTS_IN_FULL, RESTS_IN_INTRO, WORKS_IN_LOOKS, WORKS_IN_REELS, isClipboard, runAction } from "./lib/actions";
import type { Asset, HeardWords, JobEvent, ProjectSummary, Snapshot, ModelQuestion, Transport } from "./lib/types";
import { accountPage } from "./components/WebPage";
import { AGENT_VISION_MODELS } from "./components/ModelQuestionDialog";
import { showsVisionDownload } from "./components/setup/steps/VisionStep";
import { useYoutube } from "./lib/youtube";
import { useTeams } from "./lib/teams";
import { watchTeams } from "./lib/teamWatch";
import { addToTeam } from "./lib/teamShare";
import { importLutPaths, useLuts } from "./lib/color";
import { MEDIA_EXTENSIONS, importPaths, mediaKind, refreshMissing, resolveDrop } from "./components/panel/assets";
import { Toasts } from "./components/Toasts";
import { attach, listenAgentEvents, panelRunEnded, takeRunSummary, useAgent } from "./lib/agent";
import { agentUsed, useAgentCursor } from "./lib/agentCursor";
import { listenNearby, useNearby } from "./lib/nearby";
import { listenRemote, useRemote } from "./lib/remote";
import { introRunsIn, introStarts, introTells, openVideos, resumeAtLaunch, skipIntro, startIntro, useIntro, useIntroRuns, useIntroStarts } from "./lib/intro";
import { listenNextMove, useNextMove } from "./lib/nextMove";
import { listenPreviewWindow, usePreviewWindow } from "./lib/previewWindow";
import { togglePanel, useDock, useDockLayout, useWindowSize } from "./lib/dock";
import { checkYtdlp, useSetup } from "./lib/setup";
import { GAP, HEADER_COL, MARGIN, RAIL, RAIL_WHOLE_H, SHORT_H, paneLayout, topBar, usePanes } from "./lib/layout";
import { wholeTimelineHeight } from "./lib/trackRows";
import { Button, DisabledHint, Tooltip } from "./components/ui";
import { Home } from "./components/home/Home";
import { openDraft, useCapCut, openDraftFolder } from "./lib/capcut";
import { newProjectFromMedia, openProject, refreshLibrary, showHome, trashProjects, useLibrary } from "./lib/library";
import { dragPoint, useSandbox } from "./lib/system";
import { checkForUpdates, startUpdates, useUpdates } from "./lib/updates";
import { startWelcome, useWelcome } from "./lib/welcome";
import { startWhatsNew } from "./lib/whatsNew";
import { importOwn, useSounds } from "./lib/sounds";
import { countExport } from "./lib/star";
import { useStickers } from "./lib/stickers";
import { useGallery } from "./lib/gallery";
import { listenEffects, listenPlugins, loadEffectIssues, runPlugin, usePlugins, warnExported } from "./lib/plugins";
import { exportVideo } from "./components/ExportDialog";
import { addProjects, findDrafts, listenStyle, loadStyle, useStyle } from "./lib/style";
import { listenTemplate, measure, useTemplate } from "./lib/template";
import { TEMPLATE_EXTENSION, importTemplate } from "./lib/templates";
import { dropOnTeam, forTeams } from "./lib/teamHome";
import { closeCover, closeExport, deleteOverlay, deleteText, loadModels as loadVisionModels, onCoverJob, selectedOverlay, useCover } from "./lib/cover";
import { answerNextFolder, answerNextSave, foldersAsked, savesAsked } from "./lib/exportFolder";
import { candidateOf, closeReels, onFindHereJob, onReelsJob, openReelsToFind, playEnding, toggleReelPlay, useReels } from "./lib/reels";
import { closeLooks, useLooks } from "./lib/agentVersions";
import { useChapters } from "./lib/chapters";
import { onBeatsFound } from "./lib/beats";
import { onZoomsJob } from "./lib/zooms";
import { closeSource, useSource } from "./lib/source";
import { appWindow, toggleFullPreview, usePreview } from "./lib/preview";
import { titleWindow } from "./lib/window";
import { actionOf, chordsOf, suppressSpaceRelease, useKeys } from "./lib/keys";
import { useKeysQuestion } from "./lib/keysQuestion";
import { openSettings, useSettings } from "./lib/settings";
import { useAccount } from "./lib/account";
import { useMicLevel, useVoiceover } from "./lib/voiceover";

const isMedia = (path: string) => MEDIA_EXTENSIONS.includes(path.split(".").pop()?.toLowerCase() ?? "");

/** Whether a point is over the AI panel, and not over something that covers it. */
const overChat = ({ x, y }: { x: number; y: number }) => !!document.elementFromPoint(x, y)?.closest("aside[aria-label=AI]");

const TEXT_INPUTS = new Set(["text", "search", "email", "number", "password", "url", "tel"]);

function isTyping(el: HTMLElement | null) {
  if (!el) return false;
  if (el.isContentEditable || el.tagName === "TEXTAREA" || el.tagName === "SELECT") return true;
  return el.tagName === "INPUT" && TEXT_INPUTS.has((el as HTMLInputElement).type);
}

/** Controls whose own Space action (toggle, pick a menu item) wins over play and pause. */
function usesSpace(el: HTMLElement | null) {
  if (!(el instanceof Element)) return false;
  const clipSelectedByEnter = el.hasAttribute("data-clip-id");
  if (clipSelectedByEnter) return false;
  if (el instanceof HTMLInputElement && (el.type === "checkbox" || el.type === "radio")) return true;
  return /^(checkbox|radio|switch|menuitem|menuitemradio|menuitemcheckbox|option)$/.test(el.getAttribute("role") ?? "");
}

function useShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const s = useEditor.getState();
      // Settings open from anywhere, as in other apps.
      if (chordsOf(e).includes("Ctrl+,") && !document.querySelector("dialog[open], [aria-modal='true']")) {
        e.preventDefault();
        openSettings();
        return;
      }
      // The home screen and the launcher have their own keys. While an update installs, a key would change the project it is saving.
      if (s.view === "home" || s.launcherOpen || s.snap?.recovery || useUpdates.getState().install?.stage === "installing") return;
      const action = actionOf(chordsOf(e));
      const covered = !!document.querySelector("dialog[open], [aria-modal='true'], [role=menu]");
      const intro = introRunsIn(s.snap);
      if (intro && e.key === "Escape" && !covered && !usePreview.getState().full) {
        e.preventDefault();
        return skipIntro();
      }
      if (intro && action && RESTS_IN_INTRO.has(action)) {
        if (!isTyping(target) || e.ctrlKey || e.metaKey || e.altKey) e.preventDefault();
        return;
      }
      // The AI panel's and the launcher's keys also work from a text field, but only with a modifier, so typing stays typing.
      const typed = isTyping(target) && !(e.ctrlKey || e.metaKey || e.altKey);
      if (action === "aiPanel" && !typed) {
        e.preventDefault();
        togglePanel();
        return;
      }
      if (action === "projects" && !typed && !document.querySelector("dialog[open], [aria-modal='true']")) {
        e.preventDefault();
        useEditor.setState({ launcherOpen: true });
        return;
      }
      // The editor's keys stay with an open dialog.
      if (isTyping(target) || document.querySelector("dialog[open], [aria-modal='true']")) return;
      const escape = e.key === "Escape";
      // The transcript's words are not clips, and selected text, such as an error message, copies as text.
      if (action && isClipboard(action) && (target?.closest("#library-panel-transcript") || (action === "copy" && window.getSelection()?.toString()))) return;
      // A focused slider keeps its own arrow, Home and End keys.
      if (target instanceof HTMLInputElement && target.type === "range" && /^(Arrow|Home$|End$|Page)/.test(e.key)) return;
      // In the cover editor the playhead is the cover's frame and nothing plays; the clip keys rest.
      const cover = useCover.getState();
      if (cover.open) {
        if (escape) {
          if (cover.selected !== null) useCover.setState({ selected: null });
          else closeCover();
          return;
        }
        const overlay = selectedOverlay(cover.selected);
        if (action === "delete" && (typeof cover.selected === "number" || overlay !== null)) {
          e.preventDefault();
          void (typeof cover.selected === "number" ? deleteText(cover.open, cover.selected) : deleteOverlay(cover.open, overlay!));
          return;
        }
        if (action && RESTS_IN_COVER.has(action)) {
          e.preventDefault();
          return;
        }
      }
      // Comparing versions, playback and the timeline's view work as ever, the clip keys rest.
      if (s.comparing !== null) {
        if (escape && !usePreview.getState().full) return closeLooks();
        if (action && !WORKS_IN_LOOKS.has(action)) return e.preventDefault();
      }
      // Choosing reels plays the current reel; undo, redo and frame steps work as in the editor, the clip keys rest.
      const reels = useReels.getState();
      if (reels.open && !(action && WORKS_IN_REELS.has(action))) {
        const reel = candidateOf(s.snap?.project, reels.current);
        if (escape) closeReels();
        else if (action === "playPause" && !(e.key === " " && usesSpace(target))) {
          e.preventDefault();
          if (!e.repeat) {
            if (e.key === " ") suppressSpaceRelease();
            toggleReelPlay();
          }
        } else if (action === "goStart" && reel) s.seek(reel.startUs);
        else if (action === "goEnd") playEnding();
        return;
      }
      // A media item in the preview takes the playback keys; Esc shows the timeline again.
      const source = useSource.getState();
      if (source.asset) {
        if (escape && !usePreview.getState().full) {
          closeSource();
          return;
        }
        if (action && MOVES_SOURCE.has(action)) {
          if (action !== "goStart" && action !== "goEnd") e.preventDefault();
          runAction(action);
          return;
        }
      }
      if (escape) {
        if (usePreview.getState().full) void toggleFullPreview();
        else s.select([]);
        return;
      }
      if (!action) return;
      // Full screen hides the timeline; the keys that would change it unseen rest.
      if (usePreview.getState().full && RESTS_IN_FULL.has(action)) {
        e.preventDefault();
        return;
      }
      if (action === "cutPrev" || action === "cutNext") {
        // A focused clip keeps these keys to move between tracks.
        if (cover.open || e.defaultPrevented || !s.snap) return;
        e.preventDefault();
        return runAction(action);
      }
      if (e.key === " " && usesSpace(target)) return;
      e.preventDefault();
      // A focused button would also be clicked when Space is released; that release is held back instead of taking
      // focus away, so the keyboard user stays where they were. Holding Space acts once.
      if (e.key === " ") {
        if (e.repeat) return;
        suppressSpaceRelease();
      }
      runAction(action, e.repeat);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

let speechAdvice = 0;
/** What a speech job made. A sentence after the count says what to do next, so its toast waits to be read, until the next one. */
function toastSpeech(text: string, action?: Toast["action"]) {
  const { toast, dismissToast } = useEditor.getState();
  dismissToast(speechAdvice);
  const sticky = text.includes(". ");
  toast({ kind: "success", text, sticky, action });
  if (sticky) speechAdvice = useEditor.getState().toasts.at(-1)?.id ?? 0;
}

/** One-click retry for the wrong-language advice, for local recognition only so it never charges ElevenLabs. */
function speechAdviceAction(text: string, job: JobEvent): Toast["action"] {
  if (!text.includes("choose Transcribe again") || useOnlineSpeech.getState().on || !canTranscribeAgain(job.id)) return undefined;
  const here = whileHere();
  return {
    label: "Transcribe again",
    run: () => transcribeJobAgain(job.id),
    valid: () => here() && canTranscribeAgain(job.id) && !useEditor.getState().aiRun,
  };
}

function onJob(job: JobEvent) {
  if (leftBehind(job)) return;
  const { toast, exportOpen, exportJobId } = useEditor.getState();
  const phase = useEditor.getState().jobs[job.id]?.phase;
  useEditor.setState({ jobs: { ...useEditor.getState().jobs, [job.id]: job } });
  if (job.kind === "cover" || job.kind === "vision-models") onCoverJob(job);
  // Stopped or failed, a recognition keeps no words of the file it was in.
  if ((job.kind === "captions" || job.kind === "transcript") && (job.status === "failed" || job.status === "cancelled")) forgetHeard();
  if (job.kind === "reframe") onReframeJob(job);
  if (job.kind === "follow") onFollowJob(job);
  if (job.kind === "faces") onFacesJob(job);
  if (job.kind === "split-sound") onSplitSoundJob(job);
  if (job.kind === "speech") onSpeechJob(job);
  if (job.kind === "dub") onDubJob(job);
  if (job.id === OWN_DOWNLOAD) void onOwnDownload(job);
  else if (job.kind === "voice-model") {
    void onVoiceJob(job);
    if (job.status !== "running") void loadOwnSetup();
  }
  if (job.kind === "own-voice") void onOwnVoiceJob(job);
  if (job.id.startsWith("split:") && job.status === "done") useEditor.getState().reloadWaveform(job.id.slice("split:".length));
  if (job.kind === "reels") onReelsJob(job);
  if (job.kind === "reels-find" || job.kind === "transcript") onFindHereJob(job);
  if (job.kind === "zooms") onZoomsJob(job);
  if (job.kind === "beats" && job.status === "done") onBeatsFound(job.id.slice("beats:".length));
  if (job.kind === "beats" && job.status === "failed") toast({ kind: "error", text: `The beat could not be found: ${plainError(job.message ?? "")}` });
  if (introTells(job)) return;
  if (job.kind === "captions" && job.status === "done") {
    const text = `Added ${job.output ?? "captions"}`;
    toastSpeech(text, speechAdviceAction(text, job));
  }
  // The dialog closes once an export starts, so a toast says what it was drawn without, unless one already names it.
  const exported = job.kind === "export" || job.id.startsWith("cover-export:");
  if (exported && job.status === "done" && job.message) warnExported(job.message);
  // An effect the export gave up on is no longer only too slow for the preview.
  if (exported && job.status === "done" && job.message) void loadEffectIssues();
  // The panel shows the failure too, with Open logs folder. In another project the toast goes.
  const retry = accountPage(job.message) ?? { label: "Try again", run: () => retrySpeech(job.id), valid: () => canRetrySpeech(job.id) };
  if ((job.kind === "captions" || job.kind === "transcript") && job.status === "failed")
    void offerBetterModel(job.id, job.message ?? "").then((offered) => {
      const shown = document.querySelector<HTMLElement>("[data-library-pane]")?.offsetParent && useEditor.getState().panelTab === (job.kind === "captions" ? "captions" : "transcript");
      const told = shown && (accountPage(job.message) || job.message?.includes("ANSWER_LOST"));
      if (!offered && !told) toast({ kind: "error", text: `${job.kind === "captions" ? "Captions" : "Transcript"} failed: ${plainError(job.message ?? "")}`, action: retry });
    });
  if ((job.kind === "captions" || job.kind === "transcript") && job.status === "cancelled" && isCharged(phase)) {
    toast({ kind: "info", text: STOPPED, sticky: true });
    speechAdvice = useEditor.getState().toasts.at(-1)?.id ?? 0;
  }
  if (job.kind === "transcript" && job.status === "done") {
    const text = `Transcript ready: ${job.output ?? "words"}`;
    toastSpeech(text, speechAdviceAction(text, job));
  }
  if (job.kind === "audio" && job.status === "failed") toast({ kind: "error", text: `${job.label} failed: ${plainError(job.message ?? "")}` });
  // Get set up's download finishes its step, also when the step was skipped or Get set up closed meanwhile.
  if (job.id === "speech-model:setup" && job.status === "done") useSetup.getState().finishStep("captions");
  // Captions model in Get set up shows its own download's failure with Try again while it is on screen.
  const setup = useSetup.getState();
  if (job.kind === "speech-model" && job.status === "failed" && !(job.id === "speech-model:setup" && setup.open && setup.current === "captions"))
    toast({ kind: "error", text: plainError(job.message ?? "") });
  if (job.kind === "proxy" && job.status === "failed")
    toast({ kind: "error", text: `${job.label} failed: ${plainError(job.message ?? "")}. The preview plays the original file, which can stutter.` });
  if (job.kind === "matte" && job.status === "failed")
    toast({ kind: "error", text: `${job.label} failed: ${plainError(job.message ?? "")}. The clip shows as recorded; choose None for its background to export it.` });
  if (job.kind === "matte" && job.output === "nobody") toast({ kind: "info", text: `No person was found in ${job.label.replace("Finding the person in ", "")}, so it shows and exports as recorded.` });
  if (job.kind === "eyes" && job.status === "failed")
    toast({ kind: "error", text: `${job.label} failed: ${plainError(job.message ?? "")}. The clip shows as recorded; turn Eye contact off to export it.` });
  if (job.kind === "stabilize" && job.status === "failed")
    toast({ kind: "error", text: `${job.label} failed: ${plainError(job.message ?? "")}. The clip shows as recorded; turn Stabilization off to export it.` });
  if (job.kind === "enhance" && job.status === "failed")
    toast({ kind: "error", text: `${job.label} failed: ${plainError(job.message ?? "")}. The clip shows the original; turn Enhance off to export it.` });
  if (job.kind === "object" && job.status === "failed")
    toast({ kind: "error", text: `${job.label} failed: ${plainError(job.message ?? "")}. The rest of the clip shows as recorded; try again or clear Cut out object to export it.` });
  // The cover editor reports its own model downloads.
  if (job.kind === "vision-models" && job.label === "Person model" && job.status === "failed")
    toast({
      kind: "error",
      text: `${job.label} failed: ${plainError(job.message ?? "")}`,
      action: { label: "Try again", run: () => api.startVisionModels(false, "background").catch((e) => toast({ kind: "error", text: plainError(errorText(e)) })) },
    });
  if (job.kind === "vision-models" && job.label === "Person models" && job.status === "failed")
    toast({
      kind: "error",
      text: `${job.label} failed: ${plainError(job.message ?? "")}`,
      action: { label: "Try again", run: () => api.startVisionModels(false, "person").catch((e) => toast({ kind: "error", text: plainError(errorText(e)) })) },
    });
  if (job.kind === "vision-models" && job.label === "Face models" && job.status === "failed")
    toast({
      kind: "error",
      text: `${job.label} failed: ${plainError(job.message ?? "")}`,
      action: { label: "Try again", run: () => api.startVisionModels(false, "eyes").catch((e) => toast({ kind: "error", text: plainError(errorText(e)) })) },
    });
  if (job.kind === "vision-models" && job.label === "Face model" && job.status === "failed")
    toast({
      kind: "error",
      text: `${job.label} failed: ${plainError(job.message ?? "")}`,
      action: { label: "Try again", run: () => api.startVisionModels(false, "face").catch((e) => toast({ kind: "error", text: plainError(errorText(e)) })) },
    });
  // Get set up and the cover editor show their own download's failure while they are on screen.
  if (job.kind === "vision-models" && job.label === "Cover models" && job.status === "failed" && !showsVisionDownload(job.id) && !useCover.getState().open)
    toast({ kind: "error", text: `Face and person models failed: ${plainError(job.message ?? "")}`, action: { label: "Get set up", run: () => (useSetup.getState().showStep("vision"), useSetup.getState().openSetup()) } });
  // The AI went on without them; Get set up downloads them later.
  if (job.kind === "vision-models" && job.label === AGENT_VISION_MODELS && job.status === "failed")
    toast({
      kind: "error",
      text: `Face and person models failed: ${plainError(job.message ?? "")}`,
      action: { label: "Get set up", run: () => (useSetup.getState().showStep("vision"), useSetup.getState().openSetup()) },
    });
  // The AI went on without it; it asks again with the next message.
  if (((job.kind === "vision-models" && (job.label === "Voice separation model" || job.label === "Enhancing model" || job.label === "Object model")) || job.kind === "separation-model" || job.kind === "enhance-model" || job.kind === "object-model") && job.status === "failed")
    toast({ kind: "error", text: `${job.label} failed: ${plainError(job.message ?? "")}` });
  if (job.kind === "scene-model" && job.status === "failed") toast({ kind: "error", text: `Scene model failed: ${plainError(job.message ?? "")}` });
  // A cover shows the background once the person behind whom it goes is found, and the eyes and a steady picture once they are measured.
  if ((job.kind === "matte" || job.kind === "eyes" || job.kind === "stabilize" || job.kind === "enhance" || job.kind === "object") && job.status === "done") useCover.setState((s) => ({ masks: s.masks + 1 }));
  if (job.kind === "export" || job.id.startsWith("cover-export:")) endExport(job);
  countExport(job);
  // The dialog closes once an export starts, so a toast reports the result; a failure the open dialog shows itself.
  if (job.kind === "export" && job.id === exportJobId) {
    if (job.status === "done") toast({ kind: "success", text: finishedText(job.files), action: job.output ? { label: "Show in folder", run: () => showInFolder(job.output!) } : undefined });
    if (job.status === "done" || job.status === "cancelled") useEditor.setState({ exportJobId: null });
    if (job.status === "failed" && !exportOpen) toast({ kind: "error", text: `Export failed: ${plainError(job.message ?? "")}`, action: { label: "Details", run: () => useEditor.setState({ exportOpen: true }) } });
  }
}

function finishedText(files: string[]) {
  if (files.length < 2) return "Export finished";
  const names = files.map((f) => f.split(/[\\/]/).pop() || f);
  return `Export finished. Saved ${listed(names.length > 4 ? [...names.slice(0, 3), `${names.length - 3} more files`] : names)}.`;
}

function endExport(job: JobEvent) {
  if (job.status === "running") return;
  const { exportStarted, jobs, toast } = useEditor.getState();
  if (job.status !== "done" && !runningExports(jobs).length) useEditor.setState({ exportPopover: false });
  const started = exportStarted[job.id];
  if (job.status === "cancelled") {
    const name = started?.name ?? job.label.replace(/^Exporting /, "");
    toast({ kind: "info", text: `Export of ${name} cancelled. ${started?.files ? "Files already finished stay." : "No file was written."}` });
  }
  if (job.status !== "failed" && started) {
    const { [job.id]: _, ...rest } = exportStarted;
    useEditor.setState({ exportStarted: rest });
  }
  if (job.status !== "done" || !job.output) return;
  const path = job.output;
  const name = started?.files ? started.name : path.split(/[\\/]/).pop() || path;
  const folder = path.replace(/[\\/][^\\/]*$/, "");
  const facts = started ?? { projectPath: null, w: 0, h: 0, fps: 0, durationUs: 0, startedAtMs: Date.now() };
  useEditor.setState({ lastExport: { ...facts, path, name, folder, finishedAtMs: Date.now(), bytes: null } });
  api.exportDestination(path).then(
    (at) => at && useEditor.setState((s) => (s.lastExport?.path === path ? { lastExport: { ...s.lastExport, bytes: at.bytes } } : {})),
    () => {},
  );
}

function useBackendEvents() {
  useEffect(() => {
    const offs: Promise<() => void>[] = [];
    offs.push(
      listen<Transport>("transport", (e) => {
        // The timeline playing, from the phone or the AI panel, shows the timeline again.
        if (e.payload.playing) closeSource();
        useEditor.setState({ playing: e.payload.playing, timeUs: e.payload.tUs, generation: e.payload.generation });
        usePreview.setState({ rate: e.payload.rate });
      }),
    );
    offs.push(
      listen<Transport>("source-transport", (e) => useSource.setState({ playing: e.payload.playing, timeUs: e.payload.tUs, generation: e.payload.generation })),
    );
    offs.push(listen<string | null>("source-preview-error", (e) => useSource.setState({ error: e.payload })));
    offs.push(
      listen<{ revision: number; error: string | null }>("saved", (e) => {
        const snap = useEditor.getState().own ?? useEditor.getState().snap;
        if (e.payload.error) useEditor.setState({ saveState: "error" });
        else if (!snap || e.payload.revision >= snap.revision) useEditor.setState({ saveState: "saved" });
      }),
    );
    offs.push(listen<JobEvent>("job", (e) => onJob(e.payload)));
    offs.push(
      listen<string[]>("proxy-queue", (e) => {
        if (e.payload.join("\n") !== useEditor.getState().proxyQueue.join("\n")) useEditor.setState({ proxyQueue: e.payload });
      }),
    );
    offs.push(listen<HeardWords>("speech-heard", (e) => onSpeechHeard(e.payload)));
    offs.push(listen<string>("agent-tool", (e) => agentUsed(e.payload)));
    offs.push(listen<ModelQuestion | null>("speech-model-question", (e) => useEditor.setState({ speechModelQuestion: e.payload })));
    offs.push(listen<ModelQuestion | null>("vision-model-question", (e) => useEditor.setState({ visionModelQuestion: e.payload })));
    offs.push(listen<ModelQuestion | null>("scene-model-question", (e) => useEditor.setState({ sceneModelQuestion: e.payload })));
    offs.push(listen<ModelQuestion | null>("separation-model-question", (e) => useEditor.setState({ separationModelQuestion: e.payload })));
    offs.push(listen<ModelQuestion | null>("enhance-model-question", (e) => useEditor.setState({ enhanceModelQuestion: e.payload })));
    offs.push(listen<ModelQuestion | null>("object-model-question", (e) => useEditor.setState({ objectModelQuestion: e.payload })));
    offs.push(listen<ModelQuestion | null>("voice-model-question", (e) => useEditor.setState({ voiceModelQuestion: e.payload })));
    // Whether Get set up still offers the face and person models.
    void loadVisionModels();
    const offStyle = listenStyle();
    const offTemplate = listenTemplate();
    const offTeams = watchTeams();
    void loadStyle();
    offs.push(listen("transcripts-changed", () => useSpeech.setState((s) => ({ stored: s.stored + 1 }))));
    offs.push(listen("cut-level-changed", () => void loadCutLevel()));
    void loadCutLevel();
    offs.push(listenPlugins());
    offs.push(listenEffects());
    offs.push(
      listen<string>("audio-ready", (e) => {
        useEditor.getState().reloadWaveform(e.payload);
        // Hesitations are heard in the sound.
        useSpeech.setState((s) => ({ stored: s.stored + 1 }));
      }),
    );
    offs.push(listen<Snapshot>("project-changed", (e) => useEditor.getState().setSnap(e.payload, true)));
    // null: the preview recovered, e.g. after a failed frame.
    offs.push(listen<string | null>("engine-error", (e) => useEditor.setState({ engineError: e.payload })));
    let hasMedia = false;
    let single: Asset["kind"] | null = null;
    let several = false;
    let carried = { files: 0, taken: 0 };
    // The run seen last, also one already open at boot; a snapshot can clear `aiRun` before this event.
    let lastRun: string | null = useEditor.getState().aiRun;
    const unwatch = useEditor.subscribe((s, prev) => {
      // A change to the timeline, choosing a clip on it or an AI run shows the timeline, so no edit happens unseen;
      // going home stops the media item, which would play on with no transport.
      if ((s.aiRun && !prev.aiRun) || s.snap?.revision !== prev.snap?.revision || (s.selection !== prev.selection && s.selection.length > 0) || (s.view === "home" && prev.view !== "home")) closeSource();
      if (s.aiRun) lastRun = s.aiRun;
      // A new run has nothing taken back yet, even if taking back an earlier one found no run.
      if (s.aiRun && !prev.aiRun) runWasDiscarded();
    });
    offs.push(
      listen<string | null>("run-changed", (e) => {
        const { toast, snap } = useEditor.getState();
        const aiRun = lastRun;
        lastRun = e.payload;
        useEditor.setState({ aiRun: e.payload });
        // The run's last change arrived before this event, so Undo here removes the whole run; a run
        // that changed nothing, or whose changes were taken back, offers none, as it would undo the step before it.
        const summary = takeRunSummary();
        // A plugin run from the Plugins tab says how it went itself; an agent's run of the same name does not.
        if (aiRun && !e.payload && !(aiRun.startsWith(PLUGIN_RUN) && usePlugins.getState().running)) {
          const discarded = runWasDiscarded();
          // A run the AI panel's agent made shows there, with what it changed and Undo; others get a toast.
          if (!panelRunEnded(aiRun, summary)) {
            if (discarded) toast({ kind: "info", text: `Undid the AI edit: ${aiRun}` });
            else toast({ kind: "success", text: `AI edit done: ${aiRun}`, action: snap && summary?.changed ? undoAction(snap) : undefined });
          }
        }
      }),
    );
    // A project moved to the Trash that someone opened meanwhile stays; it shows again.
    offs.push(
      listen<string>("trash-failed", (e) => {
        useEditor.getState().toast({ kind: "error", text: e.payload });
        void refreshLibrary();
      }),
    );
    offs.push(
      listen("file-dialog-hidden", () =>
        useEditor.getState().toast({ kind: "error", text: "macOS didn't show the window for choosing a file. Quit Nuzky and open it again." }),
      ),
    );
    // A reloaded page starts on the projects, while the backend still remembers the editor.
    void api.setEditorShown(useEditor.getState().view === "editor");
    // The editor's own dialogs would cover the projects; an export goes on without its dialog.
    offs.push(
      listen("close-to-home", () => {
        closeExport();
        useYoutube.setState({ open: false, url: "" });
        useCapCut.setState({ opened: null });
        showHome();
      }),
    );
    // Said once each, and kept until dismissed: a settings file Nuzky could not read and kept aside.
    const setAside = () => void api.settingsSetAside().then((said) => said.forEach((text) => useEditor.getState().toast({ kind: "warning", text })), () => {});
    offs.push(listen("settings-set-aside", setAside));
    offs.push(
      listen("sound-failed", () =>
        useEditor.getState().toast({ kind: "error", text: "The sound output didn't open, so the preview is silent. Check the system's sound settings." }),
      ),
    );
    setAside();
    offs.push(listen("close-while-installing", () => useEditor.getState().toast({ kind: "info", text: `Installing ${useUpdates.getState().back ? `Nuzky ${useUpdates.getState().back}` : "the update"}. Nuzky restarts in a moment.` })));
    offs.push(
      listen<string>("close-save-failed", (e) =>
        useEditor.getState().toast({ kind: "error", text: `Your last changes could not be saved: ${e.payload}. Free some disk space, or close again to quit without them.` }),
      ),
    );
    offs.push(
      getCurrentWebview().onDragDropEvent((e) => {
        if (introStarts()) return;
        const p = e.payload;
        // While media files are dragged over the window, the timeline shows where they would land.
        if (p.type === "enter") {
          const media = p.paths.filter(isMedia);
          hasMedia = media.length > 0 || (useEditor.getState().view === "home" && useLibrary.getState().page === "team" && p.paths.some(forTeams));
          // Several files of one kind, such as songs, are offered only the places that kind can go.
          single = new Set(media.map(mediaKind)).size === 1 ? mediaKind(media[0]) : null;
          several = media.length > 1;
          carried = { files: p.paths.length, taken: media.filter((path) => mediaKind(path) !== "audio").length };
        }
        // A drag without files, such as of selected text, is none of the chat's.
        const onChat = p.type !== "leave" && carried.files > 0 && overChat(dragPoint(p.position));
        if (p.type === "enter" || p.type === "over") {
          // One place at a time shows that it takes the files.
          useEditor.setState({ fileDrag: hasMedia && !onChat ? { ...dragPoint(p.position), kind: single, several } : null });
          const fileDrop = onChat ? carried.taken : null;
          if (fileDrop !== useAgent.getState().fileDrop) useAgent.setState({ fileDrop });
        } else {
          useEditor.setState({ fileDrag: null });
          useAgent.setState({ fileDrop: null });
        }
        if (p.type !== "drop" || useEditor.getState().snap?.recovery || useWelcome.getState().open) return;
        if (onChat) return void attach(p.paths);
        const template = p.paths.find((path) => path.toLowerCase().endsWith(`.${TEMPLATE_EXTENSION}`));
        if (template) return void importTemplate(template);
        // On the home screen a dropped project opens, and dropped videos start a new project.
        if (useEditor.getState().view === "home") {
          const project = p.paths.find((path) => path.toLowerCase().endsWith(".nuzky"));
          const media = p.paths.filter(isMedia);
          if (project) return openProject({ path: project, name: project.split(/[\\/]/).pop()?.replace(/\.nuzky$/i, "") ?? "project" });
          const team = useLibrary.getState().page === "team" ? useTeams.getState().shown : null;
          if (team) return void dropOnTeam(team, p.paths);
          if (media.length > 0) return newProjectFromMedia(media);
        }
        const paths = p.paths.filter(isMedia);
        if (paths.length === 0) {
          useEditor.getState().toast({ kind: "error", text: "Those files are not video, audio or images Nuzky can open." });
          return;
        }
        // The same as while dragging, so a drop lands where the highlight said.
        const { x, y } = dragPoint(p.position);
        const target = resolveDrop(x, y, single ? { kind: single, several } : null) ?? undefined;
        importPaths(paths, target);
      }),
    );
    return () => {
      unwatch();
      offStyle();
      offTemplate();
      offTeams();
      offs.forEach((p) => p.then((off) => off()));
    };
  }, []);
}

const UI_CONTEXT_MS = 250;

/**
 * Tells agents what is selected and where the playhead is: at most every 250 ms, ending on the
 * latest values, also while playing. It follows the store directly, so the playhead moving never
 * re-renders the app.
 */
function useUiContext() {
  useEffect(() => {
    let timer = 0;
    let lastSent = 0;
    const send = () => {
      timer = 0;
      lastSent = Date.now();
      const { selection, timeUs, snap } = useEditor.getState();
      if (!snap) return;
      void api.setUiContext(selection, timeUs).catch((e) => useEditor.getState().toast({ kind: "error", text: errorText(e) }));
    };
    const unsubscribe = useEditor.subscribe((s, prev) => {
      if (timer || !s.snap?.sessionEpoch) return;
      if (s.selection === prev.selection && s.timeUs === prev.timeUs && s.snap.sessionEpoch === prev.snap?.sessionEpoch) return;
      timer = window.setTimeout(send, Math.max(0, UI_CONTEXT_MS - (Date.now() - lastSent)));
    });
    return () => {
      unsubscribe();
      window.clearTimeout(timer);
    };
  }, []);
}

function RecoveryDialog() {
  const dialog = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    dialog.current?.showModal();
    dialog.current?.querySelector<HTMLButtonElement>("[data-autofocus]")?.focus();
  }, []);
  const resolve = async (action: "keep" | "restore") => {
    setBusy(true);
    setError(null);
    try {
      const snap = await api.resolveRecovery(action, currentEpoch());
      useEditor.getState().setSnap(snap, true);
      useEditor.setState({ saveState: "saved" });
      if (action === "restore") useEditor.getState().toast({ kind: "success", text: "Previous version restored", action: undoAction(snap) });
    } catch (e) {
      setError(plainError(errorText(e)));
      setBusy(false);
    }
  };
  return (
    <dialog data-exit ref={dialog} onCancel={(e) => e.preventDefault()} aria-labelledby="recovery-title" aria-describedby="recovery-description" className="dialog-in overlay overlay-solid fixed inset-0 m-auto w-[440px] rounded-[20px] p-6 text-fg backdrop:bg-black/45">
      <h2 id="recovery-title" className="text-[17px] font-semibold">An AI edit didn't finish</h2>
      <p id="recovery-description" className="mt-3 text-[13px] text-muted">Keep the changes it made, or go back to the version before it started?</p>
      {error && <p role="alert" className="mt-3 flex items-start gap-2 text-[13px] text-danger"><AlertCircle size={16} className="shrink-0" />{error}</p>}
      <div className="mt-6 flex justify-end gap-2">
        <Button pill disabled={busy} onClick={() => void resolve("restore")}>Restore previous version</Button>
        <Button pill variant="primary" data-autofocus disabled={busy} onClick={() => void resolve("keep")}>Keep changes</Button>
      </div>
    </dialog>
  );
}

// While the video plays, overlays drop their blur (index.css): a blur over moving pictures is redone every frame.
useEditor.subscribe((s, prev) => {
  if (s.playing !== prev.playing) document.documentElement.toggleAttribute("data-playing", s.playing);
});

useEditor.subscribe((s, prev) => {
  if (s.view === prev.view) return;
  void api.setEditorShown(s.view === "editor");
  if (s.view === "editor") {
    void api.maximizeWindow();
    void refreshMissing();
  }
});

window.addEventListener("focus", () => {
  if (useEditor.getState().view === "editor") void refreshMissing();
});

// Test hook for WebDriver runs; native file dialogs cannot be automated.
if (import.meta.env.DEV)
  Object.assign(window, {
    __nuzky: { importPaths, importLutPaths, luts: useLuts, exportVideo, plugins: usePlugins, runPlugin, gallery: useGallery, store: useEditor, cover: useCover, reels: useReels, looks: useLooks, chapters: useChapters, openReelsToFind, speech: useSpeech, names: useNames, api, agent: useAgent, agentCursor: useAgentCursor, dock: useDock, setup: useSetup, library: useLibrary, style: useStyle, template: useTemplate, measureTemplate: measure, addProjects, findDrafts, newProjectFromMedia, capcut: useCapCut, openDraft, openDraftFolder, openProject, refreshLibrary, trashProjects, updates: useUpdates, checkForUpdates, sounds: useSounds, importOwn, stickers: useStickers, youtube: useYoutube, previewWindow: appWindow, separateWindow: usePreviewWindow, remote: useRemote, nearby: useNearby, source: useSource, keys: useKeys, keysQuestion: useKeysQuestion, welcome: useWelcome, telemetry: useTelemetry, settings: useSettings, openSettings, voiceover: useVoiceover, micLevel: useMicLevel, answerNextSave, savesAsked, account: useAccount, answerNextFolder, foldersAsked, intro: useIntro, startIntro, openIntroVideos: openVideos, nextMove: useNextMove, teams: useTeams, addToTeam },
  });

async function startEditor() {
  const boot = await api.boot();
  setLimits(boot.limits);
  useEditor.setState({ previewUrl: boot.previewUrl, playing: boot.transport.playing, timeUs: boot.transport.tUs });
  if (boot.engineError) useEditor.setState({ engineError: boot.engineError });
  useEditor.getState().setSnap(boot.snapshot, true, true);
  useEditor.setState({ saveState: "saved", proxyQueue: boot.proxyQueue });
  startWhatsNew(boot.version);
  useSandbox.setState({ allowPrograms: boot.allowPrograms });
  startUpdates(boot.version, boot.updateChecks, boot.updateWay, boot.updateNote);
  startTelemetry(boot.telemetry);
  void checkYtdlp();
  shareLanguage();
  void followModel();
  void sayCardFailed();
  void sayFastGone();
  void resumeAtLaunch();
  // A warning stays until dismissed, so the reason a different project opened is not missed.
  // Once per launch: StrictMode and Try again can start the editor more than once.
  if (boot.startupNotice && !startupNoticeShown) {
    startupNoticeShown = true;
    useEditor.getState().toast({ kind: "warning", text: boot.startupNotice });
  }
  // The project opens as Nuzky last saved it, about a second after the last edit; an unfinished AI edit asks itself.
  // With Problems and usage on, the report goes by itself; otherwise one click sends it.
  if (boot.crashed && !crashNoticeShown) {
    crashNoticeShown = true;
    const sends = boot.telemetry.problems;
    if (sends) void api.sendReport("").catch(() => {});
    else useTelemetry.setState({ crashReport: true });
    useEditor.getState().toast({
      kind: "warning",
      text: CRASHED,
      action: sends ? { label: "Report a bug…", run: reportBug } : { label: "Send crash report", run: () => void sendReport() },
    });
  }
  startWelcome();
}

/** Says once that a crash on the graphics card moved speech recognition to the processor, in this Nuzky, the CLI or an agent's server. */
async function sayCardFailed() {
  if (!(await api.speechCardNotice().catch(() => false))) return;
  useEditor.getState().toast({
    kind: "warning",
    text: "Your graphics card closed Nuzky while it recognised speech, so the slower processor does it now.",
    action: { label: "Open Settings", run: () => openSettings("models", "speech") },
  });
}

/** Says once to somebody who used the model Fast which one captions use now, and what that one still has to download. */
async function sayFastGone() {
  if (!(await api.retiredModelNotice().catch(() => false))) return;
  await followModel();
  const { model, slow } = useSpeech.getState();
  const now = (await api.speechModels().catch(() => [])).find((m) => m.id === model);
  if (!now) return;
  const longer = slow && model === SPEECH_MODEL_IDS[SPEECH_MODEL_IDS.length - 1] ? " It takes longer on this computer." : "";
  const instead = (await lookOnline())?.on ? "Captions still use ElevenLabs." : `Captions now use ${now.label}${now.downloaded ? "" : `, which downloads ${now.sizeMb} MB the first time`}.${longer}`;
  useEditor.getState().toast({
    kind: "warning",
    text: `The captions model Fast is gone, because it got too many words wrong. ${instead}`,
    action: { label: "Open Settings", run: () => openSettings("models", "speech") },
  });
}

let startupNoticeShown = false;
let crashNoticeShown = false;

/** Until the editor has a project: "Starting", or why starting failed with ways to go on. */
function BootScreen() {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(true);
  const [projects, setProjects] = useState<ProjectSummary[]>([]);
  /** `open` first opens or creates a project, for when the last one is what failed. */
  const start = async (open?: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await open?.();
      await startEditor();
    } catch (e) {
      setError(plainError(errorText(e)));
      setBusy(false);
      api.listProjects().then(setProjects, () => setProjects([]));
    }
  };
  useEffect(() => void start(), []);

  if (error === null)
    return (
      <div className="flex h-full items-center justify-center text-[13px] text-muted" role="status">
        Starting Nuzky…
      </div>
    );
  return (
    <div className="flex h-full items-center justify-center p-6">
      <div className="flex w-[440px] flex-col gap-4">
        <div role="alert" className="flex flex-col gap-2">
          <h1 className="text-[17px] font-semibold text-fg">Nuzky could not start</h1>
          <p className="flex items-start gap-2 text-[13px] text-danger">
            <AlertCircle size={16} className="mt-px shrink-0" />
            {error}
          </p>
        </div>
        <div className="flex gap-2">
          <Button variant="primary" pill disabled={busy} onClick={() => void start()}>
            Try again
          </Button>
          <Button pill disabled={busy} onClick={() => void start(() => api.newProject(1080, 1920))}>
            New project
          </Button>
        </div>
        {projects.length > 0 && (
          <div className="flex flex-col gap-1">
            <h2 className="text-[12px] font-semibold text-muted">Open another project</h2>
            <div className="max-h-64 overflow-y-auto">
              {projects.map((p) => (
                <button
                  key={p.path}
                  type="button"
                  disabled={busy}
                  onClick={() => void start(() => api.openProject(p.path))}
                  className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left hover:bg-white/[.08] disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <span className="truncate text-[13px] text-fg">{p.name}</span>
                  <span className="tabular shrink-0 pl-2 text-[11px] text-muted">{formatDuration(p.durationUs)}</span>
                </button>
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

// The editor behind the home screen and the dialogs load once the home screen is on screen.
const Editor = lazy(() => import("./components/Editor"));
const Dialogs = lazy(() => import("./components/Dialogs"));
const Welcome = lazy(() => import("./components/welcome/Welcome"));
const IntroStart = lazy(() => import("./components/intro/IntroStart"));

/** True from the frame after the first one drawn with a project. */
function useDrawn(ready: boolean) {
  const [drawn, setDrawn] = useState(false);
  useEffect(() => {
    if (!ready) return;
    const frame = requestAnimationFrame(() => setTimeout(() => setDrawn(true)));
    return () => cancelAnimationFrame(frame);
  }, [ready]);
  return drawn;
}

export default function App() {
  const snap = useEditor((s) => s.snap);
  const view = useEditor((s) => s.view);
  const projectName = useEditor((s) => s.snap?.project.name ?? null);
  useEffect(() => titleWindow(view === "editor" ? projectName : null), [view, projectName]);
  const setupOpen = useSetup((s) => s.open);
  const introStart = useIntroStarts();
  const introRuns = useIntroRuns();
  const launcherOpen = useEditor((s) => s.launcherOpen);
  const welcomeOpen = useWelcome((s) => s.open);
  const dock = useDockLayout();
  const win = useWindowSize();
  // A column docked at either edge narrows the editor; sharing the inspector's column, the panel is the inspector's width.
  const side = dock.open && (dock.mode === "left" || dock.mode === "right");
  const column = side ? dock.width + MARGIN : 0;
  const tabs = useEditor((s) => (s.snap?.timelines.length ?? 1) > 1);
  const reels = useReels((s) => s.open);
  // The reels, in the timeline's place, need its usual height.
  const rows = useEditor((s) => (s.snap && !introRuns && !reels ? wholeTimelineHeight(s.snap.project, tabs, win.h <= SHORT_H) : undefined));
  const libraryOpen = useEditor((s) => s.libraryOpen);
  const transcript = useEditor((s) => s.panelTab === "transcript");
  const panes = paneLayout(usePanes(), win.w - column, win.h, !dock.placed, side, tabs, rows);
  useShortcuts();
  useBackendEvents();
  useUiContext();
  useEffect(listenAgentEvents, []);
  useEffect(listenRemote, []);
  useEffect(listenNearby, []);
  useEffect(listenNextMove, []);
  useEffect(listenPreviewWindow, []);
  const drawn = useDrawn(!!snap);

  if (!snap) return <BootScreen />;

  const home = view === "home";
  const bar = topBar(win.h);
  const small = win.h <= RAIL_WHOLE_H;
  // Where the toasts lie in the editor: over the library's pane, or with it folded over the timeline. In a small window they lie over the
  // preview's column instead of the timeline, and of the voiceover, the cover's frames, a reel's words and the transcript, which need all their room.
  const full = dock.libraryInline || transcript;
  const overPreview = small && !home && !introRuns && (dock.placed ? full : !libraryOpen);
  const overLibrary = !overPreview && (dock.placed || (small && libraryOpen && !transcript));
  const previewLeft = MARGIN + RAIL + GAP + (dock.placed ? panes.library + GAP : 0);
  const shared = dock.open && dock.mode === "inspector";
  const besidePreview = (side && dock.mode === "right" ? GAP : MARGIN) + (reels && !shared ? 0 : panes.inspector + GAP);
  const editorLeft = dock.open && dock.mode === "left" ? dock.width + MARGIN : 0;
  return (
    <>
      {drawn && (
        <Suspense>
          <Editor panes={panes} dock={dock} />
        </Suspense>
      )}
      {home && (
        <div className="fixed inset-0 z-[60]" inert={snap.recovery || setupOpen || launcherOpen || introStart || welcomeOpen}>
          <Home />
        </div>
      )}
      {drawn && (
        <Suspense>
          <Dialogs />
        </Suspense>
      )}
      {drawn && introStart && !snap.recovery && (
        <Suspense fallback={<div className="fixed inset-0 z-[65] bg-bg" />}>
          <IntroStart />
        </Suspense>
      )}
      {welcomeOpen && (
        <Suspense fallback={<div className="fixed inset-0 z-[110] bg-bg" />}>
          <Welcome />
        </Suspense>
      )}
      {/* On the home screen at the grid's left edge, clear of the sidebar; in the editor clear of the rail and of a panel docked left. */}
      <Toasts
        small={small}
        makesRoom={home || overLibrary}
        top={overPreview ? bar + 4 : undefined}
        bottom={home || !overLibrary ? 18 : panes.timeline + 18}
        left={home ? 268 : introRuns ? MARGIN + 12 : editorLeft + (overPreview ? previewLeft + 4 : !overLibrary ? MARGIN + HEADER_COL + 12 : dock.libraryInline ? 18 : MARGIN + RAIL + GAP + 12)}
        height={home ? win.h - bar : overLibrary || overPreview ? win.h - bar - GAP - MARGIN - panes.timeline : panes.timeline}
        room={overPreview ? win.w - column - previewLeft - besidePreview - 8 : home || !overLibrary ? undefined : panes.library + (dock.libraryInline ? RAIL + GAP : 0) - 24}
      />
      <DisabledHint />
      <Tooltip />
      {snap.recovery && <RecoveryDialog key={snap.sessionEpoch} />}
    </>
  );
}
