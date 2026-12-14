import { getDocumentAsync } from 'expo-document-picker';
import { useEffect, useState } from 'react';
import { create } from 'zustand';

import { call, localPath, message, useEngine } from '../engine';
import type { Project } from '../types';
import type { Animation, CaptionPreset, TextPreset, TextStyle } from '../../../src/lib/types';

export type { Animation, CaptionPreset, TextPreset, TextStyle };

export const AI_EDITING = 'AI is editing. Stop it to edit yourself.';

/** Why editing is off now: an AI run holds the project. */
export const useLock = () => useEngine((s) => (s.snapshot?.openRunLabel ? AI_EDITING : null));

export type CoverPreset = { name: string; behind: boolean; style: TextStyle };

type Presets = { texts: TextPreset[]; captions: CaptionPreset[]; covers: CoverPreset[] };

const usePresetStore = create<{ presets: Presets | null; fonts: string[] | null }>(() => ({ presets: null, fonts: null }));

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
  usePresetStore.setState({ fonts: null });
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

/** Canvas pixels per pixel of a preset, as the engine's `Canvas::unit`: 1 on 1080p, 2 on 4K. */
export const canvasUnit = (canvas: { width: number; height: number }) => Math.min(canvas.width, canvas.height) / 1080;

export function scaleStyle(style: TextStyle, k: number): TextStyle {
  if (k === 1) return style;
  return {
    ...style,
    fontSize: style.fontSize * k,
    strokeWidth: style.strokeWidth * k,
    maxWidth: style.maxWidth == null ? style.maxWidth : style.maxWidth * k,
  };
}

/** `preset` over `style`, as the desktop applies it: a preset without a font or case keeps the text's, and where it wraps. */
export function presetOver(preset: TextStyle, style: TextStyle, unit: number): TextStyle {
  return {
    ...scaleStyle(preset, unit),
    fontFamily: preset.fontFamily ?? style.fontFamily,
    letterCase: preset.letterCase ?? style.letterCase,
    maxWidth: style.maxWidth,
  };
}

export const ANIMATIONS: { kind: Animation['kind']; label: string; textOnly?: boolean }[] = [
  { kind: 'fade', label: 'Fade' },
  { kind: 'zoomIn', label: 'Zoom in' },
  { kind: 'zoomOut', label: 'Zoom out' },
  { kind: 'slideUp', label: 'Slide up' },
  { kind: 'slideDown', label: 'Slide down' },
  { kind: 'slideLeft', label: 'Slide left' },
  { kind: 'slideRight', label: 'Slide right' },
  { kind: 'pop', label: 'Pop' },
  { kind: 'typewriter', label: 'Typewriter', textOnly: true },
];

export const ANIMATION_US = 500_000;

/** Draws `project` in the preview while a control moves, before its edit; without one, the project as it is. */
export const peek = (project?: Project) => call('peek', { project: project ?? null }).catch(() => {});
