export type { Clip, CutLevel, EditCmd, Project, ProjectSummary, Track, TranscriptView } from '../../src/lib/types';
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

export type VisionSet = 'all' | 'reframe' | 'frames' | 'mask' | 'background';

/** The face and person models: the size of each set and what of it still has to download, in bytes. */
export type VisionModels = Record<VisionSet, { bytes: number; missing: number }>;

export type SpeechModels = {
  /** Recognition runs on the phone's graphics chip. */
  gpu: boolean;
  /** `kept` is how much of the model is on the phone, also of one only partly downloaded, in bytes. */
  models: { id: string; label: string; bytes: number; kept: number; installed: boolean }[];
  voiceDetector: { bytes: number; installed: boolean };
  /** Null for a language without a word timing model. */
  wordTiming: { bytes: number; installed: boolean } | null;
};
