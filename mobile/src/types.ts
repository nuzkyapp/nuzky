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
  /** The open project's revision when it ended. */
  revision?: number;
  /** Work the user may leave the phone to, which goes on outside the screen that started it. */
  lasting?: boolean;
  /** What it does, for the user, and for lasting work the project it is on. */
  label?: string;
  /** What it prepares: the path of a file or the id of its asset. */
  subject?: string;
  /** The system lets it go on only while Nuzky is on screen. */
  staysOpen?: boolean;
};

export type VisionSet = 'all' | 'reframe' | 'frames' | 'mask' | 'background' | 'person' | 'eyes' | 'separation' | 'object';

/** The face, person and voice separation models: the size of each set and what of it still has to download, in bytes;
 * `splitNeedsGb` is the memory splitting sound needs when this phone has less. */
export type VisionModels = Record<VisionSet, { bytes: number; missing: number }> & {
  splitNeedsGb: number | null;
  /** The gigabytes of memory marking an object needs, when this phone has less. */
  object: { needsGb: number | null };
};

export type SpeechModels = {
  /** The language all of this is for: the one asked about, and for `auto` the phone's when Nuzky offers it. */
  language: string;
  /** `kept` is how much of the model is on the phone, also of one only partly downloaded, in bytes; `needsGb` the memory
   * it needs when this phone has less. */
  models: { id: string; label: string; bytes: number; kept: number; installed: boolean; needsGb: number | null; wordsWrong: number | null }[];
  /** The model for this phone and the spoken language; null when none it has the memory for writes sense in it. */
  recommended: string | null;
  /** The model captions use until the user picks one: the recommended one, or a more accurate one already on this phone. */
  automatic: string;
  voiceDetector: { bytes: number; installed: boolean };
  /** Null for a language without a word timing model. */
  wordTiming: { bytes: number; installed: boolean } | null;
  /** The word timing models of every language that has one are on the phone. */
  timingInstalled: boolean;
  /** No model this phone has the memory for writes sense in the language chosen. */
  noMemory: boolean;
  /** What the file of Fast, a model Nuzky no longer offers, still takes, in bytes. */
  retired: number;
  /** One of them is Fast. */
  fastHere: boolean;
};
