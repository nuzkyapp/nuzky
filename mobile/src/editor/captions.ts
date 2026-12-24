import { router } from 'expo-router';
import { useEffect, useMemo, useState } from 'react';
import { create } from 'zustand';

import { allClips, isCaptionTrack, isSpeechCaptionTrack, perProject } from '../../../src/lib/project';
import type { CaptionLook } from '../../../src/lib/textStyle';
import { SPEECH_LANGUAGES, languageName, speaks } from '../../../src/lib/transcript';
import { listen } from '../../modules/nuzky-engine';
import { showActionSheet } from '../ActionSheet';
import { aiReady, followProject, loadModels, send, useAi } from '../ai';
import { call, edit, message, result, sessionEpoch, useEngine } from '../engine';
import { say } from '../Messages';
import { useSettings } from '../settings';
import type { Clip, Project, Track } from '../types';
import { AI_EDITING, openPanel, useEditor } from './state';
import { sayWithUndo, type CaptionPreset } from './styles';

type CaptionUi = {
  /** Style, place and drags of a caption go to every caption of its track, or to that caption alone. */
  all: boolean;
  /** The translation the Captions panel is about, or the captions of the speech. */
  translation: string | null;
  /** The clips new captions go over, when they were chosen, and whether to make them for the whole video instead. */
  clips: string[] | null;
  whole: boolean;
};

const CLOSED = { translation: null, clips: null, whole: false };

export const useCaptionUi = create<CaptionUi>(() => ({ all: true, ...CLOSED }));

// What was chosen for one caption or one visit to the panel does not wait for the next: a change goes to every caption again.
useEditor.subscribe((now, before) => {
  if (now.selection?.clipId !== before.selection?.clipId) useCaptionUi.setState({ all: true });
  if (before.panel === 'captions' && now.panel !== 'captions') useCaptionUi.setState(CLOSED);
});

/** Opens the Captions panel for captions over the clips `ids` alone. */
export function captionClips(ids: string[]) {
  useEditor.setState({ panel: 'captions', selection: null, cut: null, picked: null });
  useCaptionUi.setState({ clips: ids });
}

/** Whether speech in the clip can be captioned: a video with sound or a recording of the user's own. */
export function hasSpeech(project: Project, clip: Clip) {
  const { content } = clip;
  const asset = content.type === 'media' ? project.assets.find((a) => a.id === content.assetId) : undefined;
  return !!asset && speaks(asset) && !(content.type === 'media' && content.stem === 'background');
}

/** The captions tracks with captions on them: the speech's, and its translations. */
export const captionTracks: (project: Project) => { speech: Track | null; translations: Track[] } = perProject((project) => {
  const tracks = project.tracks.filter((t) => isCaptionTrack(t) && t.clips.length > 0);
  return { speech: tracks.find(isSpeechCaptionTrack) ?? null, translations: tracks.filter((t) => !!t.translation) };
});

/** The captions the Captions panel shows and styles. */
export function editedCaptions(project: Project, translation: string | null): Track | null {
  const { speech, translations } = captionTracks(project);
  return (speech && translations.find((t) => t.id === translation)) ?? speech;
}

/** The caption the open Captions panel is about at `tUs`, which the preview frames and moves with the others. */
export const captionAt = (track: Track | null, tUs: number) =>
  track?.clips.find((c) => c.startUs <= tUs && tUs < c.startUs + c.durationUs) ?? null;

/** How many captions of the speech start over the clips `ids`, the ones captions made for them replace. */
export function captionsOver(project: Project, ids: string[]) {
  const ranges = allClips(project).filter((c) => ids.includes(c.id));
  const over = (c: Clip) => ranges.some((r) => r.startUs <= c.startUs && c.startUs < r.startUs + r.durationUs);
  return captionTracks(project).speech?.clips.filter(over).length ?? 0;
}

/**
 * The look most of the captions share, the earliest on a tie, so captions made again do not all take that of one styled
 * apart. A short caption shortens its animations, so of those alike the longest count.
 */
export function sharedLook(clips: Clip[]): CaptionLook | null {
  const looks = new Map<string, { count: number; look: CaptionLook }>();
  const longer = (a: CaptionLook['animIn'], b: CaptionLook['animIn']) => (a && b && b.durationUs > a.durationUs ? b : a);
  for (const { content, animIn = null, animOut = null } of clips) {
    if (content.type !== 'text') continue;
    const key = JSON.stringify([content.style, animIn?.kind, animOut?.kind]);
    const same = looks.get(key);
    if (!same) looks.set(key, { count: 1, look: { style: content.style, animIn, animOut } });
    else {
      same.count++;
      same.look = { ...same.look, animIn: longer(same.look.animIn, animIn), animOut: longer(same.look.animOut, animOut) };
    }
  }
  return (
    [...looks.values()].reduce<{ count: number; look: CaptionLook } | null>((a, b) => (a && a.count >= b.count ? a : b), null)?.look ?? null
  );
}

export const wordCount = (clip: Clip) => (clip.content.type === 'text' ? clip.content.text.split(/\s+/).filter(Boolean).length : 0);

