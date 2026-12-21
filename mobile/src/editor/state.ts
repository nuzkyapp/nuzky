import { createContext, useContext } from 'react';
import { useWindowDimensions, type LayoutChangeEvent } from 'react-native';
import { create } from 'zustand';

import { useEngine } from '../engine';
import type { Clip, Project, Track } from '../types';

export const MAIN_TRACK = 'main';

/** How wide the editor's middle is when it does not fill the screen, as with the phone held sideways. */
export const EditorWidth = createContext<number | null>(null);

/** The width the timeline and the tool panels have. */
export function useEditorWidth() {
  const window = useWindowDimensions().width;
  return useContext(EditorWidth) ?? window;
}

/** What a selected clip is, which decides its toolbar: the main video, a picture over it, sound, text or a caption. */
export type ClipKind = 'video' | 'overlay' | 'audio' | 'text' | 'caption';

export type Selection = { trackId: string; clipId: string };

/** A selected clip with its track and kind. */
export type Item = { track: Track; clip: Clip; kind: ClipKind };

/** The tabs of the Transcript panel. */
export type TranscriptTab = 'words' | 'chapters' | 'broll';

type EditorState = {
  /** The dock tool whose panel is open, or the item tool open over the item toolbar. */
  panel: string | null;
  /** How much of the screen's bottom the open panel, toolbar or dock covers, in points; 0 before it is measured. */
  covered: number;
  selection: Selection | null;
  /** The main-track clip whose cut before it is selected, to choose its transition. */
  cut: string | null;
  /** Clips picked with Select clips; `null` when the timeline is not picking. */
  picked: string[] | null;
  /** The clip an open dock panel changes while nothing is selected, shown framed on the timeline. */
  marked: string | null;
  transcriptTab: TranscriptTab;
  /** The asset whose missing file a panel asks the user to find. */
  wanted: string | null;
};

export const useEditor = create<EditorState>(() => ({
  covered: 0,
  panel: null,
  selection: null,
  cut: null,
  picked: null,
  marked: null,
  transcriptTab: 'words',
  wanted: null,
}));

/** The panel a selected text opens with: its words with the keyboard up, font, style and the rest. */
export const TEXT_EDIT = 'textEdit';

/** Reports the height of what sits over the screen's bottom, `offset` above it. */
export const coverBottom = (offset: number) => (e: LayoutChangeEvent) =>
  useEditor.setState({ covered: Math.round(e.nativeEvent.layout.height + offset) });

export const openPanel = (panel: string | null) => useEditor.setState(panel ? { panel } : { panel, cut: null });

export const openTranscript = (transcriptTab: TranscriptTab) =>
  useEditor.setState({ transcriptTab, panel: 'transcript', selection: null, cut: null, picked: null });

/** Selects a clip, which swaps the dock for its toolbar; `null` goes back to the dock. */
export const select = (selection: Selection | null) => useEditor.setState({ selection, panel: null, cut: null, picked: null });

export const selectCut = (clipId: string) => useEditor.setState({ cut: clipId, selection: null, picked: null, panel: 'transition' });

export const AI_EDITING = 'AI is editing. Stop it to edit yourself.';

/** Why editing is off, or null: an AI run holds the project. */
export const useLock = () => useEngine((s) => (s.snapshot?.openRunLabel ? AI_EDITING : null));

export const isCaptionTrack = (track: Track) => track.kind === 'text' && track.name === 'Captions';

export function clipKind(track: Track): ClipKind {
  if (track.kind === 'audio') return 'audio';
  if (track.kind === 'text') return isCaptionTrack(track) ? 'caption' : 'text';
  return track.id === MAIN_TRACK ? 'video' : 'overlay';
}

/** Tracks from top to bottom as the timeline shows them: captions, pictures over the video, the main track, sound, text. */
export function displayTracks(project: Project): Track[] {
  const of = (kind: ClipKind) => project.tracks.filter((t) => clipKind(t) === kind).reverse();
  return [...of('text'), ...of('caption'), ...of('overlay'), ...of('video'), ...project.tracks.filter((t) => t.kind === 'audio')];
}

export function selected(project: Project | null, selection: Selection | null): { track: Track; clip: Clip; kind: ClipKind } | null {
  const track = project?.tracks.find((t) => t.id === selection?.trackId);
  const clip = track?.clips.find((c) => c.id === selection?.clipId);
  return track && clip ? { track, clip, kind: clipKind(track) } : null;
}

export const projectDuration = (project: Project) =>
  Math.max(0, ...project.tracks.flatMap((t) => t.clips.map((c) => c.startUs + c.durationUs)));

export const mainClips = (project: Project) => project.tracks.find((t) => t.id === MAIN_TRACK)?.clips ?? [];

export const assetName = (project: Project, clip: Clip) => {
  const content = clip.content;
  if (content.type !== 'media') return '';
  return (
    project.assets
      .find((a) => a.id === content.assetId)
      ?.path.split('/')
      .pop() ?? ''
  );
};
