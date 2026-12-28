import { useEffect, useState } from "react";
import { AlertCircle, ArrowUpFromLine } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { exportPicture } from "../../lib/exportPicture";
import { COVER_FORMATS, coverFormat, openCover, thumbnailOf, useCover } from "../../lib/cover";
import { keepExportFolder, safeName } from "../../lib/exportFolder";
import { exportOrigin, openedElse } from "../../lib/exportOrigin";
import { currentEpoch, runningExports, useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import type { ThumbnailFormat } from "../../lib/types";
import { EXPORT_LABEL, ExportFileRows, FORM, REPLACE_FIRST, TakenNotice, fileOf, folderOf, isTaken, useExportFile } from "../ExportFile";
import { Button, Notice, Segmented } from "../ui";

type Kind = "png" | "jpg";
const KIND_KEY = "nuzky.coverExport";

/** PNG for the cover; JPEG for YouTube, which takes thumbnails up to 2 MB. Remembered per format. */
function loadKind(format: ThumbnailFormat): Kind {
  try {
    const saved = (JSON.parse(localStorage.getItem(KIND_KEY) ?? "{}") as Partial<Record<ThumbnailFormat, Kind>>)[format];
    if (saved === "png" || saved === "jpg") return saved;
  } catch {
    /* a damaged setting falls back to the default */
  }
  return format === "cover_9x16" ? "png" : "jpg";
}

function saveKind(format: ThumbnailFormat, kind: Kind) {
  try {
    localStorage.setItem(KIND_KEY, JSON.stringify({ ...(JSON.parse(localStorage.getItem(KIND_KEY) ?? "{}") as object), [format]: kind }));
  } catch {
    localStorage.setItem(KIND_KEY, JSON.stringify({ [format]: kind }));
  }
}

/**
 * The Cover side of the Export dialog: the file, the format and the file type, then a job that writes the image. Once it
 * starts the dialog closes, and the export capsule in the top bar follows it.
 */
export function CoverExport({ close, onFacts }: { close: () => void; onFacts: (facts: string) => void }) {
  const project = useEditor((s) => s.snap?.project);
  const jobId = useCover((s) => s.exportJob);
  const job = useEditor((s) => (jobId ? s.jobs[jobId] : undefined));
  // Reopened on a cover export of this project and timeline that failed, the dialog shows its format and file, so Retry writes the same.
  const failedHere = useEditor((s) => !!jobId && s.jobs[jobId]?.status === "failed" && !!s.exportStarted[jobId]?.origin && !openedElse(s.exportStarted[jobId].origin, s.snap));
  const failedFile = useEditor((s) => (failedHere && jobId ? (s.exportStarted[jobId]?.path ?? null) : null));
  const [format, setFormat] = useState<ThumbnailFormat>(
    () => (failedHere ? useCover.getState().exportFormat : null) ?? useCover.getState().open ?? (thumbnailOf(project, "cover_9x16") || !thumbnailOf(project, "youtube_16x9") ? "cover_9x16" : "youtube_16x9"),
  );
  const [kind, setKind] = useState<Kind>(() => loadKind(format));
  const running = useEditor((s) => runningExports(s.jobs).some((j) => j.id.startsWith("cover-export:")));
  const [error, setError] = useState<string | null>(null);
  const cover = thumbnailOf(project, format);
  const f = coverFormat(format);
  const file = useExportFile(true, format, `${safeName(project?.name ?? "", "Nuzky")} ${format === "cover_9x16" ? "cover" : "YouTube thumbnail"}`, kind, failedFile);

  /** Another format or file type is another file: the failure of the export before goes with it. */
  const forgetLast = () => {
    setError(null);
    if (failedHere) useCover.setState({ exportJob: null });
  };

  // The line under the project's name: what the file will be.
  const time = cover?.timeUs;
  useEffect(() => {
    onFacts(`${kind === "png" ? "PNG" : "JPEG under 2 MB"} · ${f.width} × ${f.height}${time === undefined ? "" : ` · Frame ${formatTime(time)}`}`);
  }, [kind, f.width, f.height, time, onFacts]);

  const failed = error ?? (failedHere ? (job?.message ?? null) : null);
  const blocked = (running ? "A cover is exporting. Wait for it, or cancel it from Exporting in the top bar." : null) ?? file.problem ?? (file.existing && !file.replace ? REPLACE_FIRST : null);

  const start = async () => {
    if (blocked || !file.path || !project) return;
    const path = file.path;
    const epoch = currentEpoch();
    setError(null);
    const image = exportPicture();
    try {
      const id = await api.startCoverExport(format, path, file.replace, epoch);
      useCover.setState({ exportJob: id, exportFormat: format });
      const facts = { projectPath: useEditor.getState().snap?.path ?? null, path, name: fileOf(path), folder: folderOf(path), w: f.width, h: f.height, fps: 0, durationUs: 0, image, origin: exportOrigin(useEditor.getState().snap), startedAtMs: Date.now() };
      useEditor.setState((s) => ({ exportStarted: { ...s.exportStarted, [id]: facts } }));
      if (useEditor.getState().jobs[id]?.status === "failed") return;
      keepExportFolder(facts.folder);
      close();
    } catch (e) {
      const text = errorText(e);
      if (text.startsWith("DESTINATION_EXISTS")) file.recheck(path);
      else setError(text);
    }
  };

  return (
    <>
      <div className="flex min-h-0 flex-col gap-3.5 overflow-y-scroll border-t border-white/[.07] py-5 pr-2.5 pl-5">
        <div className={FORM}>
          {cover && <ExportFileRows file={file} ext={kind} onEnter={() => void start()} />}
          {cover && isTaken(file) && (
            <div className="col-span-2">
              <TakenNotice file={file} />
            </div>
          )}
          <span className={EXPORT_LABEL}>Format</span>
          <Segmented
            label="Cover format"
            value={format}
            onChange={(id) => {
              forgetLast();
              setFormat(id);
              setKind(loadKind(id));
            }}
            options={COVER_FORMATS.map((c) => ({ id: c.id, label: c.label, title: `${c.width} × ${c.height}` }))}
          />
          <span className={EXPORT_LABEL}>File</span>
          <Segmented
            label="File type"
            value={kind}
            onChange={(id) => {
              forgetLast();
              setKind(id);
              saveKind(format, id);
            }}
            options={[
              { id: "png", label: "PNG" },
              { id: "jpg", label: "JPEG", title: "Under 2 MB, as YouTube needs" },
            ]}
          />
        </div>
        {!cover && (
          <Notice kind="warn" role="status">
            There is no {f.noun} yet. Make it in the cover editor first.
          </Notice>
        )}
        {failed && (
          <div className="flex items-start gap-2 rounded-[10px] border border-danger/30 bg-danger/10 p-3 text-[12px] font-medium text-danger" role="alert">
            <AlertCircle size={16} className="mt-px shrink-0" />
            <span>Export failed: {plainError(failed)}</span>
          </div>
        )}
      </div>

      <div data-tips-end className="flex shrink-0 items-center justify-end gap-2 border-t border-white/[.07] px-5 py-3.5">
        <Button pill onClick={close} className="h-[34px] px-4">
          Cancel
        </Button>
        {cover ? (
          <Button pill variant="primary" disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => void start()} className="h-[34px] gap-[7px] px-[18px] shadow-[inset_0_1px_0_rgb(255_255_255/.12)]">
            <ArrowUpFromLine size={16} /> {failed ? "Retry" : "Export"}
          </Button>
        ) : (
          <Button
            pill
            variant="primary"
            className="h-[34px] px-[18px] shadow-[inset_0_1px_0_rgb(255_255_255/.12)]"
            data-autofocus
            onClick={() => {
              close();
              openCover(format);
            }}
          >
            Make the {format === "cover_9x16" ? "cover" : "thumbnail"}
          </Button>
        )}
      </div>
    </>
  );
}
