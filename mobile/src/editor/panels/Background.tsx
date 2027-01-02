import { Image } from 'expo-image';
import { Plus } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { ActivityIndicator, Pressable, StyleSheet, Text, View } from 'react-native';
import { useShallow } from 'zustand/react/shallow';

import { isKeyed } from '../../../../src/lib/screenKey';
import { cutoutOf } from '../../../../src/lib/cutout';
import { ROOM_LIGHT } from '../../../../src/lib/presets';
import type { Background } from '../../../../src/lib/types';
import { call, edit, fail, latestJob, sessionEpoch, useEngine } from '../../engine';
import { getVision, refreshVision, useModels } from '../../models';
import { useOnline } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project, VisionSet } from '../../types';
import { megabytes } from '../../ui';
import { changeClips, showChange, type Change } from '../clipActions';
import { Dimmed, HeadButton, Slide, Switch } from '../controls';
import { useObject } from '../ObjectBrush';
import { ColorRow, Note, PanelTabs, SideRow } from '../parts';
import { endEdits } from '../previewEdits';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { CutOutRows, MarkObject } from './CutOut';
import { loadThumb, newAssets, pickPicture, useThumbs, type Asset } from './Media';

type Props = { project: Project; items: Item[] };
type Kind = Background['type'];

const NONE: Background = { type: 'none' };
/** A chroma key or an object cut out says itself what stays, so the background needs no person. */
const cutsItself = (clip: Clip) => isKeyed(clip) || !!cutoutOf(clip);
/** The blur and the colour the desktop's Background starts with. */
const BLUR = 0.5;
const COLOR = '#1c1c1e';
const COLORS = [COLOR, '#000000', '#ffffff', '#ffd400', '#ff453a', '#2997ff', '#30d158'];
const LIGHTS = [ROOM_LIGHT, '#ffffff', '#ffd400', '#ff9f0a', '#ff453a', '#bf5af2', '#30d158'];

export const backgroundOf = (clip: Clip): Background => (clip.content.type === 'media' && clip.content.background) || NONE;
export const looksAtLens = (clip: Clip) => clip.content.type === 'media' && !!clip.content.eyeContact;

const setMedia =
  (change: { background: Background } | { eyeContact: boolean }): Change =>
  ({ clip }) =>
    clip.content.type === 'media' ? { type: 'updateClip', clipId: clip.id, ...change } : null;

/** Changes the blurred room, which keeps what `patch` leaves out. */
const setRoom =
  (patch: Partial<Omit<Extract<Background, { type: 'blur' }>, 'type'>>): Change =>
  ({ clip }) => {
    if (clip.content.type !== 'media') return null;
    const own = clip.content.background;
    const background: Background = { ...(own?.type === 'blur' ? own : { type: 'blur', strength: BLUR }), ...patch };
    return { type: 'updateClip', clipId: clip.id, background };
  };

export const assetsOf = (project: Project, clips: Clip[]) => {
  const ids = new Set(clips.flatMap(({ content }) => (content.type === 'media' ? [content.assetId] : [])));
  return project.assets.filter((a) => ids.has(a.id));
};

/** What finding the person or the eyes in the files of clips, or how their camera moved, is at, by the kind of its jobs;
 * the camera's motion needs no model. */
const WORK: Record<'matte' | 'eyes' | 'stabilize', Record<'doing' | 'waiting' | 'failed', string> & { set?: VisionSet; models?: string }> = {
  matte: {
    set: 'background',
    models: 'person model',
    doing: 'Finding the person',
    waiting: 'Waiting to find the person',
    failed: 'The person could not be found.',
  },
  eyes: {
    set: 'eyes',
    models: 'face models',
    doing: 'Measuring the eyes',
    waiting: 'Waiting to measure the eyes',
    failed: 'The eyes could not be measured.',
  },
  stabilize: {
    doing: 'Measuring motion',
    waiting: 'Waiting to measure motion',
    failed: "The camera's motion could not be measured.",
  },
};

/**
 * How far finding the person (`matte`), the eyes or the camera's motion (`stabilize`) in the files at `paths` is, for the
 * panel's head: running, waiting for another file, failed, or without its models, which `get` downloads.
 */
