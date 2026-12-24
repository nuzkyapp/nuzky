import { useEffect, useState } from "react";
import { AlertCircle, ChevronLeft, Download, Eye, FolderOpen, History, Loader2, Puzzle, Redo2, Settings, Sparkles, Undo2 } from "lucide-react";
import { useAgent } from "../lib/agent";
import { api, errorText } from "../lib/api";
import { togglePanel, useDock, useWindowSize } from "../lib/dock";
import { closeCover, exportCover, openCover, useCover } from "../lib/cover";
import { useReels } from "../lib/reels";
import { stopRecording, useScreen, watchScreenRecording } from "../lib/screen";
import { useStyle } from "../lib/style";
import { openTemplate, useTemplate } from "../lib/template";
import { formatLength, when } from "../lib/time";
import { editCopy } from "../lib/library";
import { OWN_DOWNLOAD } from "../lib/ownVoice";
import { voiceShown } from "../lib/readAloud";
import { useVoiceover } from "../lib/voiceover";
import { AI_EDITING, PLUGIN_RUN, READ_ONLY, openExport, projectDuration, restoreVersion, stopAiRun, stopEnhancing, stopStabilizing, useAiLocked, useEditor, whenIdle } from "../lib/store";
import type { ProjectVersion } from "../lib/types";
import { Button, IconButton, Menu, ProgressBar } from "./ui";
import { ShareButton } from "./ShareDialog";
import { UpdateButton } from "./Updates";
import { FeedbackButton } from "./Feedback";
import { QualityChip } from "./QualityChip";
import { useWindowButtons } from "../lib/window";
import { systemKey, useKeyLabels } from "../lib/keys";
import { openSettings } from "../lib/settings";

function SaveStatus() {
  const saveState = useEditor((s) => s.saveState);
  if (saveState === "error")
    return (
      <span className="flex shrink-0 items-center gap-1 text-[12px] text-danger" role="status">
        <AlertCircle size={13} /> Not saved, trying again
      </span>
    );
  if (saveState === "saving")
    return (
      <span className="flex shrink-0 items-center gap-1 text-[12px] text-muted" role="status">
        <Loader2 size={12} className="animate-spin" /> Saving…
      </span>
    );
  return (
    <span className="flex shrink-0 items-center gap-1.5 text-[12px] text-muted" role="status">
      <span aria-hidden className="h-1.5 w-1.5 rounded-full bg-ok" /> Saved
    </span>
  );
}

/** A project a newer Nuzky saved, open to look at: it saves nothing, and a copy is the way to edit it. */
function ReadOnlyStatus() {
  const snap = useEditor((s) => s.snap);
  if (!snap) return null;
  return (
    <span className="flex shrink-0 items-center gap-2 whitespace-nowrap text-[12px] text-muted" role="status" title={READ_ONLY}>
      <Eye size={13} /> Read-only
      <Button pill className="h-6 px-2.5 text-[12px]" onClick={() => void editCopy(snap.path, snap.project.name)}>
        Edit a copy
      </Button>
    </span>
  );
}

function ProjectName() {
  const name = useEditor((s) => s.snap?.project.name ?? "");
  const edit = useEditor((s) => s.edit);
  const readOnly = useEditor((s) => !!s.snap?.readOnly);
  const locked = useAiLocked() || readOnly;
  const [draft, setDraft] = useState<string | null>(null);

  if (draft === null)
    return (
      <button
        type="button"
        title={readOnly ? READ_ONLY : locked ? AI_EDITING : "Rename project"}
        aria-disabled={locked || undefined}
        onClick={locked ? undefined : () => setDraft(name)}
        className="max-w-[260px] truncate rounded-md px-1.5 py-0.5 text-[13px] font-semibold text-fg hover:bg-white/[.08] aria-disabled:cursor-not-allowed aria-disabled:hover:bg-transparent"
      >
        {name}
      </button>
    );
  const commit = () => {
    if (draft.trim() && draft !== name) edit({ type: "renameProject", name: draft });
    setDraft(null);
  };
  return (
    <input
      autoFocus
      aria-label="Project name"
      value={draft}
      onFocus={(e) => e.currentTarget.select()}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit();
        if (e.key === "Escape") setDraft(null);
      }}
      className="h-7 w-[260px] rounded-md border border-accent bg-white/[.06] px-1.5 text-center text-[13px] font-semibold text-fg"
    />
  );
}

