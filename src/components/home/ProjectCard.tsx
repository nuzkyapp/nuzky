import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent } from "react";
import { Check, Ellipsis } from "lucide-react";
import { blocked, renameProject, unreadable, unreadableLabel, useLibrary } from "../../lib/library";
import { whenLabel } from "../../lib/time";
import { formatLabel } from "../../lib/presets";
import { api } from "../../lib/api";
import { useNearby } from "../../lib/nearby";
import { exportEta, runningExports, useEditor } from "../../lib/store";
import { useTeams } from "../../lib/teams";
import type { LibraryProject } from "../../lib/types";
import { Poster } from "./Poster";

export const CARD_BOX = 267 / 250;

/** The export of this project that runs now, wherever the editor is. */
function useCardExport(path: string) {
  const id = useEditor((s) => runningExports(s.jobs).find((j) => s.exportStarted[j.id]?.projectPath === path)?.id ?? null);
  const job = useEditor((s) => (id ? s.jobs[id] : undefined));
  const started = useEditor((s) => (id ? s.exportStarted[id] : undefined));
  return job && started ? { job, started } : null;
}

const CLOCK = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
const WEEKDAY = new Intl.DateTimeFormat("en-GB", { weekday: "short", day: "numeric", month: "short" });
const DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });
const DATE_YEAR = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });
const startOfDay = (ms: number) => new Date(ms).setHours(0, 0, 0, 0);

function editedWhen(ms: number, now = Date.now()) {
  const days = Math.round((startOfDay(now) - startOfDay(ms)) / 86_400_000);
  if (days <= 0) return whenLabel(ms, now).replace(/^Just now$/, "just now");
  if (days === 1) return `yesterday, ${CLOCK.format(ms)}`;
  if (days < 7) return WEEKDAY.format(ms).replace(",", "");
  return (new Date(ms).getFullYear() === new Date(now).getFullYear() ? DATE : DATE_YEAR).format(ms);
}

/** The line under the name: when it was edited, `short` on a narrow card, and its shape; or what keeps it from opening. */
function meta(p: LibraryProject, open: boolean, device: string | undefined, exportStartedMs?: number): { when: string; short: string; ratio: string | null } {
  const same = (when: string, ratio: string | null = null) => ({ when, short: when, ratio });
  if (p.state === "busy") return same("In use elsewhere");
  if (unreadable(p)) return same(unreadableLabel(p));
  const ratio = p.width > 0 && p.height > 0 ? formatLabel(p.width, p.height) : null;
  if (exportStartedMs) return same(`Started ${CLOCK.format(exportStartedMs)}`, ratio);
  if (open) return same("Open now", ratio);
  const when = editedWhen(p.modifiedMs);
  const short = when.replace(/, .*$/, "");
  return { when: device ? `Edited on ${device} ${when}` : `Edited ${when}`, short: short.charAt(0).toUpperCase() + short.slice(1), ratio };
}

export function ProjectCard({
  p,
  collection,
  focusable,
  selected,
  menuOpen,
  selecting,
  onOpen,
  onToggle,
  onMenu,
  onDragStart,
}: {
  p: LibraryProject;
  collection?: string;
  /** The one card the grid's Tab stop lands on. */
  focusable: boolean;
  selected: boolean;
  /** Its menu is open: the card is marked as what the menu acts on. */
  menuOpen: boolean;
  /** Something is selected, so a click selects instead of opening. */
  selecting: boolean;
  onOpen: () => void;
  onToggle: (e: { shiftKey: boolean }) => void;
  onMenu: (at: { x: number; y: number; align?: "start" | "end" }, keyboard: boolean) => void;
  onDragStart: (e: PointerEvent<HTMLDivElement>) => void;
}) {
  const open = useEditor((s) => s.snap?.path === p.path);
  const ai = useEditor((s) => open && !!s.aiRun);
  const renaming = useLibrary((s) => s.renaming === p.path);
  const reason = blocked(p);
  const exporting = useCardExport(p.path);
  const device = useNearby((s) => s.status?.changedOn[p.path]);
  const detail = meta(p, open, device, exporting?.started.startedAtMs);
  const was = useTeams((s) => (p.team && p.teamLeft ? `${s.view?.account ? "was " : ""}for ${p.team.name}` : null));
  const line = [detail.when, detail.ratio, collection, was].filter(Boolean).join(" · ");

  const onClick = (e: MouseEvent) => {
    if ((e.target as Element).closest("[data-card-button]")) return;
    if (e.ctrlKey || e.metaKey || e.shiftKey || selecting) onToggle(e);
    else onOpen();
  };

  return (
    <div
      role="option"
      aria-selected={selected}
      aria-disabled={reason ? true : undefined}
      aria-label={`${p.name}, ${line}`}
      title={reason ?? undefined}
      data-path={p.path}
      tabIndex={focusable ? 0 : -1}
      onClick={onClick}
      onPointerDown={(e) => e.button === 0 && !(e.target as Element).closest("[data-card-button], input") && onDragStart(e)}
      onContextMenu={(e) => {
        e.preventDefault();
        onMenu({ x: e.clientX, y: e.clientY }, false);
      }}
      className="group/card @container relative flex min-w-0 cursor-default flex-col outline-none"
    >
      <div
        className={`relative isolate w-full overflow-hidden rounded-[10px] bg-stage outline-2 transition-[outline-color] duration-[120ms] ease-out after:pointer-events-none after:absolute after:inset-0 after:z-[2] after:rounded-[10px] after:shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)] after:transition-shadow after:duration-[120ms] after:ease-out group-hover/card:after:shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)] ${
          selected
            ? "outline-offset-0 outline-accent group-focus-visible/card:outline-offset-2"
            : menuOpen
              ? "outline-offset-2 outline-accent"
              : "outline-offset-2 outline-transparent group-focus-visible/card:outline-accent"
        }`}
        style={{ aspectRatio: `${CARD_BOX}` }}
      >
        <Poster p={p} box={CARD_BOX} ai={ai} exporting={!!exporting} />
        {exporting && <CardExport {...exporting} />}
        <button
          type="button"
          tabIndex={-1}
          aria-hidden
          data-card-button
          title={selected ? "Deselect" : "Select"}
          onClick={(e) => onToggle(e)}
          className={`absolute left-1.5 top-1.5 flex h-5 w-5 items-center justify-center rounded-full transition-opacity duration-[120ms] ${
            selected
              ? "bg-accent-strong text-white"
              : `border-[1.5px] border-white/70 bg-black/40 text-transparent ${selecting ? "opacity-100" : "opacity-0 group-hover/card:opacity-100 group-focus-visible/card:opacity-100"}`
          }`}
        >
          <Check size={12} strokeWidth={3} />
        </button>
      </div>
      <div className="mt-2.5 flex min-w-0 items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
          {renaming ? (
            <RenameField p={p} />
          ) : (
            <div data-name className="truncate text-[14px] leading-[17px] font-semibold text-fg">
              {p.name}
            </div>
          )}
          <div data-meta className={`tabular flex min-w-0 text-[12px] leading-[15px] ${p.state === "broken" ? "text-danger" : "text-muted"}`}>
            <span className="min-w-0 truncate">
              {detail.short === detail.when ? (
                detail.when
              ) : (
                <>
                  <span className="@max-[200px]:hidden">{detail.when}</span>
                  <span className="hidden @max-[200px]:inline">{detail.short}</span>
                </>
              )}
            </span>
            {detail.ratio && !was && <span className="shrink-0 whitespace-pre">{` · ${detail.ratio}`}</span>}
            {collection && (
              <span data-collection title={collection} className="min-w-0 shrink-[9999] truncate whitespace-pre text-muted">
                {` · ${collection}`}
              </span>
            )}
            {was && (
              <span data-was-for title={was} className="min-w-0 shrink-[2] truncate whitespace-pre">
                {` · ${was}`}
              </span>
            )}
          </div>
        </div>
        <button
          type="button"
          tabIndex={-1}
          aria-hidden
          data-card-button
          title="More"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            onMenu({ x: r.right, y: r.bottom + 4, align: "end" }, false);
          }}
          className={`-mr-1 flex h-6 w-6 shrink-0 items-center justify-center rounded-full transition-colors duration-[120ms] ease-out hover:bg-white/[.08] hover:text-fg ${menuOpen ? "bg-white/[.08] text-fg" : "text-muted"}`}
        >
          <Ellipsis size={16} />
        </button>
      </div>
    </div>
  );
}

