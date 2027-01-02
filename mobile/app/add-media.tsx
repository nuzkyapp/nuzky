import { Image } from 'expo-image';
import { useLocalSearchParams, useRouter } from 'expo-router';
import { Check, CloudDownload, Ellipsis, FileX, Folder, Images, Layers2, Plus, Replace, type LucideIcon } from 'lucide-react-native';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { ActivityIndicator, FlatList, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { allClips } from '../../src/lib/project';
import type { TeamEntry } from '../../src/lib/types';
import { clipAssets } from '../../src/lib/usage';
import { showActionSheet } from '../src/ActionSheet';
import { ImportProgress } from '../src/components/ProgressRow';
import { call, message, playhead, seek, useEngine } from '../src/engine';
import { sayWhy } from '../src/Messages';
import { findLost, lostKind, useFinding } from '../src/editor/missing';
import { MediaPreview } from '../src/editor/panels/MediaPreview';
import {
  addAtPlayhead,
  addOverlays,
  importAssets,
  loadThumb,
  pickFiles,
  pickPhotos,
  picking,
  removeAssets,
  removeLabel,
  replaceClip,
  selections,
  useThumbs,
  type Asset,
} from '../src/editor/panels/Media';
import { clipKind, select, useEditor, useLock, projectDuration } from '../src/editor/state';
import { putInVideo } from '../src/teams';
import { addPicture } from '../src/team/items';
import { useVideoTeam } from '../src/team/looks';
import { TeamMark } from '../src/team/parts';
import { unusable } from '../src/team/words';
import { color, font, gallery, time } from '../src/theme';
import { Button, SheetHeader } from '../src/ui';
import { useBack } from '../src/useBack';

let visits = 0;
/** How many pictures of the team stand in the row before Show all. */
const SHARED_SHOWN = 4;

export default function AddMedia() {
  const router = useRouter();
  const { as, at } = useLocalSearchParams<{ as?: string; at?: string }>();
  const asOverlay = as === 'overlay';
  const asReplace = as === 'replace';
  const insets = useSafeAreaInsets();
  const window = useWindowDimensions();
  /** A sheet can be narrower than the window. */
  const [room, setRoom] = useState(0);
  const width = room || window.width;
  const project = useEngine((s) => s.snapshot?.project);
  const selection = useEditor((s) => s.selection);
  const lock = useLock();
  const [chosen, setChosen] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [previewed, setPreviewed] = useState<string | null>(null);
  const missing = useEngine((s) => s.snapshot?.missing);
  const finding = useFinding((s) => s.assetId !== null);
  const shown = useRef(true);
  // What is imported and placed in one visit is one undo step.
  const [step] = useState(() => `import:${++visits}`);
  const progress = picking((s) => s.progress);
  useEffect(() => () => picking.getState().running?.stop(), []);
  const tile = (width - 32 - 16) / 3;
  const sharedTile = Math.floor((width - 32 - (SHARED_SHOWN - 1) * 8) / SHARED_SHOWN);
  const [allShared, setAllShared] = useState(false);
  const { team, items } = useVideoTeam();
  const shared = items.filter(({ item }) => item.kind === 'image');

  useEffect(() => {
    shown.current = true;
    return () => void (shown.current = false);
  }, []);
  useBack(() => {
    if (!previewed) return false;
    setPreviewed(null);
    return true;
  });

  if (!project) return null;
  const media = project.assets.filter((a) => a.kind !== 'audio' || chosen.includes(a.id)).reverse();
  const chosenAssets = chosen.map((id) => media.find((a) => a.id === id)).filter((a): a is Asset => !!a);
  const target = selection && project.tracks.find((t) => t.id === selection.trackId);
  const canReplace = !!target && ['video', 'overlay'].includes(clipKind(target));
  const replaceable = canReplace && chosenAssets.length === 1 && chosenAssets[0].kind !== 'audio';
  const used = new Set(project.tracks.flatMap((t) => t.clips.flatMap(clipAssets)));
  const isLost = (asset: Asset) => !!missing?.includes(asset.id);
  const open = media.find((a) => a.id === previewed);

  const run = async (work: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await work();
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setBusy(false);
    }
  };

  const fromSource = (pick: () => Promise<Asset[]>) => {
    if (lock) return sayWhy(lock);
    return run(async () => {
      const assets = await pick();
      if (assets.length === 0) return;
      await importAssets(assets, step);
      setChosen(assets.map((a) => a.id));
    });
  };

  /** Puts a picture of the team over the video at the playhead, or in the place of the selected clip. */
  const putShared = (entry: TeamEntry) => {
    const why = lock ?? unusable(entry);
    if (why || !team) return sayWhy(why ?? '');
    return place(async () => {
      const after = await putInVideo(team.id, entry.item.id, asReplace && canReplace ? { clipId: selection!.clipId } : at === 'end' ? { startUs: projectDuration(project) } : {});
      return after ? selections(after.project, after.select) : [];
    }, !asReplace);
  };

  const place = (work: () => Promise<{ trackId: string; clipId: string }[]>, selectAdded: boolean) =>
    run(async () => {
      const added = await work();
      if (at === 'end') showFirst(added.map((a) => a.clipId));
      if (shown.current) router.back();
      if (selectAdded && added[0]) select(added[0]);
    });
  /** Moves the playhead to where the clips start, which were added out of its sight. */
  const showFirst = (ids: string[]) => {
    const now = useEngine.getState().snapshot?.project;
    const clips = now ? allClips(now).filter((c) => ids.includes(c.id)) : [];
    if (clips.length > 0) seek(Math.min(...clips.map((c) => c.startUs)));
  };
  const preview = (asset: Asset) => {
    call('pause').catch(() => {});
    setPreviewed(asset.id);
  };
  const toggle = (asset: Asset) => setChosen((all) => (all.includes(asset.id) ? all.filter((id) => id !== asset.id) : [...all, asset.id]));
  const remove = (assets: Asset[]) => {
    if (lock) return sayWhy(lock);
    return run(async () => {
      await removeAssets(project, assets);
      setChosen([]);
    });
  };
  /** What can be done with some of the media besides adding it, `first` or removing it. */
  const more = (assets: Asset[], first: { label: string; act: () => unknown } | null) => {
    const options = [...(first ? [first] : []), { label: removeLabel(project, assets), act: () => remove(assets) }];
    const last = options.length;
    showActionSheet(
      { options: [...options.map((o) => o.label), 'Cancel'], cancelButtonIndex: last, destructiveButtonIndex: last - 1 },
      (i) => options[i]?.act(),
    );
  };
  const moreForChosen = () => {
    const only = chosenAssets.length === 1 ? chosenAssets[0] : null;
    if (only?.kind === 'image' && team)
      return showActionSheet(
        { options: ['Show', `Add to ${team.name}`, removeLabel(project, [only]), 'Cancel'], cancelButtonIndex: 3, destructiveButtonIndex: 2 },
        (i) => {
          if (i === 0) preview(only);
          else if (i === 1) void addPicture(team, only.path, only.name.replace(/\.[^.]+$/, ''));
          else if (i === 2) void remove([only]);
        },
      );
    more(chosenAssets, only && { label: only.kind === 'image' ? 'Show' : 'Play', act: () => preview(only) });
  };
  const moreForLost = (asset: Asset) => more([asset], { label: `Find ${lostKind(asset)}`, act: () => findLost(asset) });

  return (
    <View collapsable={false} onLayout={(e) => setRoom(e.nativeEvent.layout.width)} style={[styles.sheet, { paddingBottom: insets.bottom + 16 }]}>
      <View style={styles.header}>
        <SheetHeader title={asReplace && canReplace ? 'Replace clip' : 'Add media'} grabber={false} onClose={() => router.back()} />
      </View>
      <View style={styles.sources}>
        <Source Icon={Images} label={gallery} disabled={busy} dimmed={!!lock} onPress={() => fromSource(pickPhotos)} />
        <Source Icon={Folder} label="Files" disabled={busy} dimmed={!!lock} onPress={() => fromSource(() => pickFiles())} />
      </View>
      {team && shared.length > 0 && (
        <View style={styles.shared}>
          <View style={styles.mediaHeader}>
            <TeamMark name={team.name} size={18} />
            <Text numberOfLines={1} style={[styles.mediaTitle, styles.sharedTitle]}>
              {team.name} <Text style={styles.count}>{shared.length}</Text>
            </Text>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={allShared ? 'Show fewer' : `Show all images of ${team.name}`}
              hitSlop={12}
              onPress={() => setAllShared(!allShared)}>
              {shared.length > SHARED_SHOWN && <Text style={styles.sharedAll}>{allShared ? 'Show fewer' : 'Show all'}</Text>}
            </Pressable>
          </View>
          <View style={styles.sharedRow}>
            {(allShared ? shared : shared.slice(0, SHARED_SHOWN)).map((entry) => (
              <Pressable
                key={entry.item.id}
                accessibilityRole="button"
                accessibilityLabel={`${asReplace && canReplace ? 'Use' : 'Add'} ${entry.item.name}`}
                accessibilityHint={lock ?? unusable(entry) ?? undefined}
                disabled={busy}
                onPress={() => putShared(entry)}
                style={[styles.sharedTile, { width: sharedTile, height: sharedTile }, (!!lock || !!unusable(entry)) && styles.dimmed]}>
                {entry.thumbnail ? (
                  <Image source={{ uri: `file://${entry.thumbnail}` }} contentFit="contain" style={styles.sharedImage} />
                ) : (
                  <CloudDownload size={18} color={color.muted} />
                )}
              </Pressable>
            ))}
          </View>
        </View>
      )}
      <View style={styles.mediaHeader}>
        <Text style={styles.mediaTitle}>In this project</Text>
        <Text style={styles.count}>
          {chosenAssets.length > 0 ? `${chosenAssets.length} selected` : `${media.length} ${media.length === 1 ? 'item' : 'items'}`}
        </Text>
        {chosenAssets.length > 0 && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="More for the selected"
            disabled={busy}
            hitSlop={10}
            onPress={moreForChosen}
            style={styles.more}>
            <Ellipsis size={20} color={color.fg} />
          </Pressable>
        )}
      </View>
      <FlatList
        data={media}
        numColumns={3}
        keyExtractor={(asset) => asset.id}
        columnWrapperStyle={styles.gridRow}
        contentContainerStyle={styles.gridContent}
        renderItem={({ item: asset }) => (
          <Tile
            asset={asset}
            size={tile}
            chosen={chosen.includes(asset.id)}
            used={used.has(asset.id)}
            lost={isLost(asset)}
            finding={finding}
            onPress={() => (isLost(asset) ? moreForLost(asset) : toggle(asset))}
            onLongPress={() => !isLost(asset) && preview(asset)}
          />
        )}
      />
      {lock && <Text style={styles.lock}>{lock}</Text>}
      {progress ? (
        <ImportProgress progress={progress} onCancel={() => picking.getState().running?.stop()} />
      ) : chosenAssets.length === 0 ? (
        <Text style={styles.hint}>Pick photos or videos</Text>
      ) : (
        <View style={styles.actions}>
          <Action
            Icon={Plus}
            label="Add"
            prominent={!asOverlay && !(asReplace && canReplace)}
            disabled={busy || !!lock}
            onPress={() => place(() => addAtPlayhead(project, chosenAssets, playhead(), step, at === 'end'), false)}
          />
          <Action
            Icon={Layers2}
            label="Overlay"
            prominent={asOverlay}
            disabled={busy || !!lock || !chosenAssets.some((a) => a.kind !== 'audio')}
            onPress={() => place(() => addOverlays(project, chosenAssets, playhead(), step), true)}
          />
          {canReplace && (
            <Action
              Icon={Replace}
              label="Replace"
              prominent={asReplace}
              disabled={busy || !!lock || !replaceable}
              onPress={() => place(() => replaceClip(project, selection!, chosenAssets[0], step), false)}
            />
          )}
        </View>
      )}
      {open && (
        <View style={[styles.sheet, styles.preview, { paddingBottom: insets.bottom + 16 }]}>
          <View style={styles.header}>
            <SheetHeader title={open.name} closeLabel="Close the preview" grabber={false} onClose={() => setPreviewed(null)} />
          </View>
          <MediaPreview asset={open} />
          <View style={styles.actions}>
            <Action
              Icon={chosen.includes(open.id) ? Check : Plus}
              label={chosen.includes(open.id) ? 'Selected' : 'Select'}
              prominent={!chosen.includes(open.id)}
              disabled={busy}
              onPress={() => {
                toggle(open);
                setPreviewed(null);
              }}
            />
          </View>
        </View>
      )}
      {busy && !progress && <ActivityIndicator style={StyleSheet.absoluteFill} color={color.fg} />}
    </View>
  );
}

