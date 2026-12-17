import { useEffect, useRef, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { CheckCircle2, Film, FolderOpen, Loader2, Play } from "lucide-react";
import { api, errorText, plainError } from "../lib/api";
import { loadPoster, refreshLibrary, useLibrary } from "../lib/library";
import { exportEta, runningExports, useEditor, type ExportStarted } from "../lib/store";
import { formatTime, when } from "../lib/time";
import { useWindowSize } from "../lib/dock";
import { folderLabel } from "../lib/exportFolder";
import type { JobEvent } from "../lib/types";
import { formatBytes } from "./ExportDialog";
import { Button, ProgressBar } from "./ui";

const seen = new Map<string, number>();

const fileOf = (path: string) => path.split(/[\\/]/).pop() || path;
const folderOf = (path: string) => path.replace(/[\\/][^\\/]*$/, "");

function startedOf(job: JobEvent, started: ExportStarted | undefined): ExportStarted {
  if (started) return started;
  if (!seen.has(job.id)) seen.set(job.id, Date.now());
  const name = job.output ? fileOf(job.output) : job.label.replace(/^Exporting /, "");
  return { projectPath: null, path: job.output ?? "", name, folder: job.output ? folderOf(job.output) : "", w: 0, h: 0, fps: 0, durationUs: 0, startedAtMs: seen.get(job.id)! };
}

function facts(e: ExportStarted) {
  const picture = e.w > 0 ? (e.fps > 0 ? [`${Math.min(e.w, e.h)}p`, `${e.fps} fps`] : [`${e.w} × ${e.h}`]) : [e.name.split(".").pop()?.toUpperCase() ?? ""];
  return [...picture, e.folder && folderLabel(e.folder).name].filter(Boolean).join(" · ");
}

function ago(ms: number, now: number) {
  const minutes = Math.floor((now - ms) / 60_000);
  return minutes < 1 ? "just now" : minutes < 60 ? `${minutes} min ago` : when(ms);
}

function Thumb({ projectPath }: { projectPath: string | null }) {
  const url = useLibrary((s) => (projectPath ? s.posters[projectPath]?.url : null));
  const project = useLibrary((s) => (projectPath ? s.projects?.find((p) => p.path === projectPath) : undefined));
  useEffect(() => {
    if (!projectPath) return;
    if (project) loadPoster(project);
    else void refreshLibrary(3000);
  }, [projectPath, project]);
  return (
    <span className="relative flex h-9 w-16 shrink-0 items-center justify-center overflow-hidden rounded-md bg-stage text-muted after:absolute after:inset-0 after:rounded-md after:border after:border-white/[.08]">
      {url ? <img src={url} alt="" className="h-full w-full object-cover" /> : <Film size={15} />}
    </span>
  );
}

function Running({ job, now }: { job: JobEvent; now: number }) {
  const started = useEditor((s) => s.exportStarted[job.id]);
  const e = startedOf(job, started);
  const pct = Math.round(job.progress * 100);
  const eta = exportEta(job.progress, e.startedAtMs, now);
  return (
    <div className="flex flex-col gap-2.5 p-4" role="group" aria-label={`Exporting ${e.name}`}>
      <div className="flex items-center gap-3">
        <Thumb projectPath={e.projectPath} />
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-[13px] font-semibold text-fg" title={e.path || undefined}>
            {e.name}
          </span>
          <span className="tabular truncate text-[12px] text-muted">{facts(e)}</span>
        </div>
        <Button pill className="h-7 shrink-0 px-3 text-[12px] shadow-none" title={`Stop exporting ${e.name}. The partial file is removed.`} onClick={() => void api.cancelJob(job.id)}>
          Cancel
        </Button>
      </div>
      <ProgressBar value={job.progress} label={job.label} className="h-1!" />
      <span className="timecode flex justify-between gap-3 text-[11px] font-medium text-muted" role="status">
        <span className="truncate">{job.phase ?? "Rendering"}</span>
        <span className="shrink-0 text-fg/80">
          {pct}%{eta && ` · ${eta}`}
        </span>
      </span>
    </div>
  );
}

function Finished({ now }: { now: number }) {
  const last = useEditor((s) => s.lastExport);
  if (!last) return null;
  const toast = (e: unknown) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  const picture = last.w > 0 ? `${last.w} × ${last.h}` : null;
  const parts = [`Exported ${ago(last.finishedAtMs, now)}`, picture, last.bytes !== null && formatBytes(last.bytes), last.durationUs > 0 && formatTime(last.durationUs, false)];
  return (
    <div className="flex flex-col gap-3 p-4" role="group" aria-label={`Exported ${last.name}`}>
      <div className="flex items-center gap-3">
        <Thumb projectPath={last.projectPath} />
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="flex min-w-0 items-center gap-1.5 text-[13px] font-semibold text-fg" title={last.path}>
            <CheckCircle2 size={14} className="shrink-0 text-ok" />
            <span className="truncate">{last.name}</span>
          </span>
          <span className="tabular truncate text-[12px] text-muted">{parts.filter(Boolean).join(" · ")}</span>
        </div>
      </div>
      <div className="grid grid-cols-2 gap-2">
        <Button variant="plain" className="text-[12px] border border-white/[.07] [&_svg]:text-fg/[.87]" onClick={() => revealItemInDir(last.path).catch(toast)}>
          <FolderOpen size={14} /> Show in folder
        </Button>
        <Button variant="plain" className="text-[12px] border border-white/[.07] [&_svg]:text-fg/[.87]" title={`Open ${last.name} in the app your system plays it with`} onClick={() => api.openExport(last.path).catch(toast)}>
          <Play size={14} /> Open
        </Button>
      </div>
    </div>
  );
}

/** Whether the editor's capsule holds Export's place: while an export runs, and while its popover stays open after it ends. */
export function useExportCapsuleShown() {
  const running = useEditor((s) => runningExports(s.jobs).length > 0);
  const open = useEditor((s) => s.exportPopover && s.view === "editor");
  return running || open;
}

/**
 * A running export in Export's place: "Exporting 64% · 8 s left". It opens a popover with the export, its Cancel, and the
 * export that finished last, with Show in folder and Open. Export starts no second export meanwhile.
 */
export function ExportCapsule({ home = false }: { home?: boolean }) {
  const jobs = useEditor((s) => s.jobs);
  const first = useEditor((s) => s.exportJobId);
  const open = useEditor((s) => s.exportPopover && s.view === (home ? "home" : "editor"));
  const started = useEditor((s) => s.exportStarted);
  const compact = useWindowSize().w < 1280;
  const box = useRef<HTMLDivElement>(null);
  const keyboard = useRef(true);
  const [now, setNow] = useState(Date.now());
  const running = runningExports(jobs, first);
  const job = running[0];

  useEffect(() => {
    if (!running.length && !open) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running.length, open]);

  const close = (back: boolean) => {
    useEditor.setState({ exportPopover: false });
    if (back) box.current?.querySelector<HTMLElement>("[data-export-capsule]")?.focus();
  };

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

  if (!job && !open) return null;
  const e = job ? startedOf(job, started[job.id]) : null;
  const pct = job ? `${Math.round(job.progress * 100)}%` : "";
  const eta = job && e ? exportEta(job.progress, e.startedAtMs, now) : null;
  const status = job ? `Exporting ${pct}${eta ? ` · ${eta}` : ""}` : "Exported";
  return (
    <div className="relative" ref={box}>
      <button
        type="button"
        data-tour={home ? undefined : "export"}
        data-export-capsule
        aria-haspopup="dialog"
        aria-expanded={open}
        title={job ? `${status}. Show the export` : "Show the export"}
        onClick={(ev) => {
          keyboard.current = ev.detail === 0;
          useEditor.setState({ exportPopover: !open });
        }}
        className="flex h-[34px] items-center gap-1.5 rounded-full bg-accent/[.16] px-3.5 text-[13px] font-semibold text-fg shadow-[inset_0_0_0_1px_rgb(41_151_255/.45)] transition-colors duration-[120ms] ease-out hover:bg-accent/[.22]"
      >
        {job ? <Loader2 size={15} className="shrink-0 animate-spin text-accent" /> : <CheckCircle2 size={15} className="shrink-0 text-ok" />}
        <span className="tabular whitespace-nowrap" role="status">
          {job ? (
            <>
              {compact ? "" : "Exporting "}
              <span className="inline-block min-w-[3ch] text-right">{pct}</span>
              {eta && !compact && <span className="font-normal text-muted"> · {eta}</span>}
              {running.length > 1 && <span className="font-normal text-muted"> +{running.length - 1}</span>}
            </>
          ) : (
            "Exported"
          )}
        </span>
      </button>
      {open && (
        <div
          data-exit
          role="dialog"
          aria-label="Export"
          tabIndex={-1}
          onKeyDown={(ev) => ev.stopPropagation()}
          className="overlay overlay-solid menu-in outline-none absolute right-0 top-[42px] z-50 flex w-[25rem] origin-top-right flex-col rounded-[14px] shadow-[inset_0_0_0_1px_rgb(255_255_255/.12),0_16px_40px_rgb(0_0_0/.6)]"
        >
          {running.map((j) => (
            <Running key={j.id} job={j} now={now} />
          ))}
          {running.length > 0 && <FinishedSeparator />}
          <Finished now={now} />
        </div>
      )}
    </div>
  );
}

function FinishedSeparator() {
  const last = useEditor((s) => s.lastExport);
  return last ? <div className="border-t border-white/[.07]" /> : null;
}
