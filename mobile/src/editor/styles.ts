import { getDocumentAsync } from 'expo-document-picker';
import { useEffect, useMemo, useState } from 'react';
import { create } from 'zustand';

import { ALL_WEIGHTS, textScale, type StylePatch } from '../../../src/lib/textStyle';
import type { CaptionPreset, TextPreset, TextStyle } from '../../../src/lib/types';
import { call, edit, localPath, message, sessionEpoch, undo, useEngine } from '../engine';
import { sayDone } from '../Messages';
import { useTeams } from '../teams';
import type { Clip, EditCmd, Project, Snapshot } from '../types';
import { endEdits, showEdits } from './previewEdits';

export { ANIMATIONS, canvasUnit, scaleStyle } from '../../../src/lib/presets';
export { AI_EDITING, useLock } from './state';
export type { CaptionPreset, TextPreset, TextStyle };

type Presets = { texts: TextPreset[]; captions: CaptionPreset[] };

const usePresetStore = create<{ presets: Presets | null; fonts: string[] | null; weights: Record<string, number[]>; undrawn: string[] | null }>(() => ({
  presets: null,
  fonts: null,
  weights: {},
  undrawn: null,
}));

/** The engine's text and caption styles, loaded once. */
export function usePresets() {
  const presets = usePresetStore((s) => s.presets);
  useEffect(() => {
    if (!presets)
      call<Presets>('presets').then(
        (p) => usePresetStore.setState({ presets: p }),
        () => {},
      );
  }, [presets]);
  return presets;
}

// A font of a team that arrived is drawn from then on.
useTeams.subscribe(({ items }, before) => {
  const fonts = (of: typeof items) => Object.values(of).flat().flatMap(({ item, file }) => (item.kind === 'font' ? [`${item.id} ${item.revision} ${file}`] : [])).join();
  if (items !== before.items && fonts(items) !== fonts(before.items)) usePresetStore.setState({ fonts: null, weights: {}, undrawn: null });
});

/** The families the engine draws text in: the bundled ones first. */
export function useFonts() {
  const fonts = usePresetStore((s) => s.fonts);
  useEffect(() => {
    if (!fonts)
      call<string[]>('fonts').then(
        (f) => usePresetStore.setState({ fonts: f }),
        () => {},
      );
  }, [fonts]);
  return fonts;
}

/** Codes of the caption languages no font on this phone has the letters of; null until they are known. */
export function useUndrawnLanguages() {
  const undrawn = usePresetStore((s) => s.undrawn);
  useEffect(() => {
    if (!undrawn)
      call<string[]>('undrawnLanguages').then(
        (codes) => usePresetStore.setState({ undrawn: codes }),
        () => {},
      );
  }, [undrawn]);
  return undrawn;
}

/** Those of `fonts` that only a team gave this phone, for its own videos alone. */
export function useTeamsFonts(fonts: string[] | null): string[] {
  const [some, setSome] = useState<string[]>([]);
  useEffect(() => {
    if (fonts) call<string[]>('teamsFonts').then(setSome, () => {});
  }, [fonts]);
  return some;
}

/** The weights a text in `family` can pick, every one while they are not known; null draws Nuzky's own font. */
export function useFontWeights(family: string | null | undefined): number[] {
  const key = family ?? '';
  const weights = usePresetStore((s) => s.weights[key]);
  useEffect(() => {
    if (!weights)
      call<number[]>('fontWeights', { family: key || null }).then(
        (list) => usePresetStore.setState((s) => ({ weights: { ...s.weights, [key]: list } })),
        () => {},
      );
  }, [key, weights]);
  return weights ?? ALL_WEIGHTS;
}

/** Lets the user choose a font file and keeps it for the engine; resolves with why it did not work, or null. */
export async function addFont(): Promise<string | null> {
  const picked = await getDocumentAsync({ type: '*/*', copyToCacheDirectory: true });
  const file = picked.assets?.[0];
  if (picked.canceled || !file) return null;
  try {
    await call<string[]>('addFont', { path: localPath(file.uri), name: file.name });
  } catch (e) {
    return message(e);
  }
  usePresetStore.setState({ fonts: null, weights: {}, undrawn: null });
  return null;
}