function Source({
  Icon,
  label,
  disabled,
  dimmed,
  onPress,
}: {
  Icon: LucideIcon;
  label: string;
  disabled: boolean;
  dimmed: boolean;
  onPress: () => void;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled: disabled || dimmed }}
      disabled={disabled}
      onPress={onPress}
      style={[styles.source, dimmed && styles.dimmed]}>
      <Icon size={22} color={color.fg} />
      <Text style={styles.sourceLabel}>{label}</Text>
    </Pressable>
  );
}

function Tile({
  asset,
  size,
  chosen,
  used,
  lost,
  finding,
  onPress,
  onLongPress,
}: {
  asset: Asset;
  size: number;
  chosen: boolean;
  /** On the timeline already. */
  used: boolean;
  /** Its file is gone; pressing the tile offers to find it. */
  lost: boolean;
  finding: boolean;
  onPress: () => void;
  onLongPress: () => void;
}) {
  const thumb = useThumbs((s) => s[asset.path]);
  const load = useEffectEvent(() => {
    if (asset.kind !== 'audio' && !lost) loadThumb(asset).catch(() => {});
  });
  useEffect(() => load(), [asset.path]);
  if (lost)
    return (
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${asset.name} is missing`}
        disabled={finding}
        onPress={onPress}
        style={[styles.tile, styles.lost, { width: size }]}>
        <FileX size={20} color={color.danger} />
        <Text numberOfLines={2} style={styles.lostName}>
          {asset.name}
        </Text>
        <Text style={styles.find}>{finding ? 'Finding…' : 'Find'}</Text>
      </Pressable>
    );
  return (
    <Pressable
      accessibilityRole="checkbox"
      accessibilityState={{ checked: chosen }}
      accessibilityLabel={`${asset.name}${used ? ', in the video' : ''}`}
      accessibilityActions={[{ name: 'preview', label: 'Preview' }]}
      onAccessibilityAction={onLongPress}
      onPress={onPress}
      onLongPress={onLongPress}
      style={[styles.tile, { width: size }, chosen && styles.tileOn]}>
      {thumb && <Image source={{ uri: thumb }} style={StyleSheet.absoluteFill} contentFit="cover" />}
      {asset.kind === 'audio' && (
        <Text numberOfLines={2} style={styles.tileName}>
          {asset.name}
        </Text>
      )}
      <View style={[styles.check, chosen && styles.checkOn]}>{chosen && <Check size={14} color="#fff" strokeWidth={3} />}</View>
      <View style={styles.pills}>
        {asset.kind !== 'image' && (
          <View style={styles.pill}>
            <Text style={styles.pillLabel}>{time(asset.durationUs)}</Text>
          </View>
        )}
        {used && (
          <View style={styles.pill}>
            <Text style={styles.pillLabel}>In video</Text>
          </View>
        )}
      </View>
    </Pressable>
  );
}

function Action({
  Icon,
  label,
  prominent,
  disabled,
  onPress,
}: {
  Icon: LucideIcon;
  label: string;
  prominent?: boolean;
  disabled: boolean;
  onPress: () => void;
}) {
  return (
    <Button
      Icon={Icon}
      label={label}
      kind={prominent ? 'prominent' : 'raised'}
      height={48}
      disabled={disabled}
      onPress={onPress}
      style={styles.action}
    />
  );
}

const styles = StyleSheet.create({
  sheet: { flex: 1, paddingHorizontal: 16, gap: 14, backgroundColor: color.panel },
  header: { marginHorizontal: -16, marginBottom: -14 },
  sources: { flexDirection: 'row', gap: 8 },
  source: { flex: 1, borderRadius: 20, backgroundColor: color.raised, alignItems: 'center', gap: 6, paddingVertical: 14 },
  dimmed: { opacity: 0.4 },
  sourceLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  shared: { gap: 8 },
  sharedTitle: { marginLeft: 8 },
  sharedAll: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  sharedRow: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  sharedTile: { borderRadius: 12, padding: 8, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  sharedImage: { width: '100%', height: '100%' },
  mediaHeader: { flexDirection: 'row', alignItems: 'center', minHeight: 24 },
  more: { width: 34, height: 24, alignItems: 'flex-end', justifyContent: 'center' },
  mediaTitle: { flex: 1, color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  count: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  gridContent: { gap: 8 },
  gridRow: { gap: 8 },
  tile: {
    height: 118,
    borderRadius: 12,
    overflow: 'hidden',
    backgroundColor: color.raised,
    padding: 6,
    justifyContent: 'space-between',
  },
  tileOn: { borderWidth: 2, borderColor: color.accent, padding: 4 },
  tileName: { ...StyleSheet.absoluteFill, padding: 8, paddingTop: 40, color: color.fg, fontFamily: font.medium, fontSize: 12 },
  check: {
    alignSelf: 'flex-end',
    width: 24,
    height: 24,
    borderRadius: 12,
    borderWidth: 1.5,
    borderColor: '#ffffffd9',
    backgroundColor: '#00000040',
    alignItems: 'center',
    justifyContent: 'center',
  },
  checkOn: { backgroundColor: color.accentStrong, borderColor: '#fff' },
  lost: { alignItems: 'center', justifyContent: 'center', gap: 6, backgroundColor: '#3a1513' },
  lostName: { color: color.fg, fontFamily: font.medium, fontSize: 11, textAlign: 'center' },
  find: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  preview: { ...StyleSheet.absoluteFill },
  pills: { marginTop: 'auto', flexDirection: 'row', flexWrap: 'wrap', gap: 4 },
  pill: {
    backgroundColor: '#000000aa',
    borderRadius: 6,
    paddingHorizontal: 6,
    paddingVertical: 2,
  },
  pillLabel: { color: color.fg, fontFamily: font.monoMedium, fontSize: 11 },
  lock: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  hint: {
    height: 44,
    textAlign: 'center',
    textAlignVertical: 'center',
    lineHeight: 44,
    color: color.muted,
    fontFamily: font.regular,
    fontSize: 13,
  },
  actions: { flexDirection: 'row', gap: 8 },
  action: { flex: 1, paddingHorizontal: 12 },
});
