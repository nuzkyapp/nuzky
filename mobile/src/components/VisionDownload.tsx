import { CloudOff } from 'lucide-react-native';
import { useEffect } from 'react';

import { useEngine } from '../engine';
import { cancelVisionDownload, downloadVision, refreshVision, useModels } from '../models';
import { useOnline } from '../settings';
import { megabytes } from '../ui';
import { Notice } from './Notice';
import { ProgressLine } from './SpeechDownload';

/** The face models on the phone, their download and how far it got. */
export function useVisionDownload() {
  const id = useModels((s) => s.visionDownload);
  const job = useEngine((s) => (id ? s.jobs[id] : undefined));
  const all = useModels((s) => s.vision?.all);
  const total = all?.bytes ?? 0;
  const running = !!job && !job.done;
  const failed = !!job?.done && !!job.error && !job.cancelled;
  // The job counts only what was missing when it started, which is what `all` holds until it ends well.
  const done = all ? total - all.missing * (1 - (job?.progress ?? 0)) : 0;

  const downloaded = !!job?.done && !job.error;
  useEffect(() => {
    if (downloaded) refreshVision().catch(() => {});
  }, [downloaded]);

  return { running, failed, done, total, ready: !!all && all.missing === 0 };
}

export function VisionProgress() {
  const { done, total } = useVisionDownload();
  return <ProgressLine done={done} total={total} onCancel={cancelVisionDownload} />;
}

/** Shows that the download stopped, and continues it where it stopped. */
export function VisionStopped() {
  const { failed, done, total } = useVisionDownload();
  const { cellular } = useOnline();
  if (!failed) return null;
  return (
    <Notice
      Icon={CloudOff}
      title="Download stopped"
      text={`The face models stopped at ${Math.round(done / 1024 ** 2)} of ${megabytes(total)}. Check your connection, then continue where it stopped.`}
      action="Try again"
      onAction={() => downloadVision(cellular)}
      onClose={() => useModels.setState({ visionDownload: null })}
    />
  );
}
