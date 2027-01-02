import { Image } from 'expo-image';
import { useRouter } from 'expo-router';
import { AudioLines, Images, LayoutTemplate, Scan, X } from 'lucide-react-native';
import { useEffect, useRef, useState, type ComponentRef } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { FILTERS, LibraryGrid, fromAsset, usePhotoLibrary, type Pick } from '../src/components/PhotoLibrary';
import { ImportProgress } from '../src/components/ProgressRow';
import { probe } from '../src/editor/panels/Media';
import { createProject, leaveWork, message, useEngine } from '../src/engine';
import { inShownTeam } from '../src/teams';
import { Import, Stopped, type Progress } from '../src/importMedia';
import { discardProject, joinShownCollection } from '../src/library';
import { FIXED_TEXT, color, font, time } from '../src/theme';
import { Button, GlassButton, NavBar, Segmented } from '../src/ui';

const FORMATS = [
  { value: '9:16', shape: { width: 9, height: 15 } },
  { value: '16:9', shape: { width: 15, height: 9 } },
  { value: '1:1', shape: { width: 12, height: 12 } },
  { value: 'original', label: 'Original' },
] as const;
/** How long the project gets: its videos and photos one after another, with the sounds under them from the start. */
function lengthOf(picks: Pick[]) {
  const shown = picks.filter((pick) => pick.kind !== 'audio');
  return shown.length > 0
    ? shown.reduce((sum, pick) => sum + pick.durationUs, 0)
    : picks.reduce((longest, pick) => Math.max(longest, pick.durationUs), 0);
}

/** The import that runs, those whose files wait in Nuzky's folder for the project, and whether the screen was closed. */
const NO_FILES = () => ({ running: null as Import | null, waiting: [] as Import[], closed: false });

export default function NewProject() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { width, fontScale } = useWindowDimensions();
  const [filter, setFilter] = useState<(typeof FILTERS)[number]>('All');
  const [chosen, setChosen] = useState<Pick[]>([]);
  const [format, setFormat] = useState<string>('9:16');
  const [progress, setProgress] = useState<Progress | null>(null);
  const [creating, setCreating] = useState(false);
  /** A picker is open, or still getting what was picked in it. */
  const [picking, setPicking] = useState(false);
  const library = usePhotoLibrary(filter);
  const { sees } = library;
  const files = useRef(NO_FILES()).current;
  const strip = useRef<ComponentRef<typeof ScrollView>>(null);
  const stripWidth = useRef(0);
  const narrow = width < 390 || fontScale > 1;
  const busy = creating || picking || progress !== null;

  useEffect(() => {
    files.closed = false;
    return () => {
      files.closed = true;
      files.running?.stop();
      for (const waiting of files.waiting) waiting.discard();
    };
  }, [files]);

  const toggle = (pick: Pick) =>
    setChosen((all) => (all.some((x) => x.key === pick.key) ? all.filter((x) => x.key !== pick.key) : [...all, pick]));

  /** Lets `copy` bring files in with the button as its progress; answers their paths, or `null` when it was stopped or failed. */
  const bringIn = async (copy: (running: Import) => Promise<string[]>) => {
    const running = new Import();
    files.running = running;
    try {
      const paths = await copy(running);
      if (files.closed) throw new Stopped();
      files.waiting.push(running);
      return paths;
    } catch (e) {
      running.discard();
      if (!(e instanceof Stopped)) useEngine.setState({ error: message(e) });
      return null;
    } finally {
      files.running = null;
      setProgress(null);
    }
  };

  const addFiles = async (from: 'pickPhotos' | 'pickFiles') => {
    if (busy) return;
    setPicking(true);
    try {
      const paths = await bringIn((running) => running[from](setProgress));
      if (!paths?.length) return;
      const picks = await Promise.all((await probe(paths)).map(fromAsset));
      setChosen((all) => [...all, ...picks]);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setPicking(false);
    }
  };

  const create = async () => {
    if (busy) return;
    setCreating(true);
    try {
      await leaveWork();
    } catch {
      return setCreating(false);
    }
    const copied = chosen.filter((pick) => !pick.path);
    const copies =
      copied.length > 0
        ? await bringIn((running) =>
            running.run(
              copied.map((pick) => pick.source),
              setProgress,
            ),
          )
        : [];
    if (!copies) return setCreating(false);
    try {
      const { path } = await createProject(
        chosen.map((pick) => pick.path ?? copies[copied.indexOf(pick)]),
        format,
        inShownTeam(),
      );
      if (files.closed) return await discardProject(path);
      if (copies.length > 0) probe(copies).catch(() => {});
      for (const waiting of files.waiting.splice(0)) waiting.done();
      await joinShownCollection(path).catch((e) => useEngine.setState({ error: message(e) }));
      router.dismiss();
      router.navigate('/editor');
    } catch (e) {
      if (files.closed) return;
      useEngine.setState({ error: message(e) });
      setCreating(false);
    }
  };

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={X} label="Close" onPress={() => router.back()} />}
        title="New project"
        subtitle={sees ? library.title : undefined}
        right={sees ? <GlassButton Icon={Images} label="Choose an album" onPress={library.chooseAlbum} /> : undefined}
      />
      {chosen.length === 0 && (
        <Pressable accessibilityRole="button" disabled={busy} onPress={() => router.replace('/templates')} style={styles.template}>
          <LayoutTemplate size={18} color={color.fg} />
          <Text style={styles.templateLabel}>Start from a template</Text>
        </Pressable>
      )}
      {sees && (
        <View style={styles.filterWrap}>
          <Segmented
            label="Show"
            fill
            value={filter}
            options={FILTERS.map((name) => ({ value: name, label: name }))}
            onChange={setFilter}
            style={styles.filter}
            segmentStyle={styles.filterSegment}
          />
        </View>
      )}
      <LibraryGrid
        library={library}
        busy={busy}
        orderOf={(key) => chosen.findIndex((x) => x.key === key)}
        onPick={toggle}
        onFiles={() => addFiles('pickFiles')}
        onPhotos={() => addFiles('pickPhotos')}
      />
      <View style={[styles.panel, { paddingBottom: Math.max(insets.bottom, 20) }]}>
        {chosen.length > 0 && (
          <View style={styles.strip}>
            <ScrollView
              ref={strip}
              horizontal
              showsHorizontalScrollIndicator={false}
              onContentSizeChange={(width) => {
                if (width > stripWidth.current) strip.current?.scrollToEnd({ animated: true });
                stripWidth.current = width;
              }}
              style={styles.flex}
              contentContainerStyle={styles.thumbs}>
              {chosen.map((pick, i) => (
                <Pressable
                  key={pick.key}
                  accessibilityRole="button"
                  accessibilityLabel={`Remove clip ${i + 1}`}
                  disabled={busy}
                  onPress={() => toggle(pick)}
                  style={styles.thumb}>
                  {pick.picture ? (
                    <Image source={{ uri: pick.picture }} style={StyleSheet.absoluteFill} contentFit="cover" recyclingKey={pick.key} />
                  ) : (
                    <View style={styles.sound}>
                      <AudioLines size={18} color={color.fg} />
                    </View>
                  )}
                  <Text style={styles.thumbOrder}>{i + 1}</Text>
                </Pressable>
              ))}
            </ScrollView>
            <View style={styles.total}>
              <Text style={styles.totalLength}>{time(lengthOf(chosen))}</Text>
              <Text style={styles.totalCount}>{chosen.length === 1 ? '1 clip' : `${chosen.length} clips`}</Text>
            </View>
          </View>
        )}
        <View style={styles.formatRow}>
          <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.formatLabel}>Format</Text>
          <Segmented
            label="Format"
            value={format}
            disabled={busy}
            options={FORMATS.map((f) => ({
              value: f.value,
              label: 'label' in f ? f.label : f.value,
              icon: (on: boolean) =>
                'shape' in f ? (
                  <View style={[styles.shape, f.shape, { borderColor: on ? color.fg : color.subtle }]} />
                ) : (
                  <Scan size={15} strokeWidth={1.5} absoluteStrokeWidth color={on ? color.fg : color.subtle} />
                ),
            }))}
            onChange={setFormat}
            style={styles.formats}
            segmentStyle={[styles.formatSegment, narrow && styles.formatNarrow]}
          />
        </View>
        {progress ? (
          <ImportProgress progress={progress} onCancel={() => files.running?.stop()} />
        ) : (
          <Button label={creating ? 'Creating…' : picking ? 'Getting them…' : 'Create project'} disabled={busy} onPress={create} />
        )}
      </View>
    </View>
  );
}

