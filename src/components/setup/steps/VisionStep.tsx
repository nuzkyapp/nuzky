import { useEffect } from "react";
import { AlertCircle, AlertTriangle, Check } from "lucide-react";
import { api, plainError } from "../../../lib/api";
import { downloadModels, loadModels, useCover } from "../../../lib/cover";
import { paneShown } from "../../../lib/settings";
import { useSetup } from "../../../lib/setup";
import { useEditor } from "../../../lib/store";
import { Button } from "../../ui";
import { LogsButton } from "../../Feedback";
import { StepActions, StepDownload, useDownloadFocus, useInSettings } from "../StepActions";

const STOP = "Stop downloading the face and person models";

/** The last download this step showed, also one the cover editor started; its failure shows here instead of a toast. */
let shown: string | null = null;

export const showsVisionDownload = (id: string) => {
  const { open, current } = useSetup.getState();
  return ((open && current === "vision") || paneShown("models")) && id === shown;
};

/** Face and person models: what they are for and Download for all of them, so neither covers nor an agent ask later. */
export function VisionStep() {
  const quiet = useInSettings();
  const models = useCover((s) => s.models);
  const id = useCover((s) => s.modelsJob);
  if (id) shown = id;
  const job = useEditor((s) => (shown ? s.jobs[shown] : undefined));
  const running = job?.status === "running";
  const failed = job?.status === "failed" ? plainError(job.message ?? "") : null;

  useEffect(() => void loadModels(), []);
  useDownloadFocus(running, STOP);

  if (!models) return null;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className={`flex flex-col gap-3 pt-3 ${quiet ? "text-[12px] text-muted" : "text-[13px] text-fg/85"}`}>
        <p>
          These models find faces and the person in your video, on this computer. Nuzky uses them to pick a cover frame, put text behind the person, blur the background and follow a
          face when it reframes a video to vertical. Your AI uses them too.
        </p>
        {models.unavailable ? (
          <p className="flex gap-1.5 text-[12px] text-fg" role="alert">
            <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
            They can't run on this computer, so there is nothing to download. Everything else works.
          </p>
        ) : models.downloaded ? (
          <p className="flex items-center gap-1.5 text-[12px] text-fg">
            <Check size={12} strokeWidth={3} className="text-ok" /> Downloaded
          </p>
        ) : (
          <p className="tabular text-[12px] text-muted">A one-time download of {models.sizeMb} MB.</p>
        )}
      </div>
      <div className="flex-1" />
      {running ? (
        <StepDownload className="mt-3" text="Downloading face and person models" label="Downloading the face and person models" progress={job.progress} stop={STOP} onStop={() => void api.cancelJob(job.id)} />
      ) : (
        failed && (
          <div className="mt-3 flex gap-1.5 text-[12px] text-danger" role="alert">
            <AlertCircle size={14} className="mt-px shrink-0" />
            <div className="flex min-w-0 flex-1 flex-col items-start gap-1">
              <p>{failed}</p>
              <LogsButton />
            </div>
          </div>
        )
      )}
      {!running && !models.downloaded && !models.unavailable && (
        <StepActions>
          <Button
            pill
            variant={quiet ? "secondary" : "primary"}
            onClick={() => void downloadModels()}
          >
            {failed ? "Try again" : `Download ${models.sizeMb} MB`}
          </Button>
        </StepActions>
      )}
    </div>
  );
}