/** An export of the card's project running: what it makes, how far it got and Cancel, over a dimmed picture. */
function CardExport({ job, started }: NonNullable<ReturnType<typeof useCardExport>>) {
  const left = exportEta(job, started.startedAtMs);
  const what = started.w > 0 ? `Exporting ${started.w} × ${started.h}` : "Exporting sound";
  return (
    <div data-card-export className="@container absolute inset-0 flex flex-col justify-center gap-2.5 bg-black/65 px-4" role="status" title={`${what} · ${started.name}`}>
      <div className="flex items-baseline justify-between gap-2 text-[13px] leading-4 font-semibold text-white">
        <span className="tabular min-w-0 truncate">
          <span className="@max-[200px]:hidden">{what}</span>
          <span className="hidden @max-[200px]:inline">Exporting</span>
        </span>
        <span className="timecode ml-auto shrink-0">{Math.round(job.progress * 100)}%</span>
      </div>
      <div role="progressbar" aria-label={`Exporting ${started.name}`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={job.progress > 0 ? Math.round(job.progress * 100) : undefined} className="h-1 overflow-hidden rounded-full bg-white/20">
        {job.progress > 0 ? (
          <div className="h-full origin-left rounded-full bg-white transition-transform duration-200" style={{ transform: `scaleX(${Math.max(0.02, job.progress)})` }} />
        ) : (
          <div className="indeterminate h-full w-1/3 rounded-full bg-white" />
        )}
      </div>
      <div className="flex items-center justify-between gap-2 text-[12px] leading-[15px]">
        <span className="tabular truncate text-fg/[.87]">{left ? <><span className="@max-[200px]:hidden">About </span>{left}</> : job.phase || "Starting…"}</span>
        <button
          type="button"
          data-card-button
          onClick={() => void api.cancelJob(job.id)}
          className="-mx-1.5 -my-0.5 shrink-0 rounded-md px-1.5 py-0.5 font-semibold text-white hover:bg-white/10 focus-visible:outline-2 focus-visible:outline-accent"
        >
          Cancel
        </button>
      </div>
    </div>
  );
}

/** The name as a field: Enter or clicking elsewhere renames, Esc keeps the old name. */
function RenameField({ p }: { p: LibraryProject }) {
  const [draft, setDraft] = useState(p.name);
  const input = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  const finish = (save: boolean) => {
    if (done.current) return;
    done.current = true;
    useLibrary.setState({ renaming: null });
    if (save) void renameProject(p, draft);
    // Focus goes back to the card, so the keyboard stays in the grid.
    requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-path="${CSS.escape(p.path)}"]`)?.focus());
  };
  return (
    <input
      ref={input}
      aria-label="Project name"
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => finish(true)}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e: KeyboardEvent<HTMLInputElement>) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(true);
        if (e.key === "Escape") finish(false);
      }}
      className="-mx-1.5 h-[22px] rounded-md border border-accent bg-white/[.06] px-1.5 text-[14px] font-semibold text-fg outline-none"
    />
  );
}
