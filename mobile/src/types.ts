export type { Clip, Collection, CutLevel, DeletedCollection, EditCmd, Project, Said, Track, TranscriptView } from '../../src/lib/types';
import type { LibraryProject, Snapshot as DesktopSnapshot } from '../../src/lib/types';

/** A project on Home: the desktop's, with the file of its picture once one is drawn and whether any media is gone. */
export type HomeProject = Omit<LibraryProject, 'poster' | 'missing'> & { poster: string | null; missing: boolean };

/** A deleted project, until its days in the Trash are over. */
export type Trashed = { id: string; name: string; deletedMs: number; durationUs: number; daysLeft: number };

/** What Nuzky takes on the phone, in bytes: the projects with their copied videos, the Trash, the models and the cache. */
export type StorageUsage = { projects: number; trash: number; models: number; cache: number };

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
  models: { id: string; label: string; bytes: number; installed: boolean }[];
  voiceDetector: { bytes: number; installed: boolean };
  wordTiming: { bytes: number; installed: boolean };
};
