import { useRouter } from 'expo-router';
import { Folder, Pause, Play, Plus, Search, WifiOff } from 'lucide-react-native';
import { useEffect, useMemo, useState } from 'react';
import { ActivityIndicator, FlatList, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { acceptSnapshot, call, edit, message, runJob, startJob, useEngine } from '../src/engine';
import { stopSound } from '../src/editor/panels/Sound';
import { addAtPlayhead, pickFiles, selections } from '../src/editor/panels/Media';
import { select, useLock } from '../src/editor/state';
import { useOnline } from '../src/settings';
import { color, font, liquidGlass, time } from '../src/theme';
import type { Project, Snapshot } from '../src/types';
import { Segmented, SheetHeader } from '../src/ui';

type Sound = {
  id: string;
  kind: 'music' | 'effect';
  title: string;
  author: string;
  durationUs: number;
  license: 'cc0' | 'by' | null;
  provider: string;
  category?: string | null;
};

/** A row of the list: a sound of the library, or one the project has, played from its file. */
type Row = Sound & { online?: boolean; path?: string; assetId?: string };

type Tab = 'project' | 'music' | 'effect';
const TABS: { value: Tab; label: string }[] = [
  { value: 'project', label: 'In project' },
  { value: 'music', label: 'Music' },
  { value: 'effect', label: 'Sound effects' },
];

const MOODS = ['Upbeat', 'Cinematic', 'Lo-fi'];
const SHORT = 'Under 1 min';

const playhead = () => Math.round(useEngine.getState().transport.tUs);
const isMood = (word: string) => MOODS.some((m) => m.toLowerCase() === word);

function projectSounds(project: Project): Row[] {
  return project.assets
    .filter((a) => a.kind === 'audio')
    .map((a) => ({
      id: `asset:${a.id}`,
      kind: 'music',
      title: a.credit?.title ?? a.name,
      author: a.credit?.author ?? '',
      durationUs: a.durationUs,
      license: a.credit?.license ?? null,
      provider: '',
      path: a.path,
      assetId: a.id,
    }));
}

export default function Sounds() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const project = useEngine((s) => s.snapshot?.project);
  const lock = useLock();
  const { online } = useOnline();
  const [tab, setTab] = useState<Tab>('music');
  const [library, setLibrary] = useState<Sound[]>([]);
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<string | null>(null);
  const [short, setShort] = useState(false);
  const [found, setFound] = useState<{ kind: Tab; sounds: Sound[] } | null>(null);
  const [searching, setSearching] = useState(false);
  const [playing, setPlaying] = useState<{ id: string; job: string } | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const progress = useEngine((s) => (playing ? s.jobs[playing.job] : undefined));
  const addJob = useEngine((s) => (adding ? Object.values(s.jobs).filter((j) => j.kind === 'soundAdd' && !j.done).at(-1) : undefined));

  useEffect(() => {
    call<Sound[]>('sounds')
      .then(setLibrary)
      .catch((e) => useEngine.setState({ error: message(e) }));
    call('pause').catch(() => {});
    return () => void stopSound();
  }, []);

  useEffect(() => {
    if (progress?.done) setPlaying(null);
  }, [progress?.done]);

  const categories = useMemo(
    () => [...new Set(library.filter((s) => s.kind === 'effect' && s.category).map((s) => s.category!))],
    [library],
  );

  if (!project) return null;

  const typed = query.trim().toLowerCase();
  const words = typed.split(/\s+/).filter(Boolean);
  const mood = MOODS.find((m) => words.includes(m.toLowerCase())) ?? null;
  const matches = (s: Row) => !typed || [s.title, s.author, s.category ?? ''].some((t) => t.toLowerCase().includes(typed));
  const fits = (s: Row) => !short || tab !== 'music' || (s.durationUs > 0 && s.durationUs < 60e6);
  const rows: Row[] = (
    tab === 'project'
      ? projectSounds(project).filter(matches)
      : [
          ...library.filter((s) => s.kind === tab && (!category || tab !== 'effect' || s.category === category) && matches(s)),
          ...(found?.kind === tab ? found.sounds.map((s) => ({ ...s, online: true })) : []),
        ]
  ).filter(fits);

  const chooseTab = (next: Tab) => {
    setTab(next);
    setCategory(null);
  };

  const search = async (text = query) => {
    const terms = text.trim();
    if (tab === 'project' || !online) return;
    if (!terms) return setFound(null);
    setSearching(true);
    try {
      const job = await runJob('searchSounds', { query: terms, kind: tab, page: 1 });
      if (job.error) throw new Error(job.error);
      setFound({ kind: tab, sounds: job.result.sounds });
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setSearching(false);
    }
  };

  const chooseMood = (next: string) => {
    const rest = words.filter((w) => !isMood(w));
    const text = (next === mood ? rest : [next.toLowerCase(), ...rest]).join(' ');
    setQuery(text);
    search(text);
  };

  const play = async (row: Row) => {
    if (playing?.id === row.id) {
      setPlaying(null);
      return stopSound();
    }
    try {
      const job = await startJob('playSound', row.path ? { path: row.path } : { id: row.id });
      setPlaying({ id: row.id, job });
      setChosen(row.id);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    }
  };

  const importFile = async () => {
    setAdding('files');
    try {
      const picked = await pickFiles();
      const sounds = picked.filter((a) => a.kind === 'audio');
      if (picked.length > sounds.length) useEngine.setState({ error: 'Choose a sound file, such as MP3, M4A or WAV.' });
      if (sounds.length === 0) return setAdding(null);
      const added = await addAtPlayhead(project, sounds, playhead());
      router.back();
      if (added[0]) select(added[0]);
    } catch (e) {
      useEngine.setState({ error: message(e) });
      setAdding(null);
    }
  };

  const add = async (row: Row) => {
    setAdding(row.id);
    try {
      let after: Snapshot;
      if (row.assetId) {
        after = await edit([{ type: 'addClip', assetId: row.assetId, startUs: playhead(), trackId: null }]);
      } else {
        const epoch = useEngine.getState().snapshot?.sessionEpoch;
        const job = await runJob('addSound', { id: row.id, startUs: playhead(), epoch });
        if (job.error) throw new Error(job.error);
        after = job.result;
        acceptSnapshot(after);
      }
      router.back();
      const added = selections(after.project, after.select);
      if (added[0]) select(added[0]);
    } catch (e) {
      useEngine.setState({ error: message(e) });
      setAdding(null);
    }
  };

  const chips: { label: string; on: boolean; onPress: () => void }[] =
    tab === 'music'
      ? [
          ...MOODS.map((m) => ({ label: m, on: m === mood, onPress: () => chooseMood(m) })),
          { label: SHORT, on: short, onPress: () => setShort(!short) },
        ]
      : tab === 'effect'
        ? categories.map((c) => ({ label: c, on: c === category, onPress: () => setCategory(c === category ? null : c) }))
        : [];

  return (
    <View collapsable={false} style={styles.sheet}>
      <SheetHeader title="Sounds" grabber={false} onClose={() => router.back()} />
      <View style={styles.controls}>
        <Segmented
          options={TABS}
          value={tab}
          onChange={chooseTab}
          label="Sounds"
          fill
          style={styles.tabs}
          segmentStyle={styles.tab}
          onStyle={styles.tabOn}
        />
        <View style={styles.search}>
          <Search size={16} color={color.subtle} />
          <TextInput
            value={query}
            onChangeText={setQuery}
            onSubmitEditing={() => search()}
            placeholder="Search sounds"
            placeholderTextColor={color.muted}
            returnKeyType="search"
            autoCorrect={false}
            autoCapitalize="none"
            style={styles.searchInput}
          />
        </View>
        {!online && tab !== 'project' && (
          <View style={styles.offline}>
            <WifiOff size={16} color={color.muted} />
            <Text style={styles.offlineText}>Built-in sounds work offline. Connect to search Openverse.</Text>
          </View>
        )}
        {lock && <Text style={styles.lock}>{lock}</Text>}
        {chips.length > 0 && (
          <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.chipList} contentContainerStyle={styles.chips}>
            {chips.map((chip) => (
              <Pressable
                key={chip.label}
                accessibilityRole="checkbox"
                accessibilityState={{ checked: chip.on }}
                onPress={chip.onPress}
                style={[styles.chip, chip.on && styles.chipOn]}>
                <Text style={[styles.chipLabel, chip.on && styles.chipLabelOn]}>{chip.label}</Text>
              </Pressable>
            ))}
          </ScrollView>
        )}
      </View>
      <FlatList
        data={rows}
        keyExtractor={(r) => r.id}
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={[styles.list, { paddingBottom: insets.bottom + 16 }]}
        ListHeaderComponent={
          tab === 'project' ? (
            <Pressable
              accessibilityRole="button"
              accessibilityHint={lock ?? undefined}
              disabled={!!lock || adding !== null}
              onPress={importFile}
              style={[styles.row, styles.top, (!!lock || adding !== null) && styles.dimmed]}>
              <View style={styles.play}>
                <Folder size={16} color="#fff" />
              </View>
              <Text style={styles.rowTitle}>Import from Files</Text>
            </Pressable>
          ) : undefined
        }
        ListEmptyComponent={
          <Text style={styles.empty}>
            {searching ? 'Searching…' : tab === 'project' ? 'No sounds in this project yet.' : 'No sounds found.'}
          </Text>
        }
        ListFooterComponent={searching && rows.length > 0 ? <Text style={styles.empty}>Searching…</Text> : undefined}
        renderItem={({ item }) => {
          const on = playing?.id === item.id;
          return (
            <SoundRow
              row={item}
              playing={on}
              chosen={chosen === item.id}
              loading={on && progress?.phase === 'Downloading'}
              progress={on && progress?.phase === 'Playing' ? (progress.progress ?? 0) : 0}
              offline={!!item.online && !online}
              lock={lock}
              busy={adding !== null}
              adding={adding === item.id ? (addJob?.phase === 'Downloading' ? (addJob.progress ?? 0) : -1) : null}
              onPlay={() => play(item)}
              onAdd={() => add(item)}
            />
          );
        }}
      />
    </View>
  );
}