/** Pictures of `[text, style]` pairs drawn by the engine, letters about `px` tall, as `file://` URIs. */
export function useSamples(items: [string, TextStyle][] | null, px: number, spoken?: number) {
  const [uris, setUris] = useState<string[]>([]);
  const key = JSON.stringify(items);
  useEffect(() => {
    const pairs: [string, TextStyle][] | null = JSON.parse(key);
    if (!pairs?.length) return;
    let live = true;
    call<string[]>('textSamples', { items: pairs, px, spoken }).then(
      (paths) => live && setUris(paths.map((p) => `file://${p}`)),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [key, px, spoken]);
  return uris;
}

/** How long an animation lasts when it is turned on. */
export const ANIMATION_US = 500_000;

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

let last: Promise<unknown> = Promise.resolve();

/**
 * Makes an edit from the project as the one before it left it, so two quick changes to one style never undo each other.
 * It is dropped when another project opened meanwhile, and resolves to null when there was nothing to change.
 */
export function editNext(build: (project: Project) => EditCmd[], key?: string): Promise<Snapshot | null> {
  const epoch = sessionEpoch();
  const next = last.then(async () => {
    const { snapshot } = useEngine.getState();
    const cmds = snapshot && snapshot.sessionEpoch === epoch ? build(snapshot.project) : [];
    return cmds.length > 0 ? edit(cmds, key) : null;
  });
  last = next.catch(() => {});
  return next;
}

/** What a control does with a new value: shows it while the finger moves, then keeps it, all with one `key` as one undo step. */
export type Change<T> = { onMove: (value: T) => void; onChange: (value: T, key?: string) => void };

let showing = false;

/** The change of a control whose value makes the edits `build` gives, each time from the project as it is then; `moving` is
 * a value only shown, at the playhead `timeUs`. */
export const changing = <T>(build: (project: Project, value: T, timeUs: number, moving: boolean) => EditCmd[]): Change<T> => {
  const at = () => Math.round(useEngine.getState().transport.tUs);
  return {
    onMove: (value) => {
      const project = useEngine.getState().snapshot?.project;
      if (!project) return;
      showing = true;
      showEdits(build(project, value, at(), true));
    },
    onChange: (value, key) => {
      editNext((project) => build(project, value, at(), false), key)
        .catch(fail)
        .finally(() => {
          if (!showing) return;
          showing = false;
          endEdits();
        });
    },
  };
};

export type Restyle = Change<StylePatch>;

/** Says what an edit did and offers to take it back while it is the newest one. */
export function sayWithUndo(text: string, done: Snapshot) {
  const run = () => {
    const now = useEngine.getState().snapshot;
    if (now?.sessionEpoch === done.sessionEpoch && now.revision === done.revision) undo().catch(fail);
    else fail('The project changed since. Undo in the editor takes back its last step.');
  };
  sayDone(text, done, { label: 'Undo', run });
}

/** A text's style, and how many times larger than its font size it is drawn. */
export type DrawnText = { style: TextStyle; scale: number };

/** Each value of `all` once, in order. */
export function distinct<T>(all: T[]): T[] {
  const seen = new Set<string>();
  return all.filter((value) => {
    const key = JSON.stringify(value);
    return !seen.has(key) && !!seen.add(key);
  });
}

/** How the texts among `clips` are drawn at the playhead, each way once, that of `shown` first. */
export function useDrawnTexts(clips: Clip[], shown: Clip | undefined = clips[0]): DrawnText[] {
  const keyed = useMemo(() => clips.some((c) => c.keyframes.length > 0), [clips]);
  const timeUs = useEngine((s) => (keyed && !s.transport.playing ? s.transport.tUs : 0));
  return useMemo(
    () =>
      distinct(
        [...(shown ? [shown] : []), ...clips].flatMap((c) =>
          c.content.type === 'text' ? [{ style: c.content.style, scale: textScale(c, timeUs) }] : [],
        ),
      ),
    [clips, shown, timeUs],
  );
}
