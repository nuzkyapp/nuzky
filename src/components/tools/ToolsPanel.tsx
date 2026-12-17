import { useEffect, useMemo, useRef, useState } from "react";
import { AlertCircle, AlertTriangle, Check, Loader2, type LucideIcon } from "lucide-react";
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

const ACTION = "h-[26px] shrink-0 bg-white/[.08]! px-[11px]! text-[12px] font-semibold text-white hover:bg-white/[.13]! aria-disabled:hover:bg-white/[.08]!";
const LINE_ICON = { ok: <Check size={12} className="shrink-0 text-ok" aria-hidden />, warn: <AlertTriangle size={12} className="shrink-0 text-warn" aria-hidden />, danger: <AlertCircle size={12} className="shrink-0 text-danger" aria-hidden />, muted: null };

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
      pill
      className={ACTION}
      aria-label={stop.label}
      title={stop.label}
      onClick={() => {
        stopped.current = true;
        stop.run();
      }}
    >
      Stop
    </Button>
  ) : (
    action && (
      <Button variant="plain" pill className={ACTION} data-tool-action aria-label={action.name} title={action.title} disabled={!!action.why} disabledReason={action.why ?? undefined} onClick={action.run}>
        {action.label}
      </Button>
    )
  );
  return (
    <li ref={row} data-tool={id} className="flex gap-3 rounded-[9px] px-2 py-[7px] transition-colors duration-[120ms] ease-out hover:bg-white/[.04]">
      <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-white/[.05] text-fg/[.94]" aria-hidden>
        <Icon size={16} />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-[13px] font-semibold text-fg">{label}</span>
        <span className="text-[12px] leading-[1.4] text-muted">{detail}</span>
        {job ? (
          <>
            <span className="tabular flex min-w-0 items-center gap-1.5 pt-0.5 text-[12px] leading-[15px] font-medium text-secondary">
              <Loader2 size={12} className="shrink-0 animate-spin text-accent" aria-hidden />
              <span className="truncate">
                {job.text}
                {percent || "…"}
              </span>
            </span>
            <ProgressBar value={job.progress} label={`${label}: ${job.text}`} className="mt-1 h-1! bg-white/[.09]!" />
          </>
        ) : (
          line && (
            <span data-tool-state className={`flex min-w-0 items-start gap-1.5 pt-0.5 text-[12px] leading-[15px] font-medium ${line.tone === "muted" ? "text-tertiary" : "text-secondary"}`}>
              {LINE_ICON[line.tone] && <span className="flex h-[15px] items-center">{LINE_ICON[line.tone]}</span>}
              <span className="line-clamp-2 min-w-0">{line.text}</span>
            </span>
          )
        )}
      </div>
      {/* Stop and an action that only opens a place change nothing in the video, so they work while the AI edits. */}
      <span className="shrink-0 pt-[3px]">
        <LockReason.Provider value={stop || action?.anytime ? null : lock}>{control}</LockReason.Provider>
      </span>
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
      <div className="scroll-shown flex min-h-0 flex-1 flex-col overflow-y-auto px-2 py-1">
        {titled && <h2 className="px-2 pt-2.5 pb-1.5 text-[15px] font-semibold text-fg">Tools</h2>}
        <ul aria-label="Tools" className="flex flex-col gap-0.5">
          {TOOLS.map((t) => (
            <ToolRow key={t.id} id={t.id} icon={t.icon} label={t.label} detail={t.detail} state={TOOL_STATE[t.id](inputs)} />
          ))}
        </ul>
      </div>
    </AiLock>
  );
}
