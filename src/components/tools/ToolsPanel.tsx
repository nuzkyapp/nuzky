import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AlertCircle, AlertTriangle, Check, Loader2, type LucideIcon } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { loadBeats, useBeats } from "../../lib/beats";
import { usePausesGone } from "../../lib/intro";
import { useReframe } from "../../lib/reframe";
import { useOnlineLook } from "../../lib/onlineSpeech";
import { useSpeechSetupMissing, useTranscriptView } from "../../lib/speech";
import { undoAction, useEditor } from "../../lib/store";
import { TOOLS, TOOL_STATE, musicOf, withPeriod, type ToolId, type ToolInputs, type ToolState } from "../../lib/tools";
import type { RecapInfo } from "../../lib/types";
import { useVisionModels } from "../../lib/visionModels";
import { useFindingZooms, useSuggestedZooms } from "../../lib/zooms";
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
  const speechMissingMb = useSpeechSetupMissing();
  const online = useOnlineLook();
  const found = useSuggestedZooms(view?.key);
  const findingZooms = useFindingZooms();
  const music = useMemo(() => musicOf(project), [project]);
  const plans = useBeats((s) => (music ? s.plans[music.clipId] : undefined));
  const beatError = useBeats((s) => (music ? s.errors[music.clipId] : undefined));
  const reframeJob = useReframe((s) => s.job);
  const done = useReframe((s) => s.done);
  const faceModels = useVisionModels("face");
  const recap = useRecapInfo();
  const clipId = music?.clipId;
  // The tempo shows without starting a search for it; Run then shows the song's Beats section, which finds it.
  useEffect(() => {
    if (clipId) void loadBeats(clipId, false);
  }, [clipId, revision]);
  return {
    project,
    pausesGone: usePausesGone(),
    jobs,
    view,
    viewError: error,
    speechMissingMb,
    online,
    zoomsFound: found?.length ?? null,
    findingZooms,
    beats: { plans, error: beatError },
    reframe: { job: reframeJob, done: done && undoAction(done.snap).valid?.() ? done.text : null },
    faceModels,
    recap,
  };
}

type Fit = "side" | "under" | "stacked";

const NEXT: Record<Fit, Record<string, string>> = {
  side: { name: "act", does: "act", state: "act", bar: "act" },
  under: { name: "act", does: "does", state: "state", bar: "." },
  stacked: { name: "name", does: "does", state: "state", bar: "bar" },
};

const areas = (fit: Fit, parts: string[]) =>
  [...parts, ...(fit === "stacked" ? ["."] : [])].map((part) => `"tile ${part} ${part === "." ? "act" : NEXT[fit][part]}"`).join(" ");

const natural = (el: HTMLElement | null) => {
  if (!el) return 0;
  const was = el.style.whiteSpace;
  el.style.whiteSpace = "nowrap";
  const width = Math.max(el.getBoundingClientRect().width, el.scrollWidth);
  el.style.whiteSpace = was;
  return width;
};

function useNeed(row: React.RefObject<HTMLLIElement | null>, content: string, onNeed: (fit: Fit) => void) {
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const el = row.current;
    if (!el) return;
    const seen = new ResizeObserver(() => setWidth(Math.round(el.clientWidth)));
    seen.observe(el);
    return () => seen.disconnect();
  }, [row]);
  useLayoutEffect(() => {
    const el = row.current;
    if (!el) return;
    const part = (name: string) => el.querySelector<HTMLElement>(`[data-fit=${name}]`);
    const action = part("act")?.getBoundingClientRect().width ?? 0;
    const text = el.clientWidth - 16 - 32 - 24 - action;
    const icon = part("state")?.parentElement?.previousElementSibling ? 18 : 0;
    const lines = Math.max(natural(part("does")), natural(part("state")) + icon, part("phase") ? natural(part("phase")) + natural(part("percent")) + 18 : 0);
    onNeed(Math.max(natural(part("name")), lines) <= text + 0.5 ? "side" : natural(part("name")) <= text + 0.5 ? "under" : "stacked");
  }, [row, width, content, onNeed]);
}