function SoundRow({
  row,
  playing,
  chosen,
  loading,
  progress,
  offline,
  lock,
  busy,
  adding,
  onPlay,
  onAdd,
}: {
  row: Row;
  playing: boolean;
  chosen: boolean;
  loading: boolean;
  progress: number;
  offline: boolean;
  lock: string | null;
  busy: boolean;
  adding: number | null;
  onPlay: () => void;
  onAdd: () => void;
}) {
  const licence = row.license === 'by' ? 'CC BY' : row.license === 'cc0' ? 'CC0' : '';
  const byline = [licence, row.author].filter(Boolean).join(' · ');
  const length = row.durationUs > 0 ? time(Math.ceil(row.durationUs / 1e6) * 1e6) : '';
  return (
    <View style={[styles.row, playing && styles.rowOn, offline && styles.dimmed]} pointerEvents={offline ? 'none' : 'auto'}>
      <View style={styles.top}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`${playing ? 'Stop' : 'Play'} ${row.title}`}
          onPress={onPlay}
          hitSlop={4}
          style={[styles.play, playing && styles.playOn]}>
          {loading ? (
            <ActivityIndicator size="small" color="#fff" />
          ) : playing ? (
            <Pause size={16} color="#fff" />
          ) : (
            <Play size={16} color="#fff" />
          )}
        </Pressable>
        <Pressable accessibilityElementsHidden importantForAccessibility="no" onPress={onPlay} style={styles.rowText}>
          <Text numberOfLines={1} style={styles.rowTitle}>
            {row.title}
          </Text>
          {byline !== '' && (
            <Text numberOfLines={1} style={styles.byline}>
              {byline}
            </Text>
          )}
        </Pressable>
        {length !== '' && <Text style={styles.length}>{length}</Text>}
        {(playing || chosen) && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`Add ${row.title}`}
            accessibilityHint={lock ?? undefined}
            accessibilityState={{ disabled: !!lock || busy, busy: adding !== null }}
            disabled={!!lock || busy}
            onPress={onAdd}
            style={[styles.add, !!lock && styles.dimmed]}>
            {adding === null ? (
              <>
                <Plus size={14} color="#000" />
                <Text style={styles.addLabel}>Add</Text>
              </>
            ) : adding >= 0 ? (
              <Text style={styles.addLabel}>{Math.round(adding * 100)}%</Text>
            ) : (
              <ActivityIndicator size="small" color="#000" />
            )}
          </Pressable>
        )}
      </View>
      {playing && <Playback row={row} progress={progress} />}
    </View>
  );
}

