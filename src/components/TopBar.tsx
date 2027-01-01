import { useEffect, useRef, useState, type ReactNode } from "react";
import { AlertCircle, ArrowUpFromLine, ChevronDown, Clapperboard, Eye, GalleryVerticalEnd, History, LayoutGrid, Loader2, Redo2, Settings, Smartphone, Sparkles, Undo2 } from "lucide-react";
import { useAgent } from "../lib/agent";
import { api, errorText } from "../lib/api";
import { togglePanel, useDock, useWindowSize } from "../lib/dock";
import { exportCover, openCover, useCover } from "../lib/cover";
import { chooseDeliverable, type Deliverable } from "../lib/deliverable";
import { offersReels, useReels } from "../lib/reels";
import { stopRecording, useScreen, watchScreenRecording } from "../lib/screen";
import { useStyle } from "../lib/style";
import { openTemplate, useTemplate } from "../lib/template";
import { formatLength, when } from "../lib/time";
import { editCopy, showHome } from "../lib/library";
import { editHere } from "../lib/nearby";
import { OWN_DOWNLOAD } from "../lib/ownVoice";
import { voiceShown } from "../lib/readAloud";
import { useVoiceover } from "../lib/voiceover";
import { exportBlocked, READ_ONLY, readOnlyWhy, openExport, openLibrary, projectDuration, restoreVersion, stopEnhancing, stopStabilizing, useLockWhy, useEditor, whenIdle } from "../lib/store";
import type { Asset, JobEvent, ProjectVersion } from "../lib/types";
import { Button, IconButton, Menu, ProgressBar, Segmented } from "./ui";
import { ExportCapsule, useExportCapsuleShown } from "./ExportCapsule";
import { ShareButton } from "./ShareDialog";
import { VideoTeamSwitcher } from "./TeamSwitcher";
import { AiRunCapsule } from "./AiRunCapsule";
import { UpdateButton } from "./Updates";
import { FeedbackButton } from "./Feedback";
import { QualityChip } from "./QualityChip";
import { useWindowButtons } from "../lib/window";
import { systemKey, useKeyLabels } from "../lib/keys";
import { openSettings } from "../lib/settings";
import { TOP_CAPSULE, TOP_ICON, topBar } from "../lib/layout";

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
  if (snap.elsewhere)
    return (
      <span className="flex shrink-0 items-center gap-2 whitespace-nowrap text-[12px] text-fg" role="status" title={readOnlyWhy(snap)}>
        <Smartphone size={13} className="text-accent" /> Editing on {snap.elsewhere}
        <Button pill className="h-6 px-2.5 text-[12px]" onClick={editHere}>
          Edit here
        </Button>
      </span>
    );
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
  const readOnly = useEditor((s) => (s.snap?.readOnly ? readOnlyWhy(s.snap) : null));
  const lockWhy = useLockWhy();
  const locked = !!lockWhy || !!readOnly;
  const [draft, setDraft] = useState<string | null>(null);

  if (draft === null)
    return (
      <button
        type="button"
        title={readOnly ?? lockWhy ?? "Rename project"}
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

/** Goes to the home screen; the project stays open behind it. */
function ProjectsButton() {
  return (
    <Button variant="bar" pill title="Go to all projects" onClick={showHome} className={`${TOP_CAPSULE} w-[98px] gap-[7px] px-0`}>
      <LayoutGrid size={15} /> Projects
    </Button>
  );
}

const UP_NEXT_SHOWN = 50;

const MODEL_STOP: Record<string, string> = {
  "speech-model": "Stop downloading the speech model",
  "vision-models": "Stop downloading the face and person models",
  "scene-model": "Stop downloading the scene model",
  "separation-model": "Stop downloading the voice separation model",
  "enhance-model": "Stop downloading the enhancing model",
  "object-model": "Stop downloading the object model",
  "voice-model": "Stop downloading the voice",
};

function stopTitle(job: JobEvent) {
  if (MODEL_STOP[job.kind]) return MODEL_STOP[job.kind];
  switch (job.kind) {
    case "agent":
      return `Stop ${job.label.toLowerCase()}. The AI sees that it was stopped.`;
    case "beats":
      return "Stop finding the beat. Nothing in the video changes.";
    case "zooms":
      return "Stop finding moments to zoom on. Nothing in the video changes.";
    case "stabilize":
      return "Stop measuring the camera's motion and turn Stabilization off for this video";
    case "own-voice":
      return "Stop making your voice. Nothing of the recording is kept.";
    case "dub":
      return "Stop dubbing. Speech that was already sent to ElevenLabs is charged.";
    case "speech":
      return "Stop reading aloud. Nothing in the video changes.";
    case "enhance":
      return "Stop enhancing and show the original; what is done is kept";
    case "object":
      return "Stop following the object; what is done is kept";
    case "proxy":
      return "Stop preparing the preview. It keeps playing the original file, which can stutter.";
    default:
      return `Stop ${job.label.toLowerCase()}`;
  }
}

function stopJob(job: JobEvent) {
  if (job.kind === "stabilize") stopStabilizing([job.id.slice("stabilize:".length)]);
  else if (job.kind === "enhance") stopEnhancing([job.id.slice("enhance:".length)]);
  else void api.cancelJob(job.id);
}

const SHOW_KINDS = new Set(["captions", "transcript", "cover", "style"]);
/** What the project needs as it is, so it would start again at once after a Stop. */
const UNSTOPPABLE = new Set(["audio", "matte", "eyes"]);

function showTitle(job: JobEvent) {
  if (job.kind === "cover") return "Show the cover";
  if (job.kind === "transcript") return "Show transcript";
  if (job.kind === "style")
    return useTemplate.getState().jobId === job.id ? "Show the video being measured" : "Show learning";
  return "Show captions";
}

function showJob(job: JobEvent) {
  if (job.kind === "cover") {
    useEditor.setState({ view: "editor" });
    if (!useCover.getState().open) openCover();
  } else if (job.kind === "style" && useTemplate.getState().jobId === job.id) {
    if (useTemplate.getState().mode === "project") openTemplate();
    else useStyle.setState({ learnOpen: true, learnTab: "liked" });
  } else if (job.kind === "style") {
    useStyle.setState(({ projectsLearning }) => ({
      learnOpen: true,
      learnTab: projectsLearning?.jobId === job.id ? projectsLearning.tab : "videos",
    }));
  } else {
    useEditor.setState({ view: "editor" });
    openLibrary(job.kind === "transcript" ? "transcript" : "captions");
  }
}

function jobProgress(job: JobEvent, jobs: Record<string, JobEvent>) {
  // Finding the beat waits while the song's sound is prepared by its own job; that is most of the wait.
  return job.kind === "beats" && job.progress === 0
    ? (jobs[job.id.replace("beats:", "audio:")]?.progress ?? 0) * 0.95
    : job.progress;
}

function JobRow({ job, jobs, onPress }: { job: JobEvent; jobs: Record<string, JobEvent>; onPress: () => void }) {
  const progress = jobProgress(job, jobs);
  const pct = progress > 0 ? `${Math.round(progress * 100)}%` : null;
  return (
    <div className="flex flex-col gap-1.5 px-4 py-2">
      <div className="flex min-h-6 items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="truncate text-[12px] font-medium text-fg" title={job.label}>
            {job.label}
          </span>
          {job.phase && job.phase !== job.label && (
            <span className="truncate text-[11px] text-muted" title={job.phase}>
              {job.phase}
            </span>
          )}
        </div>
        {pct && <span className="tabular shrink-0 text-[12px] text-muted">{pct}</span>}
        {!UNSTOPPABLE.has(job.kind) && <JobButton job={job} onPress={onPress} />}
      </div>
      <ProgressBar value={progress} label={job.label} className="h-1!" />
    </div>
  );
}

/** Show opens where the work has its own controls, Stop ends it. */
function JobButton({ job, onPress }: { job: JobEvent; onPress: () => void }) {
  const shows = SHOW_KINDS.has(job.kind);
  const title = shows ? showTitle(job) : stopTitle(job);
  return (
    <Button pill className="h-6 shrink-0 px-2.5 text-[12px]" aria-label={title} title={title} onClick={() => { onPress(); if (shows) showJob(job); else stopJob(job); }}>
      {shows ? "Show" : "Stop"}
    </Button>
  );
}

/** The videos whose preview copy waits for the one being made. Stop previews leaves every one of them without a copy. */
function UpNext({ videos, making, onPress }: { videos: Asset[]; making: JobEvent | undefined; onPress: () => void }) {
  const stopAll = () => {
    for (const video of videos) void api.cancelJob(`proxy:${video.path}`);
    if (making) void api.cancelJob(making.id);
    useEditor.setState({ proxyQueue: [] });
    onPress();
  };
  return (
    <section aria-label="Previews up next" className="mt-1 border-t border-white/[.07] pt-2 pb-2">
      <div className="flex min-h-6 items-center gap-2 px-4">
        <h3 className="min-w-0 flex-1 text-[12px] font-medium text-fg">
          Previews up next <span className="tabular font-normal text-muted">{videos.length}</span>
        </h3>
        <Button pill className="h-6 shrink-0 px-2.5 text-[12px]" title="Stop preparing previews until Nuzky restarts. These videos play from their original files, which can stutter." onClick={stopAll}>
          Stop previews
        </Button>
      </div>
      <ul className="mt-1 flex flex-col gap-0.5 px-4">
        {videos.slice(0, UP_NEXT_SHOWN).map((video) => (
          <li key={video.id} className="truncate text-[12px] leading-[17px] text-muted" title={video.name}>
            {video.name}
          </li>
        ))}
        {videos.length > UP_NEXT_SHOWN && <li className="tabular text-[12px] leading-[17px] text-muted">{videos.length - UP_NEXT_SHOWN} more</li>}
      </ul>
    </section>
  );
}

/**
 * Background work besides exports, which the export capsule shows. A model download shows first, with its Stop;
 * captions and transcripts open their tab; a preview proxy, measuring a camera's motion, enhancing a clip, following an
 * object and work an AI agent started can be stopped. The capsule opens a popover listing every running task and the
 * preview copies waiting their turn.
 */
export function JobIndicator() {
  const jobs = useEditor((s) => s.jobs);
  const queue = useEditor((s) => s.proxyQueue);
  const assets = useEditor((s) => s.snap?.project.assets);
  const narrow = useWindowSize().w < 1280;
  // The voiceover panel has the Stop of what it reads aloud and of the voice it downloads while it shows them.
  const reading = useVoiceover((s) => s.phase !== "closed" && s.mode === "read");
  const making = useVoiceover((s) => s.phase !== "closed" && s.mode === "own");
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const keyboard = useRef(true);
  const running = Object.values(jobs).filter((j) => j.status === "running" && j.kind !== "export" && j.kind !== "pauses" && !j.id.startsWith("cover-export:") && !(j.kind === "voice-model" && (j.id === OWN_DOWNLOAD ? making : voiceShown(j.id))) && !(j.kind === "own-voice" && making));
  const close = (back: boolean) => {
    setOpen(false);
    if (back) box.current?.querySelector<HTMLElement>("[data-job-capsule]")?.focus();
  };
  // A stopped task's row goes away with its button, so the focus stays in the list.
  const keepFocus = () => box.current?.querySelector<HTMLElement>("[role=dialog]")?.focus();
  const waiting = queue.flatMap((path) => (jobs[`proxy:${path}`] ? [] : (assets?.find((a) => a.path === path) ?? [])));
  // Between two preview copies, while Nuzky tries whether the next video needs one, nothing runs for a moment.
  const over = running.length === 0 && waiting.length === 0;
  useEffect(() => {
    if (over) setOpen(false);
  }, [over]);
  useEffect(() => {
    if (!open) return;
    if (keyboard.current) box.current?.querySelector<HTMLElement>("[role=dialog]")?.focus();
    keyboard.current = true;
    const outside = (e: Event) => !box.current?.contains(e.target as Node) && close(false);
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close(true);
    };
    window.addEventListener("pointerdown", outside);
    window.addEventListener("focusin", outside);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("focusin", outside);
      window.removeEventListener("keydown", key, true);
    };
  }, [open]);
  if (running.length === 0 && (!open || over)) return null;
  const j: JobEvent | undefined =
    // Its Stop is here (and in Get set up for the download it started); recognition has its own in its tab.
    running.find((x) => x.kind === "speech-model" || x.kind === "vision-models" || x.kind === "scene-model" || x.kind === "separation-model" || x.kind === "enhance-model" || x.kind === "object-model" || x.kind === "voice-model") ??
    running.find((x) => x.kind === "captions" || x.kind === "transcript") ??
    // Ahead of the audio prepared beside them, so their Stop is there.
    running.find((x) => x.kind === "proxy" || x.kind === "agent" || x.kind === "beats" || x.kind === "zooms" || x.kind === "stabilize" || x.kind === "enhance" || x.kind === "object") ??
    running[0];
  const progress = j ? jobProgress(j, jobs) : 0;
  const pct = progress > 0 ? `${Math.round(progress * 100)}%` : null;
  const status = j ? (j.phase ?? j.label) : "Preparing previews";
  // A reframe, a follow or a split of sound shows its progress and Stop on the preview, finding and making reels and reading text aloud beside their button.
  const onStage =
    !j || j.kind === "audio" || j.kind === "matte" || j.kind === "eyes" || j.kind === "reframe" || j.kind === "follow" || j.kind === "faces" || j.kind === "reels" || j.kind === "reels-find" || j.kind === "split-sound" || (j.kind === "speech" && reading);
  const body = (
    <>
      <Loader2 size={14} className="shrink-0 animate-spin text-accent" />
      <span className={narrow ? "sr-only" : "max-w-[220px] truncate"}>{status}</span>
      {pct && <span className="tabular text-muted">{pct}</span>}
      {running.length > 1 && <span className="text-muted">
          +{running.length - 1}
          <span className="sr-only"> more tasks</span>
        </span>}
    </>
  );
  const rank = (job: JobEvent) => (job.id === j?.id ? 0 : job.kind === "proxy" ? 1 : job.kind === "audio" ? 2 : 3);
  const ordered = [...running].sort((a, b) => rank(a) - rank(b));
  return (
    <div className="relative" ref={box}>
      <div className={`bar flex h-[34px] items-center rounded-full text-[12px] font-medium text-fg ${onStage ? "" : "gap-0.5 pr-1"}`}>
        <button
          type="button"
          data-job-capsule
          aria-haspopup="dialog"
          aria-expanded={open}
          title={`${status}. Show background tasks`}
          onClick={(ev) => {
            keyboard.current = ev.detail === 0;
            setOpen((shown) => !shown);
          }}
          className={`flex h-full items-center gap-1.5 rounded-full pl-3 transition-colors duration-[120ms] ease-out hover:bg-white/[.09] ${onStage ? "pr-3" : "pr-1"}`}
        >
          <span className="flex items-center gap-1.5" role="status">
            {body}
          </span>
          <ChevronDown size={12} className="shrink-0 text-muted" />
        </button>
        {!onStage && <JobButton job={j} onPress={() => SHOW_KINDS.has(j.kind) && close(false)} />}
      </div>
      {open && (
        <div
          data-exit
          role="dialog"
          aria-label="Background tasks"
          tabIndex={-1}
          onKeyDown={(ev) => ev.stopPropagation()}
          className="overlay overlay-solid menu-in outline-none absolute right-0 top-[42px] z-50 flex w-[22rem] max-w-[calc(100vw-1rem)] origin-top-right flex-col rounded-[14px] shadow-[inset_0_0_0_1px_rgb(255_255_255/.12),0_16px_40px_rgb(0_0_0/.6)]"
        >
          <div className="scroll-shown flex max-h-[min(24rem,calc(100vh-7rem))] flex-col overflow-y-auto py-1.5">
            {ordered.map((job) => (
              <JobRow key={job.id} job={job} jobs={jobs} onPress={() => (SHOW_KINDS.has(job.kind) ? close(false) : keepFocus())} />
            ))}
            {waiting.length > 0 && <UpNext videos={waiting} making={running.find((x) => x.kind === "proxy")} onPress={keepFocus} />}
          </div>
        </div>
      )}
    </div>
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
    <span className="bar flex h-[34px] items-center gap-1.5 rounded-full pl-3 pr-1 text-[12px] font-medium text-fg" role="status" data-screen-recording>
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

/** Opens and closes the AI panel; it stays open or closed across launches. White while closed, in `accent` while open, as wide either way. In a small window the reels leave room only for "AI". */
function AiToggle() {
  const { withKey } = useKeyLabels();
  const reels = useReels((s) => s.open);
  const short = useWindowSize().w < 1280 && reels;
  const open = useDock((s) => s.open);
  const working = useAgent((s) => s.status !== "idle");
  return (
    <Button
      variant={open ? "accent" : "plain"}
      pill
      data-ai-toggle
      aria-pressed={open}
      title={open ? withKey("Close AI", "aiPanel") : working ? `${withKey("Open AI", "aiPanel")}. It is still working.` : withKey("Open AI", "aiPanel")}
      onClick={togglePanel}
      className={`h-[34px] gap-[7px] px-0 font-semibold! ${short ? "w-16" : "w-[106px]"} ${open ? "" : "bg-fg! text-black! hover:bg-white!"}`}
    >
      {working && !open ? <Loader2 size={16} className="animate-spin" /> : <Sparkles size={16} className={open ? "text-accent-light" : ""} />}
      {short ? "AI" : "Ask AI"}
    </Button>
  );
}

function DeliverableSwitch() {
  const reels = useReels((s) => s.open);
  const offered = useEditor((s) => !!s.snap && offersReels(s.snap.project));
  const narrow = useWindowSize().w < 1280;
  if (!offered && !reels) return null;
  const option = (id: Deliverable, name: string, icon: ReactNode) => ({ id, name: narrow ? name : undefined, label: narrow ? icon : name });
  return (
    <Segmented
      variant="bar"
      label="Deliver"
      value={reels ? "reels" : "video"}
      onChange={chooseDeliverable}
      options={[option("video", "Video", <Clapperboard size={15} />), option("reels", "Reels", <GalleryVerticalEnd size={15} />)]}
    />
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
        className={TOP_ICON}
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
  const reels = useReels((s) => s.open) && !cover;
  const empty = !snap || projectDuration(snap.project) === 0;
  const exporting = useExportCapsuleShown();
  const comparing = useEditor((s) => s.comparing !== null);
  // The editor shows a version of the AI's or an agent's copy then, and Export would export the project.
  const exportWaits = useEditor(exportBlocked);
  const buttonsInBar = useWindowButtons((s) => s.inBar);
  const readOnly = !!snap?.readOnly;
  return (
    // The middle column centres the name on the window; the side columns are equal until one side needs more room, and
    // only then does the name move away from it. The height and the space at the start fit macOS's window buttons, which
    // `trafficLightPosition` in tauri.conf.json places.
    <header data-tauri-drag-region="deep" className="grid shrink-0 grid-cols-[1fr_minmax(0,auto)_1fr] items-center gap-x-5 px-2" style={{ height: topBar(useWindowSize().h) }}>
      <div data-arrives className={`flex items-center gap-1.5 ${buttonsInBar ? "pl-[84px]" : ""}`}>
        <ProjectsButton />
        <div className="flex items-center gap-1">
          <FeedbackButton />
          <ShareButton />
        </div>
        <UpdateButton />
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
            <>
              <VideoTeamSwitcher />
              <ProjectName />
            </>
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
      <div data-arrives className="flex items-center justify-end gap-2">
        {reels && <AiRunCapsule />}
        <RecordingIndicator />
        <JobIndicator />
        <div className="flex items-center">
          {(cover || reels) && (
            <>
              <IconButton round label={aiRun ? "Undo is available when the AI is done" : withKey("Undo", "undo")} disabled={!snap?.canUndo || !!aiRun} onClick={undo} className={TOP_ICON}>
                <Undo2 size={16} />
              </IconButton>
              <IconButton round label={aiRun ? "Redo is available when the AI is done" : withKey("Redo", "redo")} disabled={!snap?.canRedo || !!aiRun} onClick={redo} className={TOP_ICON}>
                <Redo2 size={16} />
              </IconButton>
            </>
          )}
          <VersionsButton />
          <IconButton round aria-haspopup="dialog" label={`Settings (${systemKey("Ctrl+,")})`} onClick={() => openSettings()} className={TOP_ICON}>
            <Settings size={16} />
          </IconButton>
        </div>
        {/* The quality the video exports at sits by Export; the cover and the reels export their own. */}
        {!cover && !reels && <QualityChip />}
        {!cover && !comparing && <DeliverableSwitch />}
        <AiToggle />
        {exporting ? (
          <ExportCapsule />
        ) : (
          <Button
            data-spot="export"
            variant="primary"
            pill
            disabled={empty || reels || !!exportWaits}
            disabledReason={exportWaits ?? (reels ? "Each reel exports on its own: open it from its card" : "Add a clip to the timeline to export")}
            aria-label={cover ? "Export cover" : "Export"}
            title={withKey(cover ? "Export cover" : "Export video", "export")}
            onClick={cover ? () => void exportCover() : openExport}
            className="h-[34px] w-[106px] gap-[7px] px-0"
          >
            <ArrowUpFromLine size={16} /> Export
          </Button>
        )}
      </div>
    </header>
  );
}
