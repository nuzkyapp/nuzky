export type { Clip, EditCmd, Project, ProjectSummary, Track } from '../../src/lib/types';
import type { Snapshot as DesktopSnapshot } from '../../src/lib/types';

/** The desktop's snapshot, and whether the engine has saved this revision. */
export type Snapshot = DesktopSnapshot & { saved?: boolean };

export type Job = {
  id: string;
  kind: string;
  progress?: number;
  phase?: string;
  done?: boolean;
  error?: string;
  cancelled?: boolean;
  result?: any;
  seconds?: number;
};

export type SpeechModels = {
  models: { id: string; label: string; bytes: number; installed: boolean }[];
  voiceDetector: { bytes: number; installed: boolean };
  wordTiming: { bytes: number; installed: boolean };
};