const BAR = 3;
const PITCH = 5.4;
const WAVE = 28;

function Playback({ row, progress }: { row: Row; progress: number }) {
  const [width, setWidth] = useState(0);
  const peaks = usePeaks(row.assetId);
  const bars = Math.floor((width + PITCH - BAR) / PITCH);
  const level = (i: number) => {
    if (!peaks?.length) return 0;
    const from = Math.floor((i / bars) * peaks.length);
    const to = Math.max(from + 1, Math.floor(((i + 1) / bars) * peaks.length));
    let loudest = 0;
    for (let k = from; k < to && k < peaks.length; k++) loudest = Math.max(loudest, peaks[k]);
    return Math.sqrt(loudest / 255);
  };
  return (
    <View style={styles.playback}>
      <View style={styles.wave} onLayout={(e) => setWidth(e.nativeEvent.layout.width)}>
        {peaks?.length ? (
          <View style={styles.bars}>
            {Array.from({ length: Math.max(0, bars) }, (_, i) => (
              <View
                key={i}
                style={[
                  styles.bar,
                  { height: Math.max(3, level(i) * 24), backgroundColor: (i + 0.5) / bars <= progress ? color.accent : '#ffffff40' },
                ]}
              />
            ))}
          </View>
        ) : (
          <View style={styles.track}>
            <View style={[styles.trackPlayed, { width: `${progress * 100}%` }]} />
          </View>
        )}
        {width > 0 && <View style={[styles.position, { left: Math.min(width - 2, progress * width) }]} />}
      </View>
      <View style={styles.times}>
        <Text style={styles.elapsed}>{time(progress * row.durationUs)}</Text>
        <Text style={styles.total}>{time(Math.ceil(row.durationUs / 1e6) * 1e6)}</Text>
      </View>
    </View>
  );
}

