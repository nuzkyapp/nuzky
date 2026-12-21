import { Image } from 'expo-image';
import { useLocalSearchParams, useRouter } from 'expo-router';
import { Check, Folder, Images, Layers, Plus, Replace, type LucideIcon } from 'lucide-react-native';
import { useEffect, useEffectEvent, useState } from 'react';
import { ActivityIndicator, FlatList, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { ImportProgress } from '../src/components/ProgressRow';
import { message, useEngine } from '../src/engine';
import {
  addAtPlayhead,
  addOverlays,
  loadThumb,
  pickFiles,
  pickPhotos,
  picking,
  replaceClip,
  useThumbs,
  type Asset,
} from '../src/editor/panels/Media';
import { clipKind, select, useEditor, useLock } from '../src/editor/state';
import { color, font, gallery, timecode } from '../src/theme';
import { Button, SheetHeader } from '../src/ui';

export default function AddMedia() {
  const router = useRouter();
  const as = useLocalSearchParams<{ as?: string }>().as;
  const asOverlay = as === 'overlay';
  const asReplace = as === 'replace';
  const insets = useSafeAreaInsets();
  const { width } = useWindowDimensions();
  const project = useEngine((s) => s.snapshot?.project);
  const selection = useEditor((s) => s.selection);
  const lock = useLock();
  const [picked, setPicked] = useState<Asset[]>([]);
  const [chosen, setChosen] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const progress = picking((s) => s.progress);
  useEffect(() => () => picking.getState().running?.stop(), []);
  const tile = (width - 32 - 16) / 3;

  if (!project) return null;
  const items = [...picked, ...project.assets.filter((a) => a.kind !== 'audio').reverse()];
  const media = items.filter((a, i) => items.findIndex((b) => b.id === a.id) === i);
  const chosenAssets = chosen.map((id) => media.find((a) => a.id === id)).filter((a): a is Asset => !!a);
  const target = selection && project.tracks.find((t) => t.id === selection.trackId);
  const canReplace = !!target && ['video', 'overlay'].includes(clipKind(target));
  const replaceable = canReplace && chosenAssets.length === 1 && chosenAssets[0].kind !== 'audio';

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

  const fromSource = (pick: () => Promise<Asset[]>) =>
    run(async () => {
      const assets = await pick();
      if (assets.length === 0) return;
      setPicked((all) => [...assets, ...all]);
      setChosen(assets.map((a) => a.id));
    });

  const place = (work: () => Promise<{ trackId: string; clipId: string }[]>, selectAdded: boolean) =>
    run(async () => {
      const added = await work();
      router.back();
      if (selectAdded && added[0]) select(added[0]);
    });
  const playhead = () => useEngine.getState().transport.tUs;

  return (
    <View collapsable={false} style={[styles.sheet, { paddingBottom: insets.bottom + 16 }]}>
      <View style={styles.header}>
        <SheetHeader title={asReplace && canReplace ? 'Replace clip' : 'Add media'} grabber={false} onClose={() => router.back()} />
      </View>
      <View style={styles.sources}>
        <Source Icon={Images} label={gallery} disabled={busy} onPress={() => fromSource(pickPhotos)} />
        <Source Icon={Folder} label="Files" disabled={busy} onPress={() => fromSource(pickFiles)} />
      </View>
      <View style={styles.mediaHeader}>
        <Text style={styles.mediaTitle}>In this project</Text>
        <Text style={styles.count}>
          {media.length} {media.length === 1 ? 'item' : 'items'}
        </Text>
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
            onPress={() => setChosen((all) => (all.includes(asset.id) ? all.filter((id) => id !== asset.id) : [...all, asset.id]))}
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
            onPress={() => place(() => addAtPlayhead(project, chosenAssets, playhead()), false)}
          />
          <Action
            Icon={Layers}
            label="Overlay"
            prominent={asOverlay}
            disabled={busy || !!lock || !chosenAssets.some((a) => a.kind !== 'audio')}
            onPress={() => place(() => addOverlays(project, chosenAssets, playhead()), true)}
          />
          {canReplace && (
            <Action
              Icon={Replace}
              label="Replace"
              prominent={asReplace}
              disabled={busy || !!lock || !replaceable}
              onPress={() => place(() => replaceClip(project, selection!, chosenAssets[0]), false)}
            />
          )}
        </View>
      )}
      {busy && !progress && <ActivityIndicator style={StyleSheet.absoluteFill} color={color.fg} />}
    </View>
  );
}

function Source({ Icon, label, disabled, onPress }: { Icon: LucideIcon; label: string; disabled: boolean; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" disabled={disabled} onPress={onPress} style={styles.source}>
      <Icon size={22} color={color.fg} />
      <Text style={styles.sourceLabel}>{label}</Text>
    </Pressable>
  );
}

function Tile({ asset, size, chosen, onPress }: { asset: Asset; size: number; chosen: boolean; onPress: () => void }) {
  const thumb = useThumbs((s) => s[asset.path]);
  const load = useEffectEvent(() => {
    if (asset.kind !== 'audio') loadThumb(asset).catch(() => {});
  });
  useEffect(() => load(), [asset.path]);
  return (
    <Pressable
      accessibilityRole="checkbox"
      accessibilityState={{ checked: chosen }}
      accessibilityLabel={asset.name}
      onPress={onPress}
      style={[styles.tile, { width: size }, chosen && styles.tileOn]}>
      {thumb && <Image source={{ uri: thumb }} style={StyleSheet.absoluteFill} contentFit="cover" />}
      {asset.kind === 'audio' && (
        <Text numberOfLines={2} style={styles.tileName}>
          {asset.name}
        </Text>
      )}
      <View style={[styles.check, chosen && styles.checkOn]}>{chosen && <Check size={14} color="#fff" strokeWidth={3} />}</View>
      {asset.kind !== 'image' && (
        <View style={styles.pill}>
          <Text style={styles.pillLabel}>{timecode(asset.durationUs, false)}</Text>
        </View>
      )}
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
  sourceLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  mediaHeader: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  mediaTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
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
  pill: {
    marginTop: 'auto',
    alignSelf: 'flex-start',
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