const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  flex: { flex: 1 },
  sound: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center' },
  template: {
    minHeight: 44,
    marginHorizontal: 16,
    marginTop: 4,
    marginBottom: 8,
    paddingHorizontal: 14,
    borderRadius: 14,
    backgroundColor: color.panel,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
  },
  templateLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  filterWrap: { paddingTop: 4, paddingHorizontal: 16, paddingBottom: 12 },
  filter: { height: 36, borderRadius: 18, gap: 0 },
  filterSegment: { borderRadius: 15 },
  panel: {
    backgroundColor: color.panel,
    borderTopLeftRadius: 28,
    borderTopRightRadius: 28,
    borderTopWidth: 1,
    borderColor: color.hairline,
    paddingTop: 16,
    paddingHorizontal: 20,
    gap: 16,
  },
  strip: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  thumbs: { gap: 8 },
  thumb: {
    width: 40,
    height: 52,
    borderRadius: 8,
    overflow: 'hidden',
    backgroundColor: color.raised,
    justifyContent: 'flex-end',
    padding: 4,
  },
  thumbOrder: {
    color: '#fff',
    fontFamily: font.bold,
    fontSize: 11,
    textShadowColor: '#000000b0',
    textShadowOffset: { width: 0, height: 1 },
    textShadowRadius: 4,
  },
  total: { alignItems: 'flex-end', gap: 1 },
  totalLength: { color: color.fg, fontFamily: font.bold, fontSize: 20, letterSpacing: -0.3, ...tabular },
  totalCount: { color: color.muted, fontFamily: font.medium, fontSize: 12, ...tabular },
  formatRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 8 },
  formatLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  formats: { borderRadius: 16 },
  formatSegment: { borderRadius: 13 },
  formatNarrow: { paddingHorizontal: 8 },
  shape: { borderWidth: 1.5, borderRadius: 2 },
});