function usePeaks(assetId: string | undefined) {
  const [peaks, setPeaks] = useState<number[] | null>(null);
  useEffect(() => {
    setPeaks(null);
    if (!assetId) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = () =>
      call<{ peaks: number[]; complete: boolean }>('peaks', { assetId })
        .then((p) => {
          if (!alive) return;
          setPeaks(p.peaks);
          if (!p.complete) timer = setTimeout(load, 1000);
        })
        .catch(() => {});
    load();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [assetId]);
  return peaks;
}

const styles = StyleSheet.create({
  sheet: { flex: 1, backgroundColor: liquidGlass ? '#1c1c1fe6' : color.panel },
  controls: { paddingHorizontal: 16, paddingBottom: 12, gap: 12 },
  tabs: { backgroundColor: '#ffffff14' },
  tab: { height: 32 },
  tabOn: { backgroundColor: '#ffffff2e', borderColor: 'transparent' },
  search: {
    height: 38,
    borderRadius: 12,
    backgroundColor: '#ffffff14',
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
    paddingHorizontal: 12,
  },
  searchInput: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15, paddingVertical: 0 },
  offline: { flexDirection: 'row', gap: 10, alignItems: 'center', backgroundColor: color.well, borderRadius: 12, padding: 12 },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  lock: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  chipList: { flexGrow: 0, flexShrink: 0, height: 30, marginHorizontal: -16 },
  chips: { gap: 8, paddingHorizontal: 16 },
  chip: { height: 30, borderRadius: 15, paddingHorizontal: 12, justifyContent: 'center', backgroundColor: '#ffffff14' },
  chipOn: { backgroundColor: color.fg },
  chipLabel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  chipLabelOn: { color: '#000' },
  list: { paddingHorizontal: 8 },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 13, paddingVertical: 16, paddingHorizontal: 8 },
  row: { borderRadius: 16, paddingVertical: 10, paddingHorizontal: 8, gap: 8 },
  rowOn: { backgroundColor: '#ffffff12' },
  top: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  dimmed: { opacity: 0.35 },
  play: { width: 36, height: 36, borderRadius: 18, backgroundColor: '#ffffff14', alignItems: 'center', justifyContent: 'center' },
  playOn: { backgroundColor: color.accentStrong },
  rowText: { flex: 1, gap: 2 },
  rowTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  byline: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  length: { color: color.fg, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  add: {
    height: 32,
    minWidth: 72,
    borderRadius: 16,
    paddingHorizontal: 14,
    backgroundColor: color.fg,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 4,
  },
  addLabel: { color: '#000', fontFamily: font.semibold, fontSize: 13, fontVariant: ['tabular-nums'] },
  playback: { gap: 8 },
  wave: { height: WAVE, justifyContent: 'center' },
  bars: { height: WAVE, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  bar: { width: BAR, borderRadius: 1.5 },
  track: { height: 4, borderRadius: 2, backgroundColor: '#ffffff40', overflow: 'hidden' },
  trackPlayed: { height: 4, backgroundColor: color.accent },
  position: { position: 'absolute', top: -2, width: 2, height: 32, borderRadius: 1, backgroundColor: '#fff' },
  times: { flexDirection: 'row', justifyContent: 'space-between' },
  elapsed: { color: color.muted, fontFamily: font.medium, fontSize: 11, fontVariant: ['tabular-nums'] },
  total: { color: color.subtle, fontFamily: font.medium, fontSize: 11, fontVariant: ['tabular-nums'] },
});