function ToolRow({
  id,
  icon: Icon,
  label,
  detail,
  state,
  need,
  list,
  onNeed,
}: {
  id: ToolId;
  icon: LucideIcon;
  label: string;
  detail: string;
  state: ToolState;
  need: Fit;
  list: Fit;
  onNeed: (fit: Fit) => void;
}) {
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
  const lock = useLockReason();
  const stop = job?.stop;
  useNeed(row, [label, detail, line?.text, job?.text, stop ? "Stop" : action?.label].join("|"), onNeed);
  const fit = need === "stacked" ? "stacked" : list;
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
      <Button variant="plain" pill className={ACTION} data-tool-action aria-label={action.name} title={action.title} disabled={!!action.why} disabledReason={action.why ? withPeriod(action.why) : undefined} onClick={action.run}>
        {action.label}
      </Button>
    )
  );
  return (
    <li
      ref={row}
      data-tool={id}
      className="grid grid-cols-[32px_minmax(0,1fr)_auto] gap-x-3 gap-y-0.5 rounded-[9px] px-2 py-[7px] transition-colors duration-[120ms] ease-out hover:bg-white/[.04]"
      style={{ gridTemplateAreas: areas(fit, ["name", "does", ...(job || line ? ["state"] : []), ...(job ? ["bar"] : [])]) }}
    >
      <span className="flex size-8 items-center justify-center rounded-lg bg-white/[.05] text-fg/[.94] [grid-area:tile] self-start" aria-hidden>
        <Icon size={16} />
      </span>
      <span className={`[grid-area:name] text-[13px] font-semibold text-fg ${fit === "under" ? "self-center" : ""}`}>
        <span data-fit="name">{label}</span>
      </span>
      <span className="[grid-area:does] text-[12px] leading-[1.4] text-muted">
        <span data-fit="does">{detail}</span>
      </span>
      {job ? (
        <>
          <span className="tabular flex min-w-0 items-center gap-1.5 pt-0.5 text-[12px] leading-[15px] font-medium text-secondary [grid-area:state]">
            <Loader2 size={12} className="shrink-0 animate-spin text-accent" aria-hidden />
            <span className="flex min-w-0">
              <span data-fit="phase" className="min-w-0 truncate">
                {job.progress > 0 ? job.text : `${job.text}…`}
              </span>
              {job.progress > 0 && (
                <span data-fit="percent" className="shrink-0 whitespace-pre">
                  {` · ${Math.round(job.progress * 100)}%`}
                </span>
              )}
            </span>
          </span>
          <ProgressBar value={job.progress} label={`${label}: ${job.text}`} className="mt-1 h-1! bg-white/[.09]! [grid-area:bar]" />
        </>
      ) : (
        line && (
          <span data-tool-state className={`flex min-w-0 items-start gap-1.5 pt-0.5 text-[12px] leading-[15px] font-medium [grid-area:state] ${line.tone === "muted" ? "text-tertiary" : "text-secondary"}`}>
            {LINE_ICON[line.tone] && <span className="flex h-[15px] items-center">{LINE_ICON[line.tone]}</span>}
            <span className="min-w-0">
              <span data-fit="state">{line.text}</span>
            </span>
          </span>
        )
      )}
      <span data-fit="act" className={`flex [grid-area:act] ${fit === "side" ? "self-start pt-[3px]" : fit === "under" ? "self-center" : "justify-self-end pt-1"}`}>
        <LockReason.Provider value={stop || action?.anytime ? null : lock}>{control}</LockReason.Provider>
      </span>
    </li>
  );
}

/** Tools: the one-click edits of the whole video, each with what it found or did and one button. */
export function ToolsPanel() {
  const inputs = useToolInputs();
  const [needs, setNeeds] = useState<Partial<Record<ToolId, Fit>>>({});
  const list: Fit = Object.values(needs).some((n) => n !== "side") ? "under" : "side";
  const report = useMemo(
    () => Object.fromEntries(TOOLS.map((t) => [t.id, (fit: Fit) => setNeeds((n) => (n[t.id] === fit ? n : { ...n, [t.id]: fit }))])) as Record<ToolId, (fit: Fit) => void>,
    [],
  );
  return (
    <AiLock>
      <div className="scroll-shown flex min-h-0 flex-1 flex-col overflow-y-scroll py-1 pl-2">
        <ul aria-label="Tools" className="flex flex-col gap-0.5">
          {TOOLS.map((t) => (
            <ToolRow key={t.id} id={t.id} icon={t.icon} label={t.label} detail={t.detail} state={TOOL_STATE[t.id](inputs)} need={needs[t.id] ?? "side"} list={list} onNeed={report[t.id]} />
          ))}
        </ul>
      </div>
    </AiLock>
  );
}