/** Opens the launcher: recent projects, new ones and search. */
function ProjectsButton() {
  const { withKey } = useKeyLabels();
  const open = useEditor((s) => s.launcherOpen);
  return (
    <Button variant="bar" pill aria-haspopup="dialog" aria-expanded={open} title={withKey("Projects", "projects")} onClick={() => useEditor.setState({ launcherOpen: !open })} className={open ? "bg-white/[.13]" : ""}>
      <FolderOpen size={15} /> Projects
    </Button>
  );
}

/** Background work. A model download shows first, with its Stop; export reopens its dialog; captions and transcripts open their tab; a preview proxy, measuring a camera's motion, enhancing a clip, following an object and work an AI agent started can be stopped. */
export function JobIndicator() {
  const jobs = useEditor((s) => s.jobs);
  // The voiceover panel has the Stop of what it reads aloud and of the voice it downloads while it shows them.
  const reading = useVoiceover((s) => s.phase !== "closed" && s.mode === "read");
  const making = useVoiceover((s) => s.phase !== "closed" && s.mode === "own");
  const running = Object.values(jobs).filter((j) => j.status === "running" && !(j.kind === "voice-model" && (j.id === OWN_DOWNLOAD ? making : voiceShown(j.id))) && !(j.kind === "own-voice" && making));
  if (running.length === 0) return null;
  const j =
    // Its Stop is here (and in Get set up for the download it started); an export and recognition have theirs in their dialog and tab.
    running.find((x) => x.kind === "speech-model" || x.kind === "vision-models" || x.kind === "scene-model" || x.kind === "separation-model" || x.kind === "enhance-model" || x.kind === "object-model" || x.kind === "voice-model") ??
    running.find((x) => x.kind === "export") ??
    running.find((x) => x.kind === "captions" || x.kind === "transcript") ??
    // Ahead of the audio prepared beside them, so their Stop is there.
    running.find((x) => x.kind === "proxy" || x.kind === "agent" || x.kind === "beats" || x.kind === "stabilize" || x.kind === "enhance" || x.kind === "object") ??
    running[0];
  // Finding the beat waits while the song's sound is prepared by its own job; that is most of the wait.
  const progress = j.kind === "beats" && j.progress === 0 ? (jobs[j.id.replace("beats:", "audio:")]?.progress ?? 0) * 0.95 : j.progress;
  const pct = progress > 0 ? `${Math.round(progress * 100)}%` : null;
  const body = (
    <>
      <Loader2 size={14} className="shrink-0 animate-spin text-accent" />
      <span className="max-w-[220px] truncate">{j.kind === "export" ? "Exporting" : (j.phase ?? j.label)}</span>
      {pct && <span className="tabular text-muted">{pct}</span>}
      {j.kind === "export" && <ProgressBar value={j.progress} label={j.label} className="w-16" />}
      {running.length > 1 && <span className="text-muted">+{running.length - 1}</span>}
    </>
  );
  // A reframe, a follow or a split of sound shows its progress and Stop on the preview, making reels and reading text aloud beside their button.
  if (j.kind === "audio" || j.kind === "matte" || j.kind === "eyes" || j.kind === "reframe" || j.kind === "follow" || j.kind === "faces" || j.kind === "reels" || j.kind === "split-sound" || (j.kind === "speech" && reading))
    return (
      <span className="bar flex h-8 items-center gap-1.5 rounded-full px-3 text-[12px] font-medium text-fg" role="status">
        {body}
      </span>
    );
  if (j.kind === "proxy" || j.kind === "agent" || j.kind === "beats" || j.kind === "stabilize" || j.kind === "enhance" || j.kind === "object" || j.kind === "speech" || j.kind === "own-voice")
    return (
      <span className="bar flex h-8 items-center gap-1.5 rounded-full pl-3 pr-1 text-[12px] font-medium text-fg" role="status">
        {body}
        <Button
          pill
          className="h-6 shrink-0 px-2.5 text-[12px]"
          title={
            j.kind === "agent"
              ? `Stop ${j.label.toLowerCase()}. The AI sees that it was stopped.`
              : j.kind === "beats"
                ? "Stop finding the beat. Nothing in the video changes."
                : j.kind === "stabilize"
                  ? "Stop measuring the camera's motion and turn Stabilization off for this video"
                  : j.kind === "own-voice"
                    ? "Stop making your voice. Nothing of the recording is kept."
                  : j.kind === "speech"
                    ? "Stop reading aloud. Nothing in the video changes."
                    : j.kind === "enhance"
                      ? "Stop enhancing and show the original; what is done is kept"
                      : j.kind === "object"
                        ? "Stop following the object; what is done is kept"
                        : "Stop preparing the preview. It keeps playing the original file, which can stutter."
          }
          onClick={() => (j.kind === "stabilize" ? stopStabilizing([j.id.slice("stabilize:".length)]) : j.kind === "enhance" ? stopEnhancing([j.id.slice("enhance:".length)]) : void api.cancelJob(j.id))}
        >
          Stop
        </Button>
      </span>
    );
  if (j.kind === "speech-model" || j.kind === "vision-models" || j.kind === "scene-model" || j.kind === "separation-model" || j.kind === "enhance-model" || j.kind === "object-model" || j.kind === "voice-model") {
    const stop = { "speech-model": "Stop downloading the speech model", "vision-models": "Stop downloading the face and person models", "scene-model": "Stop downloading the scene model", "separation-model": "Stop downloading the voice separation model", "enhance-model": "Stop downloading the enhancing model", "object-model": "Stop downloading the object model", "voice-model": "Stop downloading the voice" }[j.kind];
    return (
      <span className="bar flex h-8 items-center gap-1.5 rounded-full pl-3 pr-1 text-[12px] font-medium text-fg" role="status">
        {body}
        <Button pill className="h-6 shrink-0 px-2.5 text-[12px]" aria-label={stop} title={stop} onClick={() => void api.cancelJob(j.id)}>
          Stop
        </Button>
      </span>
    );
  }
  // A cover export reopens the Export dialog; picking frames and masks open the cover editor.
  const coverExport = j.id.startsWith("cover-export:");
  const cover = j.kind === "cover" && !coverExport;
  return (
    <button
      type="button"
      title={j.kind === "export" || coverExport ? "Show export progress" : cover ? "Show the cover" : j.kind === "transcript" ? "Show transcript" : j.kind === "style" ? (useTemplate.getState().jobId === j.id ? "Show the video being measured" : "Show learning") : "Show captions"}
      onClick={() =>
        j.kind === "export" || coverExport
          ? useEditor.setState({ view: "editor", exportOpen: true })
          : cover
            ? (useEditor.setState({ view: "editor" }), useCover.getState().open || openCover())
            : j.kind === "style" && useTemplate.getState().jobId === j.id
              ? useTemplate.getState().mode === "project"
                ? openTemplate()
                : useStyle.setState({ learnOpen: true, learnTab: "liked" })
              : j.kind === "style"
                ? useStyle.setState(({ projectsLearning }) => ({ learnOpen: true, learnTab: projectsLearning?.jobId === j.id ? projectsLearning.tab : "videos" }))
              : useEditor.setState({ view: "editor", panelTab: j.kind === "transcript" ? "transcript" : "captions" })
      }
      className="bar flex h-8 items-center rounded-full px-3 text-[12px] font-medium text-fg transition-colors duration-[120ms] hover:bg-white/[.13]"
    >
      <span className="flex items-center gap-1.5" role="status">
        {body}
      </span>
    </button>
  );
}

