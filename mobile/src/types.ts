export type Clip = {
  id: string;
  startUs: number;
  durationUs: number;
  content: { type: 'media' | 'text' | 'adjustment'; text?: string };
};

export type Track = { id: string; kind: 'video' | 'audio' | 'text'; name: string; clips: Clip[] };

export type Project = {
  name: string;
  canvas: { width: number; height: number; fps: number };
  tracks: Track[];
};

export type Snapshot = { project: Project; revision: number };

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
