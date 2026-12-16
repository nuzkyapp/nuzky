import { useEffect, useMemo, useRef, useState } from "react";
import { AlertCircle, AlertTriangle, Check, Loader2, Square, type LucideIcon } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { loadBeats, useBeats } from "../../lib/beats";
import { useReframe } from "../../lib/reframe";
import { useSpeech, useSpeechSetupMissing, useTranscriptView } from "../../lib/speech";
import { undoAction, useEditor } from "../../lib/store";
import { TOOLS, TOOL_STATE, musicOf, type ToolId, type ToolInputs, type ToolState } from "../../lib/tools";
import type { RecapInfo } from "../../lib/types";
import { useVisionModels } from "../../lib/visionModels";
import { useSuggestedZooms, useZooms } from "../../lib/zooms";
import { AiLock, Button, LockReason, ProgressBar, useLockReason } from "../ui";

const ACTION = "h-7 w-[76px] shrink-0 px-2 text-[12px]";
const LINE_ICON = { ok: <Check size={13} className="shrink-0 text-ok" aria-hidden />, warn: <AlertTriangle size={13} className="shrink-0 text-warn" aria-hidden />, danger: <AlertCircle size={13} className="shrink-0 text-danger" aria-hidden />, muted: null };

/** How the open project was cut since the import, for Recap; asked again a moment after each change. */
function useRecapInfo(): ToolInputs["recap"] {
  const revision = useEditor((s) => s.snap?.revision);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const [state, setState] = useState<{ epoch: string | undefined; info: RecapInfo | null; error: string | null } | null>(null);
  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => {
      api.recapInfo(null, epoch).then(
        (info) => live && setState({ epoch, info, error: null }),
        (e) => live && !errorText(e).startsWith("EPOCH_CHANGED") && setState({ epoch, info: null, error: plainError(errorText(e)) }),
      );
    }, 400);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [revision, epoch]);
  return state && state.epoch === epoch ? state : null;
}

/** What every tool reads, kept current while the panel shows. */
function useToolInputs(): ToolInputs {
  const project = useEditor((s) => s.snap!.project);
  const revision = useEditor((s) => s.snap!.revision);
  const jobs = useEditor((s) => s.jobs);
  const { view, error } = useTranscriptView();
  const pauseUs = useSpeech((s) => s.pauseUs);
  const speechMissingMb = useSpeechSetupMissing();
  const found = useSuggestedZooms(view?.key);
  const suggesting = useZooms((s) => s.pending === "suggesting");
  const music = useMemo(() => musicOf(project), [project]);
  const plans = useBeats((s) => (music ? s.plans[music.clipId] : undefined));
  const beatError = useBeats((s) => (music ? s.errors[music.clipId] : undefined));
  const reframeJob = useReframe((s) => s.job);
  const done = useReframe((s) => s.done);
  const faceModels = useVisionModels("reframe");
  const recap = useRecapInfo();
  const clipId = music?.clipId;
  // The tempo shows without starting a search for it; Run then shows the song's Beats section, which finds it.
  useEffect(() => {
    if (clipId) void loadBeats(clipId, false);
  }, [clipId, revision]);
  return {
    project,
    jobs,
    view,
    viewError: error,
    pauseUs,
    speechMissingMb,
    zoomsFound: found?.length ?? null,
    suggesting,
    beats: { plans, error: beatError },
    reframe: { job: reframeJob, done: done && undoAction(done.snap).valid?.() ? done.text : null },
    faceModels,
    recap,
  };
}

function ToolRow({ id, icon: Icon, label, detail, state }: { id: ToolId; icon: LucideIcon; label: string; detail: string; state: ToolState }) {
  const row = useRef<HTMLLIElement>(null);
  const stopped = useRef(false);
  const { line, job, action } = state;
  const working = !!job;
  // Stop went away with the work, so the keyboard goes to the button that took its place.
  useEffect(() => {
    if (working || !stopped.current) return;
    stopped.current = false;
    row.current?.querySelector<HTMLElement>("[data-tool-action]")?.focus();
  }, [working]);
  const percent = job && job.progress > 0 ? ` · ${Math.round(job.progress * 100)}%` : "";
  const lock = useLockReason();
  const stop = job?.stop;
  const control = stop ? (
    <Button
      variant="plain"
      className={ACTION}
      aria-label={stop.label}
      title={stop.label}
      onClick={() => {
        stopped.current = true;
        stop.run();
      }}
    >
      <Square size={10} fill="currentColor" aria-hidden /> Stop
    </Button>
  ) : (
    action && (
      <Button variant="plain" className={ACTION} data-tool-action aria-label={action.name} title={action.title} disabled={!!action.why} disabledReason={action.why ?? undefined} onClick={action.run}>
        {action.label}
      </Button>
    )
  );
  return (
    <li ref={row} data-tool={id} className="grid grid-cols-[32px_minmax(0,1fr)_auto] gap-x-2.5 rounded-[10px] px-2.5 py-2.5 transition-colors duration-[120ms] ease-out hover:bg-white/[.035]">
      <span className="row-span-3 flex size-8 items-center justify-center rounded-lg bg-white/[.06] text-fg/85" aria-hidden>
        <Icon size={16} />
      </span>
      {/* The name shares its line with the button; what the tool does and its state then take the whole width. */}
      <span className="self-center text-[13px] leading-[17px] font-medium text-fg">{label}</span>
      {/* Stop and an action that only opens a place change nothing in the video, so they work while the AI edits. */}
      <span className="col-start-3 row-start-1 self-center">
        <LockReason.Provider value={stop || action?.anytime ? null : lock}>{control}</LockReason.Provider>
      </span>
      <span className="col-span-2 col-start-2 text-[12px] leading-[17px] text-muted">{detail}</span>
      {job ? (
        <div className="col-span-2 col-start-2 mt-1.5 flex flex-col gap-1.5">
          <span className="tabular flex min-w-0 items-center gap-1.5 text-[12px] leading-[17px] text-fg">
            <Loader2 size={13} className="shrink-0 animate-spin text-accent" aria-hidden />
            <span className="truncate">
              {job.text}
              {percent || "…"}
            </span>
          </span>
          <ProgressBar value={job.progress} label={`${label}: ${job.text}`} />
        </div>
      ) : (
        line && (
          <span data-tool-state className="col-span-2 col-start-2 mt-1 flex min-w-0 items-start gap-1.5 text-[12px] leading-[17px] text-muted">
            {LINE_ICON[line.tone] && <span className="flex h-[17px] items-center">{LINE_ICON[line.tone]}</span>}
            <span className="line-clamp-2 min-w-0">{line.text}</span>
          </span>
        )
      )}
    </li>
  );
}

/**
 * Tools: the one-click edits of the whole video, each with what it found or did and one button. The library's slot or
 * the panel over the preview shows it; `titled` gives it its own heading where the place has none.
 */
export function ToolsPanel({ titled = false }: { titled?: boolean }) {
  const inputs = useToolInputs();
  return (
    <AiLock>
      <div className="scroll-shown flex min-h-0 flex-1 flex-col overflow-y-auto p-1.5">
        {titled && <h2 className="px-2.5 pt-2 pb-1.5 text-[15px] font-semibold text-fg">Tools</h2>}
        <ul aria-label="Tools" className="flex flex-col gap-0.5">
          {TOOLS.map((t) => (
            <ToolRow key={t.id} id={t.id} icon={t.icon} label={t.label} detail={t.detail} state={TOOL_STATE[t.id](inputs)} />
          ))}
        </ul>
      </div>
    </AiLock>
  );
}
