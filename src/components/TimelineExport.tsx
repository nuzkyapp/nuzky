import { useEffect, useRef, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { AlertCircle, CheckCircle2, CircleMinus, TriangleAlert } from "lucide-react";
import { api, errorText, plainError } from "../lib/api";
import { leftOutLine } from "../lib/capcut";
import { askExportPath } from "../lib/exportFolder";
import { currentEpoch, projectDuration, useEditor } from "../lib/store";
import { formatTime } from "../lib/time";
import type { TimelineExport as Exported, TimelineFormat } from "../lib/types";
import { EXPORT_LABEL, FORM } from "./ExportFile";
import { Button, Notice, Segmented } from "./ui";

const FORMAT_KEY = "nuzky.export.timeline";
/** Each editor with the file it reads most reliably. */
const FORMATS: { id: TimelineFormat; label: string; title: string; facts: string; file: string }[] = [
  { id: "xml", label: "Premiere Pro", title: "Final Cut Pro 7 XML, which every version of Premiere Pro opens", facts: "Premiere Pro XML", file: "Premiere Pro XML" },
  { id: "fcpxml", label: "Final Cut, Resolve", title: "FCPXML 1.10, which Final Cut Pro and DaVinci Resolve 18 and later open", facts: "FCPXML 1.10", file: "Final Cut Pro XML" },
  { id: "otio", label: "OpenTimelineIO", title: "For DaVinci Resolve, Premiere Pro 26.5 and later, Kdenlive, and opening it in Nuzky again", facts: "OpenTimelineIO", file: "OpenTimelineIO" },
];
const PRIMARY = "h-[34px] px-[18px] shadow-[inset_0_1px_0_rgb(255_255_255/.12)]";
const NO_CLIPS = "The timeline has no video, photo or sound clips; another editor gets only those.";
const fileName = (path: string) => path.split(/[\\/]/).pop() || path;
const safeName = (name: string) => name.replace(/[\\/:*?"<>|]+/g, "-").trim() || "Nuzky export";

function savedFormat(): TimelineFormat {
  const saved = localStorage.getItem(FORMAT_KEY);
  return FORMATS.find((f) => f.id === saved)?.id ?? "xml";
}

/** What did not come over, as the opened draft lists it: missing media with a warning, the rest muted. */
function LeftOut({ lines }: { lines: string[] }) {
  return (
    <ul aria-label="Stays in Nuzky" className="max-h-[min(220px,calc(100vh-420px))] overflow-y-auto rounded-[10px] bg-white/[.055] px-3 py-1 shadow-[inset_0_0_0_1px_rgba(255,255,255,.06)]">
      {lines.map((line) => {
        const { what, count, missing } = leftOutLine(line);
        return (
          <li key={line} className="flex items-start gap-2.5 border-t border-white/[.06] py-2 text-[13px] leading-[18px] first:border-t-0">
            {missing ? <TriangleAlert size={15} className="mt-px shrink-0 text-warn" /> : <CircleMinus size={15} className="mt-px shrink-0 text-muted" />}
            <span className="min-w-0 flex-1 break-words">{what}</span>
            {count && <span className="tabular shrink-0 text-[12px] text-muted">{count}</span>}
          </li>
        );
      })}
    </ul>
  );
}

/**
 * The Timeline side of the Export dialog: the cut as a file another editor opens, its clips naming the original media,
 * its captions beside it as .srt, and what stays in Nuzky listed before anything is written.
 */
export function TimelineExport({ close, onFacts }: { close: () => void; onFacts: (facts: string) => void }) {
  const project = useEditor((s) => s.snap?.project);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const [format, setFormat] = useState<TimelineFormat>(savedFormat);
  const [plan, setPlan] = useState<{ format: TimelineFormat; epoch: string | undefined; result: Exported | null; error: string | null } | null>(null);
  const [saved, setSaved] = useState<Exported | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The files already there ("Talk.xml and Talk.srt"); Replace writes over them. */
  const [exists, setExists] = useState<{ names: string; many: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const last = useRef<{ path: string; format: TimelineFormat; replaceTimeline: boolean } | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const f = FORMATS.find((x) => x.id === format)!;
  const duration = project ? projectDuration(project) : 0;
  const name = safeName(project?.name ?? "");

  useEffect(() => {
    onFacts(`${f.facts} · links to the original media · ${formatTime(duration)}`);
  }, [f.facts, duration, onFacts]);

  // What would be written and left out, asked again when the format or the project changes.
  useEffect(() => {
    if (!project) return;
    let live = true;
    const asked = currentEpoch();
    api.timelineExportPlan(format, `${name}.${format}`).then(
      (result) => live && asked === currentEpoch() && setPlan({ format, epoch: asked, result, error: null }),
      (e) => live && asked === currentEpoch() && setPlan({ format, epoch: asked, result: null, error: errorText(e) }),
    );
    return () => {
      live = false;
    };
  }, [format, project, name]);

  // The question replaces the buttons that were focused, so focus moves to its safe answer.
  useEffect(() => {
    if (exists) root.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, [exists]);

  const shown = plan && plan.format === format && plan.epoch === epoch ? plan : null;
  const empty = shown?.error?.startsWith("NOTHING_TO_EXPORT") ? NO_CLIPS : null;
  const captions = shown?.result?.captions.map(fileName) ?? [];

  /**
   * `replaceTimeline`: replacing the file was agreed, as the save dialog asks about the name it returns; `replaceCaptions`:
   * replacing the captions files beside it was, which is asked here on its own.
   */
  const run = async (path: string, replaceTimeline: boolean, replaceCaptions: boolean, chosen = format, asked = currentEpoch()) => {
    setError(null);
    setExists(null);
    setBusy(true);
    last.current = { path, format: chosen, replaceTimeline };
    try {
      const result = await api.exportTimeline(chosen, path, replaceTimeline, replaceCaptions, asked);
      if (asked === currentEpoch()) setSaved(result);
    } catch (e) {
      const text = errorText(e);
      const named = /^OUTPUT_EXISTS: (.+) already exist(s?)/.exec(text);
      if (named) setExists({ names: named[1], many: named[2] === "" });
      else setError(text);
    } finally {
      setBusy(false);
    }
  };

  const pickAndRun = async () => {
    const asked = currentEpoch();
    const picked = await askExportPath(`${name}.${format}`, [{ name: f.file, extensions: [format] }]);
    if (!picked) return;
    const path = picked.toLowerCase().endsWith(`.${format}`) ? picked : `${picked}.${format}`;
    // The save dialog asked before replacing the name it returned, not one with the extension added.
    await run(path, path === picked, false, format, asked);
  };

  const blocked = empty ?? (shown?.error ? plainError(shown.error) : null);
  const leftOut = saved ? saved.leftOut : (shown?.result?.leftOut ?? null);
  return (
    <div ref={root} className="contents">
      <div className="flex min-h-0 flex-col gap-3.5 overflow-y-scroll border-t border-white/[.07] py-5 pr-2.5 pl-5">
        <fieldset disabled={!!saved || busy} className="min-w-0 disabled:opacity-50">
          <div className={FORM}>
            <span className={EXPORT_LABEL}>Editor</span>
            <Segmented
              label="Editor"
              value={format}
              onChange={(id) => {
                setFormat(id);
                localStorage.setItem(FORMAT_KEY, id);
                setError(null);
                setExists(null);
              }}
              options={FORMATS.map(({ id, label, title }) => ({ id, label, title }))}
            />
            <span className={EXPORT_LABEL}>Captions</span>
            <p className="min-w-0 text-[13px] break-words text-fg">
              {captions.length === 0 ? <span className="text-muted">No captions to save</span> : `${captions.join(" · ")}, beside the .${format}`}
            </p>
          </div>
        </fieldset>
        {!saved && blocked && <Notice kind="warn">{blocked}</Notice>}
        {leftOut && (
          <div className={`flex flex-col gap-2.5 ${saved ? "opacity-50" : ""}`}>
            {leftOut.length > 0 ? (
              <>
                <p className="text-[12px] font-medium text-muted">These stay in Nuzky</p>
                <LeftOut lines={leftOut} />
              </>
            ) : (
              <p className="flex items-center gap-1.5 text-[13px] text-fg">
                <CheckCircle2 size={15} className="shrink-0 text-ok" />
                Everything on the timeline comes over.
              </p>
            )}
          </div>
        )}
        {saved && (
          <div className="flex items-start gap-2 rounded-[10px] border border-ok/30 bg-ok/10 p-3 text-[12px] font-medium text-fg" role="status">
            <CheckCircle2 size={16} className="mt-px shrink-0 text-ok" />
            <span className="flex min-w-0 flex-col gap-0.5">
              <span className="break-all">Saved to {saved.path}</span>
              {saved.captions.length > 0 && <span className="break-words text-muted">Captions saved beside it: {saved.captions.map(fileName).join(" · ")}</span>}
            </span>
          </div>
        )}
        {exists && (
          <Notice kind="warn" className="break-words">
            {exists.names} {exists.many ? "already exist. Replace them?" : "already exists. Replace it?"}
          </Notice>
        )}
        {error && (
          <div className="flex items-start gap-2 rounded-[10px] border border-danger/30 bg-danger/10 p-3 text-[12px] font-medium text-danger" role="alert">
            <AlertCircle size={16} className="mt-px shrink-0" />
            <span>Export failed: {plainError(error)}</span>
          </div>
        )}
      </div>

      <div data-tips-end className="flex shrink-0 items-center justify-end gap-2 border-t border-white/[.07] py-3.5 pr-4 pl-5">
        {saved ? (
          <>
            <Button pill className="h-[34px] px-4" onClick={() => revealItemInDir(saved.path)}>
              Show in folder
            </Button>
            <Button pill variant="primary" data-autofocus className={PRIMARY} onClick={close}>
              Done
            </Button>
          </>
        ) : exists ? (
          <>
            <Button pill data-autofocus className="h-[34px] px-4" onClick={() => (setExists(null), pickAndRun())}>
              Choose another name…
            </Button>
            <Button pill variant="danger" className="h-[34px] px-[18px]" onClick={() => last.current && run(last.current.path, true, true, last.current.format)}>
              Replace
            </Button>
          </>
        ) : (
          <>
            <Button pill className="h-[34px] px-4" onClick={close}>
              Close
            </Button>
            {error && last.current ? (
              <Button pill variant="primary" data-autofocus className={PRIMARY} disabled={busy} onClick={() => run(last.current!.path, last.current!.replaceTimeline, false, last.current!.format)}>
                Retry
              </Button>
            ) : (
              <Button pill variant="primary" data-autofocus className={PRIMARY} disabled={busy || !!blocked} disabledReason={blocked ?? undefined} onClick={pickAndRun}>
                Export…
              </Button>
            )}
          </>
        )}
      </div>
    </div>
  );
}