/** The most words the captions were made with, null when they are as long as suits the video; a few typed longer by hand do not count. */
export function wordsPer(clips: Clip[]) {
  const counts = clips.map(wordCount);
  return [1, 2, 3].find((n) => counts.filter((c) => c <= n).length >= 0.9 * counts.length) ?? null;
}

/** The language of the speech as Whisper names it, the clips with speech that no caption is over, and whether the captions
 * say other words than the transcript, made from an earlier one or changed by hand. */
type CaptionFacts = { language: string | null; uncaptioned: string[]; reworded: boolean };

const NO_FACTS: CaptionFacts = { language: null, uncaptioned: [], reworded: false };

/** What decides the facts besides what was heard: where every clip but the texts plays, and the captions. */
const spoken: (project: Project) => string = perProject((project) =>
  project.tracks
    .filter((t) => t.kind !== 'text' || isSpeechCaptionTrack(t))
    .map(
      (t) =>
        `${t.muted} ${t.clips.map((c) => `${c.id}:${c.startUs}:${c.durationUs}:${c.content.type === 'text' ? c.content.text : ''}`).join()}`,
    )
    .join('|'),
);

/** The facts about the captions of the open project, read again when its clips or what was heard change. */
export function useCaptionFacts(project: Project): CaptionFacts {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const heard = useEngine((s) => s.heard);
  const [facts, setFacts] = useState<CaptionFacts & { epoch?: string }>(NO_FACTS);
  const layout = spoken(project);
  useEffect(() => {
    let live = true;
    result<CaptionFacts>('captionFacts', { epoch }).then(
      (found) => live && setFacts({ ...found, epoch }),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [epoch, heard, layout]);
  return useMemo(() => {
    const here = new Set(allClips(project).map((c) => c.id));
    return facts.epoch === epoch ? { ...facts, uncaptioned: facts.uncaptioned.filter((id) => here.has(id)) } : NO_FACTS;
  }, [facts, epoch, project]);
}

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/** Why the AI cannot be asked now, or null; without an AI it can be set up instead. */
export function useAiWhy(online: boolean) {
  const answering = useAi((s) => !!s.turn);
  const editing = useEngine((s) => !!s.snapshot?.openRunLabel);
  if (!online) return 'You are offline. The AI needs a connection.';
  if (answering) return 'Wait until the AI has answered.';
  return editing ? AI_EDITING : null;
}

/** Whether an AI is connected to translate with; says that it takes one otherwise. */
function canTranslate() {
  const ready = aiReady(useAi.getState());
  if (!ready) say('Connect an AI to translate captions.', { label: 'Set up AI', run: () => router.push('/ai-picker') });
  return ready;
}

/** Asks the user's own AI to translate the captions of the speech, in its sheet, where Stop is. */
export async function translateCaptions(language: string) {
  if (!canTranslate()) return;
  const epoch = sessionEpoch();
  try {
    if (!useSettings.getState().aiModel) await loadModels();
    if (epoch !== sessionEpoch()) return;
    followProject(epoch ?? null);
    openPanel('ai');
    await send({ text: `Translate the captions into ${languageName(language)}.`, task: { type: 'translate', language } });
  } catch (e) {
    fail(e);
  }
}

/** Lets the user choose the language to translate into, English first, among those without captions yet. */
export function chooseTranslation(project: Project, speech: string | null) {
  if (!canTranslate()) return;
  const taken = new Set([speech, 'auto', ...captionTracks(project).translations.map((t) => t.translation)]);
  const free = SPEECH_LANGUAGES.filter(([code]) => !taken.has(code)).sort(([a], [b]) => Number(b === 'en') - Number(a === 'en'));
  showActionSheet(
    {
      title: 'Translate the captions into',
      options: [...free.map(([, name]) => name), 'Cancel'],
      cancelButtonIndex: free.length,
      userInterfaceStyle: 'dark',
    },
    (i) => free[i] && translateCaptions(free[i][0]),
  );
}

export async function deleteCaptions(track: Track, name: string) {
  try {
    const done = await edit([{ type: 'deleteClips', clipIds: track.clips.map((c) => c.id) }]);
    sayWithUndo(`Deleted the ${name} captions.`, done);
  } catch (e) {
    fail(e);
  }
}

/** The user's own caption styles, for every project, made for a 1080p canvas like the built-in ones; null until read. */
export const useOwnStyles = create<{ styles: CaptionPreset[] | null }>(() => ({ styles: null }));

/** Runs a change of the user's styles; resolves to why it failed, or null. */
async function change(method: string, args: object = {}) {
  try {
    useOwnStyles.setState({ styles: await call<CaptionPreset[]>(method, args) });
    return null;
  } catch (e) {
    return message(e);
  }
}

/** Reads the user's styles again, as the AI or syncing may have changed them. */
export const loadOwnStyles = () => change('captionStyles');
export const saveOwnStyle = (style: CaptionPreset) => change('saveCaptionStyle', { style });
export const renameOwnStyle = (from: string, to: string) => change('renameCaptionStyle', { from, to });
export const deleteOwnStyle = (name: string) => change('deleteCaptionStyle', { name });

listen((kind) => {
  if (kind === 'captionStyles' && useOwnStyles.getState().styles) loadOwnStyles();
});