export function useFinding(kind: keyof typeof WORK, paths: string[]) {
  const { set, models, doing, waiting, failed } = WORK[kind];
  const { cellular } = useOnline();
  const on = paths.length > 0;
  const vision = useModels((s) => s.vision);
  const getting = useEngine(latestJob('vision-models'));
  const downloading = !!set && !!getting && !getting.done;
  const job = useEngine(
    useShallow((s) => {
      const last = new Map(
        Object.values(s.jobs)
          .filter((j) => j.kind === kind && paths.includes(j.subject ?? ''))
          .map((j) => [j.subject, j]),
      );
      const running = [...last.values()].filter((j) => !j.done);
      return {
        part: running.length > 0 ? Math.min(...running.map((j) => j.progress ?? 0)) : null,
        failed: [...last.values()].some((j) => j.done && j.error && !j.cancelled),
      };
    }),
  );
  const ended = useEngine((s) => Object.values(s.jobs).filter((j) => j.kind === kind && j.done).length);
  const [missing, setMissing] = useState<string[]>([]);
  const [empty, setEmpty] = useState<string[]>([]);
  const wanted = paths.join('\n');
  useEffect(() => {
    if (!on || downloading) return;
    let live = true;
    refreshVision().catch(() => {});
    call<Record<keyof typeof WORK | 'nobody', string[]>>('peopleMissing').then(
      (all) => {
        if (!live) return;
        setMissing(all[kind]);
        setEmpty(kind === 'matte' ? all.nobody : []);
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [on, downloading, kind, wanted, ended]);

  const bytes = (set && vision?.[set].missing) || 0;
  const lacks = on && bytes > 0 && paths.some((p) => missing.includes(p));
  const percent = (part: number | undefined) => `${Math.round((part ?? 0) * 100)}%`;
  const detail = downloading
    ? `${getting.phase ?? 'Downloading'} · ${percent(getting.progress)}`
    : job.part !== null
      ? `${doing} · ${percent(job.part)}`
      : on && !lacks && !job.failed && paths.some((p) => missing.includes(p))
        ? waiting
        : undefined;
  return {
    detail,
    failed: on && job.failed && job.part === null ? failed : null,
    lacks: lacks && !downloading ? `Showing and exporting it needs the ${models} (${megabytes(bytes)}).` : null,
    running: job.part !== null,
    nobody: job.part === null && paths.some((p) => empty.includes(p) && !missing.includes(p)),
    /** Stops the download that runs. */
    stop: downloading ? () => void call('cancel', { id: getting.id }).catch(fail) : null,
    get: async () => !set || getVision(set, cellular),
  };
}

/** What keeps the clips from showing as they will be exported, and what helps. */
export function FindingNote({ finding, off }: { finding: ReturnType<typeof useFinding>; off: string }) {
  if (finding.failed) return <Note text={`${finding.failed} The clip shows as recorded; ${off} to export it.`} />;
  if (finding.nobody) return <Note text="No person was found, so the clip shows and exports as recorded." />;
  if (finding.lacks)
    return (
      <Note
        text={finding.lacks}
        action="Download"
        onAction={() => {
          finding.get().catch(fail);
        }}
      />
    );
  return null;
}

/** Stops the download, or with `onStop` what the clips are looked at for, while either runs. */
export function StopFinding({ finding, onStop }: { finding: ReturnType<typeof useFinding>; onStop: () => void }) {
  if (finding.stop) return <HeadButton label="Stop" always onPress={finding.stop} />;
  return finding.running ? <HeadButton label="Stop" onPress={onStop} /> : null;
}

/** Puts `change` on the clips once the models of `finding` are there; of several asked for meanwhile only the last one,
 * and none once another project is open. */
function useAfterModels(ids: string[], finding: ReturnType<typeof useFinding>) {
  const asks = useRef(0);
  return async (change: Change, needsModels: boolean, key?: string) => {
    const [ask, epoch] = [++asks.current, sessionEpoch()];
    try {
      if (needsModels && !(await finding.get())) return;
      if (ask === asks.current && epoch === sessionEpoch()) await changeClips(ids, change, key);
    } catch (e) {
      fail(e);
    }
  };
}

/** What is behind the person, or while an object is marked only what the brush needs, which leaves the preview room. */
export function BackgroundPanel(props: Props) {
  const marking = useObject((s) => s.marking !== null);
  return marking && props.items.length === 1 ? <MarkObject clip={props.items[0].clip} /> : <Behind {...props} />;
}

/**
 * Blurs what is behind the person in videos and pictures or puts a colour or a picture there. The person is found once
 * per file in the background; until then the clips show as recorded. In one clip any object can be cut out instead.
 */
function Behind({ project, items }: Props) {
  const lock = useLock();
  const clips = items.map((i) => i.clip);
  const ids = clips.map((c) => c.id);
  const all = clips.map(backgroundOf);
  const [first] = all;
  const kind: Kind | 'mixed' = all.every((b) => b.type === first.type) ? first.type : 'mixed';
  const rooms = all.flatMap((b) => (b.type === 'blur' ? [b] : []));
  const dims = rooms.map((r) => r.dim ?? 0);
  const lights = rooms.map((r) => r.tint ?? ROOM_LIGHT);
  const paths = assetsOf(
    project,
    clips.filter((c) => backgroundOf(c).type !== 'none' && !cutsItself(c)),
  ).map((a) => a.path);
  const finding = useFinding('matte', paths);
  const after = useAfterModels(ids, finding);
  const [importing, setImporting] = useState(false);
  const own = assetsOf(project, clips);
  // A picture is not put behind itself.
  const pictures = project.assets.filter((a) => a.kind === 'image' && !own.includes(a));

  const set = (background: Background, key?: string) =>
    after(setMedia({ background }), background.type !== 'none' && !clips.every(cutsItself), key);
  const addPicture = async () => {
    if (importing) return;
    setImporting(true);
    const epoch = sessionEpoch();
    try {
      const asset = await pickPicture();
      if (!asset || !(clips.every(cutsItself) || (await finding.get())) || epoch !== sessionEpoch()) return;
      const now = useEngine.getState().snapshot!.project;
      const background: Background = { type: 'image', assetId: asset.id };
      await edit([...newAssets(now, [asset]), ...ids.map((clipId) => ({ type: 'updateClip', clipId, background }))]);
    } catch (e) {
      fail(e);
    } finally {
      setImporting(false);
    }
  };
  // Choosing again keeps the strength, colour or picture already set.
  const choose = (to: Kind | 'mixed') => {
    if (to === kind || to === 'mixed') return;
    if (to === 'none') set(NONE);
    else if (to === 'blur') set({ type: 'blur', strength: BLUR });
    else if (to === 'color') set({ type: 'color', color: COLOR });
    else if (pictures.length > 0) set({ type: 'image', assetId: pictures[pictures.length - 1].id });
    else addPicture();
  };
  const shownPicture = first.type === 'image' && all.every((b) => b.type === 'image' && b.assetId === first.assetId) ? first.assetId : null;

  return (
    <ToolPanel title="Background" detail={finding.detail} right={<StopFinding finding={finding} onStop={() => set(NONE)} />}>
      <Dimmed why={lock}>
        <PanelTabs
          label="Behind the person"
          value={kind}
          onChange={choose}
          tabs={[
            { id: 'none', label: 'None' },
            { id: 'blur', label: 'Blur' },
            { id: 'color', label: 'Color' },
            { id: 'image', label: 'Image' },
          ]}
        />
      </Dimmed>
      {kind === 'blur' && (
        <>
          <Slide ids={ids} label="Strength" values={rooms.map((r) => r.strength)} min={5} max={100} change={(strength) => setRoom({ strength })} />
          <Slide ids={ids} label="Dim the room" values={dims} min={0} max={100} change={(dim) => setRoom({ dim })} />
          {dims.every((dim) => dim > 0) && (
            <ColorRow
              label="Room light"
              colors={LIGHTS}
              value={lights.every((l) => l === lights[0]) ? lights[0] : null}
              disabled={!!lock}
              onMove={(tint) => showChange(ids, setRoom({ tint }))}
              onPick={(tint, key) => changeClips(ids, setRoom({ tint }), key).catch(fail).finally(endEdits)}
            />
          )}
        </>
      )}
      {kind === 'color' && first.type === 'color' && (
        <ColorRow
          label="Color"
          colors={COLORS}
          value={all.every((b) => b.type === 'color' && b.color === first.color) ? first.color : null}
          disabled={!!lock}
          onMove={(c) => showChange(ids, setMedia({ background: { type: 'color', color: c } }))}
          onPick={(c, key) => set({ type: 'color', color: c }, key).finally(endEdits)}
        />
      )}
      {kind === 'image' && (
        <Dimmed why={lock}>
          <SideRow label="Image">
            {(reveal) => (
              <>
                {pictures.map((asset) => (
                  <View key={asset.id} onLayout={asset.id === shownPicture ? reveal : undefined}>
                    <Picture
                      asset={asset}
                      on={asset.id === shownPicture}
                      onPress={() => asset.id !== shownPicture && set({ type: 'image', assetId: asset.id })}
                    />
                  </View>
                ))}
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel="Add photo"
                  accessibilityState={{ busy: importing }}
                  onPress={addPicture}
                  style={[styles.picture, styles.add]}>
                  {importing ? <ActivityIndicator color={color.fg} /> : <Plus size={18} color={color.muted} />}
                </Pressable>
              </>
            )}
          </SideRow>
        </Dimmed>
      )}
      {clips.some((c) => backgroundOf(c).type === 'blur' && isKeyed(c)) && (
        <Note text="Chroma key already takes out what Blur would blur. Choose Color or Image." />
      )}
      <FindingNote finding={finding} off="choose None" />
      {items.length === 1 && <CutOutRows project={project} item={items[0]} />}
    </ToolPanel>
  );
}

function Picture({ asset, on, onPress }: { asset: Asset; on: boolean; onPress: () => void }) {
  const thumb = useThumbs((s) => s[asset.path]);
  useEffect(() => {
    loadThumb(asset).catch(() => {});
  }, [asset]);
  return (
    <Pressable
      accessibilityRole="radio"
      accessibilityLabel={asset.name}
      accessibilityState={{ selected: on }}
      onPress={onPress}
      style={[styles.picture, on && styles.pictureOn]}>
      {thumb && <Image source={{ uri: thumb }} contentFit="cover" style={styles.fill} />}
    </Pressable>
  );
}

/** Turns the eyes of a speaker who read from beside the lens to the lens. The eyes are measured once per file. */
export function EyeContactPanel({ project, items }: Props) {
  const clips = items.map((i) => i.clip);
  const on = clips.map(looksAtLens);
  const paths = assetsOf(project, clips.filter(looksAtLens)).map((a) => a.path);
  const finding = useFinding('eyes', paths);
  const after = useAfterModels(
    clips.map((c) => c.id),
    finding,
  );
  return (
    <ToolPanel
      title="Eye contact"
      detail={finding.detail}
      right={<StopFinding finding={finding} onStop={() => after(setMedia({ eyeContact: false }), false)} />}>
      <Switch label="Turn the eyes to the lens" on={on} onChange={(eyeContact) => after(setMedia({ eyeContact }), eyeContact)} />
      {on.some(Boolean) && !finding.detail && !finding.failed && !finding.lacks && (
        <Text style={styles.tip}>Works best with the script close beside the lens.</Text>
      )}
      <FindingNote finding={finding} off="turn it off" />
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  picture: {
    width: 56,
    height: 56,
    borderRadius: 10,
    borderWidth: 2,
    borderColor: 'transparent',
    backgroundColor: color.raised,
    overflow: 'hidden',
  },
  pictureOn: { borderColor: color.accent },
  fill: { flex: 1 },
  add: {
    borderWidth: 1,
    borderStyle: 'dashed',
    borderColor: '#ffffff2a',
    backgroundColor: 'transparent',
    alignItems: 'center',
    justifyContent: 'center',
  },
  tip: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 17 },
});
