import { useEffect } from 'react';

import { useEngine } from '../engine';
import { cancelVisionDownload, downloadVision, refreshVision, useModels } from '../models';
import { useOnline } from '../settings';
import { ProgressLine, Stopped } from './SpeechDownload';

/** The face models on the phone, their download and how far it got. */
export function useVisionDownload() {
  const id = useModels((s) => s.visionDownload);
  const job = useEngine((s) => (id ? s.jobs[id] : undefined));
  const faces = useModels((s) => s.vision?.frames);
  const total = faces?.bytes ?? 0;
  const running = !!job && !job.done;
  const failed = !!job?.done && !!job.error && !job.cancelled;
  // The job counts only what was missing when it started, which is what `faces` holds until it ends well.
  const done = faces ? total - faces.missing * (1 - (job?.progress ?? 0)) : 0;

  const downloaded = !!job?.done && !job.error;
  useEffect(() => {
    if (downloaded) refreshVision().catch(() => {});
  }, [downloaded]);

  return { running, error: failed ? job.error! : null, done, total, ready: !!faces && faces.missing === 0 };
}

export function VisionProgress() {
  const { done, total } = useVisionDownload();
  return <ProgressLine done={done} total={total} onCancel={cancelVisionDownload} />;
}

export function VisionStopped({ bottom }: { bottom?: number }) {
  const { error, done, total } = useVisionDownload();
  const { cellular } = useOnline();
  if (!error) return null;
  return (
    <Stopped
      what="face models"
      error={error}
      done={done}
      total={total}
      onAgain={() => downloadVision(cellular)}
      onClose={() => useModels.setState({ visionDownload: null })}
      bottom={bottom}
    />
  );
}
