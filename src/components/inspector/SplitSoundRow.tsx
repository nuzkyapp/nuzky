import { useEffect, useState } from "react";
import { AlertTriangle, AudioWaveform } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { SPLITTING, splitSound, useSplitSound } from "../../lib/splitSound";
import { splitSoundBlocker, useEditor, useJobs } from "../../lib/store";
import type { Clip } from "../../lib/types";
import { Button, LockReason, ProgressBar } from "../ui";

const percent = (progress: number) => (progress > 0 ? ` · ${Math.round(progress * 100)}%` : "…");

/** Split voice and background for one clip with sound: the button, then how far the split is, with Stop. */
export function SplitSoundRow({ clip }: { clip: Clip }) {
  const project = useEditor((s) => s.snap!.project);
  const id = useSplitSound((s) => s.job);
  const mine = useSplitSound((s) => s.clipIds.includes(clip.id));
  const job = useEditor((s) => (id ? s.jobs[id] : undefined));
  if (id && mine) {
    const text = job?.phase ?? "Splitting voice and background";
    return (
      <div className="flex flex-col gap-1.5" role="status">
        <div className="flex items-center justify-between gap-2">
          <span className="tabular text-[12px] text-muted">
            {text}
            {percent(job?.progress ?? 0)}
          </span>
          {/* Stopping changes nothing in the project, so an agent's run leaves it usable. */}
          <LockReason.Provider value={null}>
            <Button className="h-6 px-2 text-[12px]" onClick={() => void api.cancelJob(id)}>
              Stop
            </Button>
          </LockReason.Provider>
        </div>
        <ProgressBar value={job?.progress ?? 0} label={text} />
      </div>
    );
  }
  const blocker = splitSoundBlocker(project, clip) ?? (id ? SPLITTING : null);
  return (
    <Button
      data-split-sound
      className="w-full"
      disabled={!!blocker}
      disabledReason={blocker ?? undefined}
      title="Puts the voice and everything else, such as music or the street, on audio tracks of their own"
      onClick={() => void splitSound([clip.id])}
    >
      <AudioWaveform size={14} /> Split voice and background
    </Button>
  );
}

/**
 * Under a clip that plays the voice or the background alone, while its file is not split on this computer, as in a
 * project from another one: how far that is, or the model it needs. Until then the voice plays the whole sound.
 */
export function StemNeeds({ assetId }: { assetId: string }) {
  const toast = useEditor((s) => s.toast);
  const job = useJobs("split", [assetId]);
  const downloading = useEditor((s) => {
    const download = Object.values(s.jobs).find((j) => j.kind === "vision-models" && j.label === "Voice separation model" && j.status === "running");
    return download ? download.progress : null;
  });
  const finished = useEditor((s) => Object.values(s.jobs).filter((j) => j.status !== "running" && (j.id.startsWith("split:") || j.kind === "vision-models" || j.kind === "export")).length);
  const [needs, setNeeds] = useState<{ missing: boolean; sizeMb: number } | null>(null);
  useEffect(() => {
    let live = true;
    Promise.all([api.stemsMissing(), api.visionModels("separation")]).then(
      ([missing, models]) => live && setNeeds({ missing: missing.includes(assetId), sizeMb: models.downloaded ? 0 : models.sizeMb }),
      () => live && setNeeds(null),
    );
    return () => {
      live = false;
    };
  }, [assetId, finished]);
  if (job?.failed != null)
    return (
      <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
        <AlertTriangle size={14} className="mt-px shrink-0 text-danger" />
        {`This sound could not be split: ${plainError(job.failed).split(": ").pop()}. The voice clip plays the whole sound meanwhile.`}
      </p>
    );
  const progress = job?.progress ?? (needs?.missing && needs.sizeMb > 0 ? downloading : null);
  if (progress != null) {
    const text = job ? "Splitting voice and background" : "Downloading the voice separation model";
    return (
      <div className="flex flex-col gap-1.5" role="status">
        <span className="tabular text-[12px] text-muted">
          {text}
          {percent(progress)}
        </span>
        <ProgressBar value={progress} label={text} />
      </div>
    );
  }
  if (!needs?.missing || needs.sizeMb === 0) return null;
  const download = () => api.startVisionModels(false, "separation").catch((e) => toast({ kind: "error", text: errorText(e) }));
  return (
    <div role="status" className="flex items-center justify-between gap-2 text-[12px] text-muted">
      <span>Splitting this sound here needs the voice separation model ({needs.sizeMb} MB)</span>
      <Button className="h-7 px-2.5 text-[12px]" onClick={download}>
        Download
      </Button>
    </div>
  );
}
