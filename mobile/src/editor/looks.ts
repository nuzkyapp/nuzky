import { getDocumentAsync } from 'expo-document-picker';
import { File } from 'expo-file-system';
import { useEffect } from 'react';
import { Alert } from 'react-native';
import { create } from 'zustand';

import { lutEdit, lutOf, lookOf, type LutInfo } from '../../../src/lib/looks';
import { perProject } from '../../../src/lib/project';
import { call, latestJob, localPath, message, result, sessionEpoch, useEngine } from '../engine';
import { say } from '../Messages';
import { changeClips } from './clipActions';

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/** The user's LUT library, null until it is read, and whether a file is being read into it. */
export const useLuts = create<{ list: LutInfo[] | null; importing: boolean }>(() => ({ list: null, importing: false }));

export const loadLuts = () =>
  call<LutInfo[]>('luts')
    .then((list) => useLuts.setState({ list }))
    .catch(fail);

/** Lets the user choose `.cube` files, keeps each one in the library and puts the last that reads on the clips. */
export async function importLut(clipIds: string[]) {
  if (useLuts.getState().importing) return;
  const epoch = sessionEpoch();
  let added: LutInfo | null = null;
  const failed: { name: string; why: string }[] = [];
  try {
    const picked = await getDocumentAsync({ type: '*/*', multiple: true, copyToCacheDirectory: true });
    if (picked.canceled) return;
    useLuts.setState({ importing: true });
    for (const file of picked.assets) {
      try {
        added = await result<LutInfo>('importLut', { path: localPath(file.uri), name: file.name });
      } catch (e) {
        failed.push({ name: `“${file.name}”`, why: message(e) });
      }
      const copy = new File(file.uri);
      if (copy.exists) copy.delete();
    }
    if (failed.length > 0) {
      const why = failed.length === 1 ? failed[0].why : 'Export or download them again as 3D .cube files.';
      useEngine.setState({ error: `Couldn't import ${listed(failed.map((f) => f.name))}. ${why}` });
    }
    await loadLuts();
    const lut = added;
    if (lut && sessionEpoch() === epoch) await changeClips(clipIds, ({ clip }) => lookOf(clip) && lutEdit(clip, lut));
  } catch (e) {
    fail(e);
  } finally {
    useLuts.setState({ importing: false });
  }
}

/** Deletes a LUT from the library once the user agrees. */
export function removeLut({ id, name }: LutInfo) {
  const remove = () => call('removeLut', { id }).then(loadLuts, fail);
  Alert.alert(`Delete “${name}”?`, 'It is deleted from this phone. Clips with it then play and export without it.', [
    { text: 'Cancel', style: 'cancel' },
    { text: 'Delete', style: 'destructive', onPress: remove },
  ]);
}

/**
 * An effect on the project's clips that this phone draws without: a plugin's, with `newer` one of Nuzky's own that only a
 * newer Nuzky has, or with `broken` one that failed to draw. With `slow` only the preview goes without it. A transition
 * is one too: its cut has a plain one instead.
 */
type EffectIssue = {
  plugin: string;
  effect: string;
  name: string;
  newer: boolean;
  broken: string | null;
  slow: string | null;
  clipIds: string[];
};

/** What the open project is drawn without here. */
export const useIssues = create<{ effects: EffectIssue[]; luts: string[] }>(() => ({ effects: [], luts: [] }));

/** What an export went without, by name: what the phone lacks, effects of a newer Nuzky, and the effects that failed to draw. */
export type Without = { effects: string[]; newer: string[]; broken: string[]; luts: string[] };

const listed = (names: string[]) => (names.length < 2 ? names.join() : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`);

/** What the video is drawn without and why, in a sentence for each reason: "“Teal” isn't on this phone, so `what`, such as the video plays, without it.". */
export function withoutText({ effects, newer, broken, luts }: Without, what: string) {
  const lacks = (names: string[], one: string, more: string) =>
    names.length === 0
      ? []
      : [`${listed(names)} ${names.length === 1 ? one : more} on this phone, so ${what} without ${names.length === 1 ? 'it' : 'them'}.`];
  const old = newer.length === 1 ? ['needs', 'it'] : ['need', 'them'];
  return [
    ...(newer.length === 0 ? [] : [`${listed(newer)} ${old[0]} a newer Nuzky, so ${what} without ${old[1]}. Update Nuzky to see ${old[1]}.`]),
    ...lacks([...effects, ...luts.map((name) => `“${name}”`)], "isn't", "aren't"),
    ...lacks(broken, "doesn't work", "don't work"),
  ].join(' ');
}

/** Changes when a clip gets or loses an effect or a LUT. */
const looksUsed = perProject((project) =>
  JSON.stringify(
    project.tracks.flatMap((t) =>
      t.clips.map((c) => [
        lutOf(lookOf(c)?.lut)?.id,
        ...[...(c.effects ?? []), ...(c.transitionIn?.look ? [c.transitionIn.look] : [])].map((e) => `${e.plugin}/${e.effect}`),
      ]),
    ),
  ),
);

let told: { epoch?: string; names: Set<string> } = { names: new Set() };

/** Keeps `useIssues` current and says what the project is drawn without, each once while the project is open. */
export function useLookIssues() {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const used = useEngine((s) => (s.snapshot ? looksUsed(s.snapshot.project) : ''));
  const skipped = useEngine((s) => s.skipped);
  const luts = useLuts((s) => s.list);
  // An effect an export gave up on is no longer only too slow for the preview.
  const exported = useEngine((s) => latestJob('export')(s)?.done);
  useEffect(() => {
    if (!epoch) return;
    let live = true;
    call<{ effects: EffectIssue[]; luts: string[] }>('lookIssues', { epoch })
      .then((issues) => {
        if (!live) return;
        useIssues.setState(issues);
        if (told.epoch !== epoch) told = { epoch, names: new Set() };
        const fresh = (kind: string, names: string[]) =>
          names.filter((name) => !told.names.has(`${kind} ${name}`) && told.names.add(`${kind} ${name}`));
        const missing = issues.effects.filter((e) => !e.broken && !e.slow && !e.newer).map((e) => e.name);
        const newer = issues.effects.filter((e) => e.newer).map((e) => e.name);
        const broken = issues.effects.filter((e) => e.broken).map((e) => e.name);
        const without = {
          effects: fresh('effect', missing),
          newer: fresh('newer', newer),
          broken: fresh('broken', broken),
          luts: fresh('lut', issues.luts),
        };
        const slow = fresh('slow', issues.effects.filter((e) => e.slow).map((e) => e.name));
        const [are, them] = slow.length === 1 ? ['is', 'it'] : ['are', 'them'];
        const text = [
          withoutText(without, 'the video plays and exports'),
          ...(slow.length === 0 ? [] : [`${listed(slow)} ${are} too slow for the preview on this phone, so the preview plays without ${them}. An export still has ${them}.`]),
        ].filter(Boolean).join(' ');
        if (text) say(text, without.luts.length > 0 ? { label: 'Import LUT', run: () => importLut([]) } : null);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [epoch, used, skipped, luts, exported]);
}
