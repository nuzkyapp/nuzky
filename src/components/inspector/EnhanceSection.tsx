import { AlertTriangle } from "lucide-react";
import { plainError } from "../../lib/api";
import { aboutTime, compareEnhanced, downloadEnhanceModel, enhanceClips, isEnhanced, useEnhanceModel, useEnhancing, useSecondsLeft } from "../../lib/enhance";
import { setEnhance, stopEnhancing, useEditor, useJobs } from "../../lib/store";
import type { Clip } from "../../lib/types";
import { Button, ProgressBar, Section, Switch } from "../ui";
import { useFold } from "./folds";

const size = (w: number, h: number) => `${w} × ${h}`;

/**
 * Enhance for one or more video or image clips: an enlarged, sharper copy of what they show plays in place of the
 * original (`crates/engine/src/enhance.rs`), made in the background while the clips show the original. Before it starts
 * it says how long it takes and compares one picture; after, whether it helped.
 */
export function EnhanceSection({ clips, fold = false }: { clips: Clip[]; fold?: boolean }) {
  const project = useEditor((s) => s.snap!.project);
  const ids = clips.map((c) => c.id);
  const on = clips.every(isEnhanced);
  const some = clips.some(isEnhanced);
  const found = useEnhancing(clips);
  const models = useEnhanceModel();
  const about = ids.flatMap((id) => found?.clips[id] ?? []);
  const fit = clips.filter((c) => !found?.clips[c.id]?.unfit);
  const unfit = found && fit.length === 0 ? about[0]?.unfit : null;
  const unavailable = models?.unavailable ? plainError(models.unavailable) : null;
  const paths = clips.flatMap((c) => {
    if (c.content.type !== "media" || !isEnhanced(c)) return [];
    const assetId = c.content.assetId;
    return project.assets.filter((a) => a.id === assetId).map((a) => a.path);
  });
  const job = useJobs("enhance", paths);
  const left = useSecondsLeft(paths.map((p) => `enhance:${p}`));
  const needsModel = some && models && !models.downloaded && !unavailable;
  const waiting = some && !job && !needsModel && !unavailable && paths.some((p) => found?.waiting.includes(p));
  const seconds = about.reduce((sum, a) => sum + (a.unfit ? 0 : a.seconds), 0);
  const made = about.filter((a) => a.helps != null);
  const ready = some && !job && !waiting && !needsModel && made.length > 0;
  const one = about.length === 1 ? about[0] : null;

  const status =
    job?.progress != null ? `${Math.round(job.progress * 100)}%` : job?.failed != null ? "not made" : some && unavailable ? "can't run here" : needsModel ? "needs its model" : waiting ? "waiting" : null;
  const folding = useFold("enhance", [on ? "On" : some ? "Mixed" : "Off", status].filter(Boolean).join(" · "), some);

  return (
    <Section title="Enhance" fold={fold ? folding : undefined}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-[12px] text-muted">Sharpen and enlarge</span>
        <Switch
          label="Enhance"
          checked={on}
          onChange={(v) => (v ? void enhanceClips(fit.map((c) => c.id), seconds) : void setEnhance(ids, false))}
          disabledReason={some ? undefined : (unfit ?? unavailable ?? undefined)}
        />
      </div>
      {(unfit || unavailable) && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          {!unfit && <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />}
          {unfit ?? unavailable}
        </p>
      )}
      {!on && !unfit && !unavailable && !job && about.length > 0 && (
        <p className="tabular text-[12px] text-muted">
          {one ? `${size(one.width, one.height)} to ${size(one.toWidth, one.toHeight)}` : `${fit.length} clips`}
          {seconds > 0 ? `, takes about ${aboutTime(seconds)}` : ", already made"}
        </p>
      )}
      {needsModel && (
        <div role="status" className="flex items-center justify-between gap-2 text-[12px] text-muted">
          {models.downloading !== null ? (
            <div className="flex flex-1 flex-col gap-1.5">
              <span className="tabular">Downloading the enhancing model{models.downloading > 0 && ` · ${Math.round(models.downloading * 100)}%`}</span>
              <ProgressBar value={models.downloading} label="Downloading the enhancing model" />
            </div>
          ) : (
            <>
              <span>Enhancing here needs its model ({models.sizeMb} MB)</span>
              <Button className="h-7 px-2.5 text-[12px]" onClick={() => void downloadEnhanceModel()}>
                Download
              </Button>
            </>
          )}
        </div>
      )}
      {job?.progress != null && (
        <div className="flex items-end justify-between gap-3">
          <div className="flex flex-1 flex-col gap-1.5" role="status">
            <span className="tabular text-[12px] text-muted">
              Enhancing{job.progress > 0 && ` · ${Math.round(job.progress * 100)}%`}
              {left !== null && ` · ${aboutTime(left)} left`}
            </span>
            <ProgressBar value={job.progress} label="Enhancing" />
          </div>
          <Button className="h-7 px-2.5 text-[12px]" title="Stop enhancing and show the original; what is done is kept" onClick={() => stopEnhancing(paths)}>
            Stop
          </Button>
        </div>
      )}
      {waiting && (
        <p role="status" className="text-[12px] text-muted">
          Waiting to be enhanced
        </p>
      )}
      {ready &&
        (made.every((a) => !a.helps) ? (
          <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
            <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
            Little difference here. The footage is blurred or already sharp.
          </p>
        ) : (
          <p role="status" className="tabular text-[12px] text-muted">
            {one ? `${size(one.toWidth, one.toHeight)}, edges ${one.gain!.toFixed(1)}× sharper` : `${made.filter((a) => a.helps).length} of ${made.length} clips are sharper`}
          </p>
        ))}
      {job?.failed != null && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-danger" />
          {`The clip could not be enhanced: ${plainError(job.failed).split(": ").pop()}. It shows the original; turn Enhance off to export it.`}
        </p>
      )}
      {clips.length === 1 && found && !unfit && !unavailable && (
        <Button className="w-full" onClick={() => compareEnhanced(clips[0])}>
          Compare one frame
        </Button>
      )}
    </Section>
  );
}
