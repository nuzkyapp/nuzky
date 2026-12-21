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
  /** Work the user may leave the phone to, which goes on outside the screen that started it. */
  lasting?: boolean;
  /** What it does, for the user, and for lasting work the project it is on. */
  label?: string;
  title?: string;
  /** What it prepares: the path of a file or the id of its asset. */
  subject?: string;
  /** The system lets it go on only while Nuzky is on screen. */
  staysOpen?: boolean;
};

export type VisionSet = 'all' | 'reframe' | 'frames' | 'mask' | 'background';

/** The face and person models: the size of each set and what of it still has to download, in bytes. */
export type VisionModels = Record<VisionSet, { bytes: number; missing: number }>;

export type SpeechModels = {
  models: { id: string; label: string; bytes: number; installed: boolean; needsGb: number | null }[];
  voiceDetector: { bytes: number; installed: boolean };
  wordTiming: { bytes: number; installed: boolean };
};
