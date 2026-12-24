import { useEffect, useState } from "react";
import { AlertTriangle } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { setEyeContact, useEditor, useJobs } from "../../lib/store";
import type { Clip } from "../../lib/types";
import { Button, ProgressBar, Section, Switch } from "../ui";
import { AGENT_VISION_MODELS } from "../ModelQuestionDialog";
import { useFold } from "./folds";

const isOn = (clip: Clip) => clip.content.type === "media" && !!clip.content.eyeContact;

/**
 * Eye contact for one or more video clips, experimental: a speaker reading a column of text centred just below the
 * lens gets their eyes slid sideways towards it (`crates/engine/src/eyes.rs`). The eyes are measured once per file in
 * the background; meanwhile the preview shows the clips as recorded and the section says how far it is.
 */
export function EyeContactSection({ clips, fold = false }: { clips: Clip[]; fold?: boolean }) {
  const project = useEditor((s) => s.snap!.project);
  const toast = useEditor((s) => s.toast);
  const ids = clips.map((c) => c.id);
  const on = clips.every(isOn);
  const some = clips.some(isOn);
  const paths = clips.flatMap((c) => {
    if (c.content.type !== "media" || !isOn(c)) return [];
    const assetId = c.content.assetId;
    return project.assets.filter((a) => a.id === assetId).map((a) => a.path);
  });
  const job = useJobs("eyes", paths);
  const models = useFaceModels();
  const waiting = useWaiting(paths, some && !!models?.downloaded && !job);
  const unavailable = models?.unavailable ? plainError(models.unavailable) : null;
  const download = () => api.startVisionModels(false, "eyes").catch((e) => toast({ kind: "error", text: errorText(e) }));

  // Folded, the row still says what keeps the eyes from being corrected.
  const status =
    job?.progress != null
      ? `measuring${job.progress > 0 ? ` ${Math.round(job.progress * 100)}%` : ""}`
      : job?.failed != null
        ? "not measured"
        : some && unavailable
          ? "can't run here"
          : some && models && !models.downloaded
            ? "needs the face models"
            : waiting
              ? "waiting"
              : null;
  const said = on ? "On" : some ? "Mixed" : "Off";
  const folding = useFold("eyes", [said, status].filter(Boolean).join(" · "), some);

  return (
    <Section title="Eye contact" tag="Experimental" fold={fold ? folding : undefined}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-[12px] text-muted">Turn the eyes to the lens</span>
        <Switch label="Eye contact" checked={on} onChange={(v) => setEyeContact(ids, v)} disabledReason={unavailable && !some ? unavailable : undefined} />
      </div>
      {some && !job && !waiting && (
        <p className="text-[12px] text-muted">Read from a narrow column centered just below the lens. Only sideways eye movement is corrected.</p>
      )}
      {some && unavailable && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          {unavailable}
        </p>
      )}
      {some && !unavailable && models && !models.downloaded && (
        <div role="status" className="flex items-center justify-between gap-2 text-[12px] text-muted">
          {models.downloading !== null ? (
            <div className="flex flex-1 flex-col gap-1.5">
              <span className="tabular">Downloading the face models{models.downloading > 0 && ` · ${Math.round(models.downloading * 100)}%`}</span>
              <ProgressBar value={models.downloading} label="Downloading the face models" />
            </div>
          ) : (
            <>
              <span>Showing and exporting it needs the face models ({models.sizeMb} MB)</span>
              <Button className="h-7 px-2.5 text-[12px]" onClick={download}>
                Download
              </Button>
            </>
          )}
        </div>
      )}
      {job?.progress != null && (
        <div className="flex flex-col gap-1.5" role="status">
          <span className="tabular text-[12px] text-muted">Measuring the eyes{job.progress > 0 && ` · ${Math.round(job.progress * 100)}%`}</span>
          <ProgressBar value={job.progress} label="Measuring the eyes" />
        </div>
      )}
      {waiting && (
        <p role="status" className="text-[12px] text-muted">
          Waiting to measure the eyes
        </p>
      )}
      {job?.failed != null && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-danger" />
          {`The eyes could not be measured: ${plainError(job.failed).split(": ").pop()}. The clip shows as recorded; turn Eye contact off to export.`}
        </p>
      )}
    </Section>
  );
}

/** Whether these files wait for their eyes to be measured while no job runs for them yet, as when another file is first. */
function useWaiting(paths: string[], wanted: boolean) {
  const [missing, setMissing] = useState<string[]>([]);
  const finished = useEditor((s) => Object.values(s.jobs).filter((j) => j.kind === "eyes" && j.status !== "running").length);
  const key = paths.join("\n");
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    api
      .eyesMissing()
      .then((m) => current && setMissing(m))
      .catch(() => current && setMissing([]));
    return () => {
      current = false;
    };
  }, [wanted, key, finished]);
  return wanted && paths.some((p) => missing.includes(p));
}

/** The downloads that bring the face models, by label: their own and those with the same files. */
const DOWNLOADS = ["Face models", "Cover models", AGENT_VISION_MODELS];

/** Whether the face models can run and are installed, and how far their download is; checked again after any download and after an export. */
function useFaceModels() {
  const [status, setStatus] = useState<{ sizeMb: number; downloaded: boolean; unavailable: string | null } | null>(null);
  const downloading = useEditor((s) => {
    const job = Object.values(s.jobs).find((j) => j.kind === "vision-models" && j.status === "running" && DOWNLOADS.includes(j.label));
    return job ? job.progress : null;
  });
  const busy = downloading !== null;
  const ended = useEditor((s) => Object.values(s.jobs).filter((j) => (j.kind === "export" || j.kind === "vision-models") && j.status !== "running").length);
  useEffect(() => {
    if (busy) return;
    let current = true;
    api
      .visionModels("eyes")
      .then((s) => current && setStatus(s))
      .catch(() => current && setStatus(null));
    return () => {
      current = false;
    };
  }, [busy, ended]);
  return status && { ...status, downloading };
}