/**
 * The screen recording running: how long, Stop that adds it to Media and Discard. It is the one place to end it, and
 * stays here while the user works in other apps.
 */
function RecordingIndicator() {
  const recording = useScreen((s) => s.recording);
  const stopping = useScreen((s) => s.stopping);
  const [now, setNow] = useState(Date.now());
  useEffect(watchScreenRecording, []);
  useEffect(() => {
    if (!recording || recording.ended) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [recording]);
  if (!recording) return null;
  const what = recording.window ? recording.window.app : "screen";
  return (
    <span className="bar flex h-8 items-center gap-1.5 rounded-full pl-3 pr-1 text-[12px] font-medium text-fg" role="status" data-screen-recording>
      {!recording.ended && <span aria-hidden className="h-2 w-2 shrink-0 animate-pulse rounded-full bg-danger" />}
      <span className="max-w-[160px] truncate">{recording.ended ? "Recording not added" : `Recording ${what}`}</span>
      {!recording.ended && <span className="tabular text-muted">{formatLength(Math.max(0, now - recording.startedMs) * 1000)}</span>}
      <Button pill className="h-6 shrink-0 px-2.5 text-[12px]" disabled={stopping} title={recording.ended ? "Add the recording to Media" : "Stop recording and add it to Media"} onClick={() => void stopRecording(true)}>
        {recording.ended ? "Add" : "Stop"}
      </Button>
      {/* Not locked by the AI lock, so a recording can always be thrown away. */}
      <button
        type="button"
        title={recording.ended ? "Delete the recording" : "Stop recording and delete it"}
        aria-disabled={stopping || undefined}
        onClick={() => void stopRecording(false)}
        className="h-6 shrink-0 rounded-full px-2.5 text-[12px] text-muted transition-colors duration-[120ms] ease-out hover:bg-white/[.09] hover:text-fg aria-disabled:opacity-40"
      >
        Discard
      </button>
    </span>
  );
}

/** Opens and closes the AI panel; it stays open or closed across launches. */
function AiToggle() {
  const { withKey } = useKeyLabels();
  const open = useDock((s) => s.open);
  const working = useAgent((s) => s.status !== "idle");
  return (
    <Button
      variant="bar"
      pill
      data-ai-toggle
      aria-pressed={open}
      title={open ? withKey("Close AI", "aiPanel") : working ? `${withKey("Open AI", "aiPanel")}. It is still working.` : withKey("Open AI", "aiPanel")}
      onClick={togglePanel}
      className={open ? "bg-white/[.15]" : ""}
    >
      {working && !open ? <Loader2 size={15} className="animate-spin text-accent" /> : <Sparkles size={15} className={open ? "text-accent" : ""} />} AI
    </Button>
  );
}

/** While an agent edits, what it is doing and a way to take over. */
export function AiRunBar() {
  const label = useEditor((s) => (s.lockShown ? s.aiRun : null));
  const compact = useWindowSize().w < 1280;
  if (!label) return null;
  const plugin = label.startsWith(PLUGIN_RUN) ? label.slice(PLUGIN_RUN.length) : null;
  return (
    <div data-tour="run-bar" className="bar flex h-8 min-w-0 max-w-[420px] items-center gap-2 rounded-full pl-3 pr-1 text-[12px] font-medium text-fg" role="status">
      {plugin ? <Puzzle size={14} className="shrink-0 text-accent" /> : <Sparkles size={14} className="shrink-0 text-accent" />}
      <span className={`truncate ${compact ? "max-w-[140px]" : ""}`}>
        {plugin ? (
          <>
            {plugin} <span className="font-normal text-muted">is running</span>
          </>
        ) : (
          <>
            AI is editing <span className="font-normal text-muted">· {label}</span>
          </>
        )}
      </span>
      <Button
        pill
        className="h-6 shrink-0 px-2.5 text-[12px]"
        title="Stop the AI, keep what it did so far, and edit yourself"
        // The backend stops the AI panel's agent too, so it does not go on editing.
        onClick={() => void stopAiRun().then(() => useEditor.setState({ view: "editor", launcherOpen: false }))}
      >
        Stop and edit
      </Button>
    </div>
  );
}

/** Versions listed in the menu, so it fits the smallest window. */
const VERSIONS_SHOWN = 20;

/** The kept versions of the project, newest first; choosing one restores it as one undo step. */
function VersionsButton() {
  const aiRun = useEditor((s) => s.aiRun);
  const [menu, setMenu] = useState<{ versions: ProjectVersion[]; at: { x: number; y: number; align: "end" }; keyboard: boolean; back: HTMLElement } | null>(null);
  return (
    <>
      <IconButton
        round
        aria-haspopup="menu"
        aria-expanded={!!menu}
        data-versions
        label={aiRun ? "Versions are available when the AI is done" : "Versions"}
        disabled={!!aiRun}
        onClick={async (e) => {
          const back = e.currentTarget;
          const keyboard = e.detail === 0;
          try {
            // The list then holds the edits made just before.
            await whenIdle();
            const versions = await api.listVersions(VERSIONS_SHOWN);
            const r = back.getBoundingClientRect();
            setMenu({ versions, at: { x: r.right, y: r.bottom + 6, align: "end" }, keyboard, back });
          } catch (error) {
            useEditor.getState().toast({ kind: "error", text: errorText(error) });
          }
        }}
      >
        <History size={16} />
      </IconButton>
      {menu && (
        <Menu
          label="Versions"
          minWidth={280}
          at={menu.at}
          keyboard={menu.keyboard}
          items={menu.versions.map((version) => ({
            label: version.label,
            icon: version.runId ? <Sparkles size={14} /> : undefined,
            shortcut: when(version.atMs),
            checked: version.current,
            run: version.current ? undefined : () => void restoreVersion(version),
          }))}
          onClose={(chose) => {
            const back = menu.back;
            setMenu(null);
            if (!chose) back.focus();
          }}
        />
      )}
    </>
  );
}

export function TopBar() {
  const { withKey } = useKeyLabels();
  const snap = useEditor((s) => s.snap);
  const { undo, redo } = useEditor.getState();
  const aiRun = useEditor((s) => s.aiRun);
  const cover = useCover((s) => !!s.open);
  const empty = !snap || projectDuration(snap.project) === 0;
  // Choosing reels makes them, each a project to export on its own; the long video is not exported there.
  const reels = useReels((s) => s.open);
  // The preview shows a version of the AI's then, and Export would export the project.
  const comparing = useEditor((s) => s.comparing !== null);
  const buttonsInBar = useWindowButtons((s) => s.inBar);
  const readOnly = !!snap?.readOnly;
  return (
    // The middle column centres the name on the window; the side columns are equal until one side needs more room, and
    // only then does the name move away from it.
    <header data-tauri-drag-region="deep" className="grid h-12 shrink-0 grid-cols-[1fr_minmax(0,auto)_1fr] items-center gap-x-5 px-1.5">
      <div className={`flex items-center gap-2 ${buttonsInBar ? "pl-[86px]" : ""}`}>
        {/* The cover editor takes over the panes, so its way back is where the eye starts. */}
        {cover ? (
          <Button variant="bar" pill title="Back to the video (Esc)" onClick={closeCover}>
            <ChevronLeft size={15} /> Back to video
          </Button>
        ) : (
          <>
            <ProjectsButton />
            <div className="bar flex items-center rounded-full">
              <FeedbackButton />
              <ShareButton />
            </div>
            <UpdateButton />
          </>
        )}
      </div>
      {/* The save state hangs off the name's right edge, so "Saving…" and "Saved" never move the name; the room kept
          for it is as wide as Saved, so the name and Saved together sit in the middle. */}
      <div className="flex min-w-0 justify-center">
        <div className="flex min-w-0 items-center gap-2">
          {cover ? (
            <span className="flex min-w-0 items-center gap-1.5 text-[13px]">
              <span className="shrink-0 font-semibold text-fg">Cover</span>
              <span className="truncate text-muted">· {snap?.project.name}</span>
            </span>
          ) : (
            <ProjectName />
          )}
          {readOnly ? (
            <ReadOnlyStatus />
          ) : (
            <div className="relative shrink-0">
              <span aria-hidden className="invisible flex items-center gap-1.5 text-[12px]">
                <span className="h-1.5 w-1.5" /> Saved
              </span>
              <div className="absolute inset-y-0 left-0 flex items-center whitespace-nowrap">
                <SaveStatus />
              </div>
            </div>
          )}
        </div>
      </div>
      <div className="flex items-center justify-end gap-2">
        <AiRunBar />
        <RecordingIndicator />
        <JobIndicator />
        <AiToggle />
        <div className="bar flex items-center rounded-full">
          {/* Undo and Redo lead the timeline's toolbar; the cover editor and the reels list have none. */}
          {(cover || reels) && (
            <>
              <IconButton round label={aiRun ? "Undo is available when the AI is done" : withKey("Undo", "undo")} disabled={!snap?.canUndo || !!aiRun} onClick={undo}>
                <Undo2 size={16} />
              </IconButton>
              <IconButton round label={aiRun ? "Redo is available when the AI is done" : withKey("Redo", "redo")} disabled={!snap?.canRedo || !!aiRun} onClick={redo}>
                <Redo2 size={16} />
              </IconButton>
            </>
          )}
          <VersionsButton />
          <IconButton round aria-haspopup="dialog" label={`Settings (${systemKey("Ctrl+,")})`} onClick={() => openSettings()}>
            <Settings size={16} />
          </IconButton>
        </div>
        {/* The quality the video exports at sits just before Export; the cover and the reels export their own. */}
        {!cover && !reels && !comparing && <QualityChip />}
        {!reels && !comparing && (
          <Button
            data-tour="export"
            variant="primary"
            pill
            disabled={empty}
            disabledReason="Add a clip to the timeline to export"
            title={withKey(cover ? "Export cover" : "Export video", "export")}
            onClick={cover ? () => void exportCover() : openExport}
          >
            <Download size={15} /> {cover ? "Export cover" : "Export"}
          </Button>
        )}
      </div>
    </header>
  );
}
