import { createContext, useCallback, useContext, useState } from 'react';
import type { LayoutChangeEvent } from 'react-native';
import { create } from 'zustand';

import { MAIN_TRACK, displayTracks, findClip, isCaptionTrack, mainClips, projectDuration } from '../../../src/lib/project';
import { sameTimeline } from '../../../src/lib/timelineViews';
import type { CopiedClip } from '../../../src/lib/types';
import { useEngine } from '../engine';
import { useRoom } from '../layout';
import type { Clip, Project, Track } from '../types';

export { MAIN_TRACK, displayTracks, isCaptionTrack, mainClips, projectDuration };

/** How many points a second of the timeline takes when a project opens. */
export const DEFAULT_ZOOM = 64;

/** How wide the editor's middle is when it does not fill the screen, as with the phone held sideways. */
export const EditorWidth = createContext<number | null>(null);

/** The width the timeline and the tool panels have. */
export function useEditorWidth() {
  const window = useRoom().width;
  return useContext(EditorWidth) ?? window;
}

/** The place an open panel fills beside the video or under it, or null where a panel floats over the screen's bottom and is
 * as tall as what it shows. */
export const PanelSlot = createContext<{ width: number; height: number } | null>(null);
export const usePanelSlot = () => useContext(PanelSlot);
/** Whether a panel's slot is so wide that a row holds eight tools instead of four. */
export const useWideSlot = () => (usePanelSlot()?.width ?? 0) > 560;
/** How much wider than its panel the phone is that a panel in a slot is laid out for. */
export const AROUND_PANEL = 24;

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
  /** Points per second of the timeline. */
  zoom: number;
  /** Whether clips, trims and the playhead stop at edges near them. */
  snapping: boolean;
  /** Clips copied or cut in the open project, whose media belongs to it. */
  clipboard: CopiedClip[] | null;
  /** The `canvasUnit` of the canvas they were copied from. */
  clipboardUnit: number;
  transcriptTab: TranscriptTab;
};

export const useEditor = create<EditorState>(() => ({
  covered: 0,
  panel: null,
  selection: null,
  cut: null,
  picked: null,
  marked: null,
  zoom: DEFAULT_ZOOM,
  snapping: true,
  clipboard: null,
  clipboardUnit: 1,
  transcriptTab: 'words',
}));

useEngine.subscribe(({ snapshot: now }, { snapshot: before }) => {
  if (now === before) return;
  if (now?.sessionEpoch !== before?.sessionEpoch) useEditor.setState({ zoom: DEFAULT_ZOOM, clipboard: null, picked: null });
  else if (!sameTimeline(now, before)) useEditor.setState({ selection: null, cut: null, picked: null, marked: null });
});

let keptInPanel: Record<string, unknown> = {};
useEditor.subscribe((now, before) => {
  if (now.panel !== before.panel) keptInPanel = {};
});

/** State such as a panel's tab that lasts as long as the panel is open, also when a phone that closes swaps the editor
 * around it. `name` is the state's own among those of a panel. */
export function usePanelState<T>(name: string, first: T | (() => T)) {
  const [value, setValue] = useState<T>(() => (name in keptInPanel ? (keptInPanel[name] as T) : first instanceof Function ? first() : first));
  const change = useCallback(
    (next: T) => {
      keptInPanel[name] = next;
      setValue(next);
    },
    [name],
  );
  return [value, change] as const;
}

/** The panel a selected text opens with: its words with the keyboard up, font, style and the rest. */
export const TEXT_EDIT = 'textEdit';

/** The panel with a selected caption's words. */
export const CAPTION_EDIT = 'captionText';
/** The panel of a motion graphic's words and numbers, also typed with the keyboard up. */
export const GRAPHIC_EDIT = 'graphicEdit';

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
export const useLock = () =>
  useEngine((s) => (s.snapshot?.openRunLabel ? AI_EDITING : s.snapshot?.elsewhere ? `You're editing this on ${s.snapshot.elsewhere}.` : null));

export function clipKind(track: Track): ClipKind {
  if (track.kind === 'audio') return 'audio';
  if (track.kind === 'text') return isCaptionTrack(track) ? 'caption' : 'text';
  return track.id === MAIN_TRACK ? 'video' : 'overlay';
}

export function selected(project: Project | null, selection: Selection | null): { track: Track; clip: Clip; kind: ClipKind } | null {
  const track = project?.tracks.find((t) => t.id === selection?.trackId);
  const clip = track?.clips.find((c) => c.id === selection?.clipId);
  return track && clip ? { track, clip, kind: clipKind(track) } : null;
}

/** The clips of the project among `ids`, each with its track and kind. */
export const itemsOf = (project: Project, ids: string[]): Item[] =>
  ids.flatMap((id) => {
    const found = findClip(project, id);
    return found ? [{ ...found, kind: clipKind(found.track) }] : [];
  });

export const assetName = (project: Project, clip: Clip) => {
  const content = clip.content;
  if (content.type !== 'media') return '';
  return project.assets.find((a) => a.id === content.assetId)?.name ?? '';
};
