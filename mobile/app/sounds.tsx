import { useRouter } from 'expo-router';
import { Folder, Pause, Play, Plus, Search, WifiOff, X } from 'lucide-react-native';
import { useEffect, useMemo, useState } from 'react';
import { FlatList, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { acceptSnapshot, call, edit, message, runJob, startJob, useEngine } from '../src/engine';
import { stopSound } from '../src/editor/panels/Sound';
import { addAtPlayhead, pickFiles, selections } from '../src/editor/panels/Media';
import { select, useLock } from '../src/editor/state';
import { useOnline } from '../src/settings';
import { color, font, time } from '../src/theme';
import type { Project, Snapshot } from '../src/types';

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

const playhead = () => Math.round(useEngine.getState().transport.tUs);

/** The project's own sounds, each once, as rows. */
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
      provider: !a.credit ? '' : a.credit.source === 'nuzky' ? 'Built in' : a.credit.source[0].toUpperCase() + a.credit.source.slice(1),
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
  const [tab, setTab] = useState<Tab>('effect');
  const [library, setLibrary] = useState<Sound[]>([]);
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState('All');
  const [found, setFound] = useState<{ kind: Tab; sounds: Sound[] } | null>(null);
  const [searching, setSearching] = useState(false);
  const [playing, setPlaying] = useState<{ id: string; job: string } | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const progress = useEngine((s) => (playing ? s.jobs[playing.job] : undefined));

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
    () => ['All', ...new Set(library.filter((s) => s.kind === tab && s.category).map((s) => s.category!))],
    [library, tab],
  );

  if (!project) return null;

  const words = query.trim().toLowerCase();
  const matches = (s: Row) => !words || [s.title, s.author, s.category ?? ''].some((t) => t.toLowerCase().includes(words));
  const rows: Row[] =
    tab === 'project'
      ? projectSounds(project).filter(matches)
      : [
          ...library.filter((s) => s.kind === tab && (category === 'All' || s.category === category) && matches(s)),
          ...(found?.kind === tab ? found.sounds.map((s) => ({ ...s, online: true })) : []),
        ];

  const chooseTab = (next: Tab) => {
    setTab(next);
    setCategory('All');
  };

  const search = async () => {
    if (!words || tab === 'project' || !online) return;
    setSearching(true);
    try {
      const job = await runJob('searchSounds', { query: query.trim(), kind: tab, page: 1 });
      if (job.error) throw new Error(job.error);
      setFound({ kind: tab, sounds: job.result.sounds });
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setSearching(false);
    }
  };

  const play = async (row: Row) => {
    if (playing?.id === row.id) {
      setPlaying(null);
      return stopSound();
    }
    try {
      const job = await startJob('playSound', row.path ? { path: row.path } : { id: row.id });
      setPlaying({ id: row.id, job });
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

  return (
    <View collapsable={false} style={[styles.sheet, { paddingBottom: insets.bottom }]}>
      <View style={styles.header}>
        <Text style={styles.title}>Sounds</Text>
        <Pressable accessibilityRole="button" accessibilityLabel="Close" onPress={() => router.back()} style={styles.close}>
          <X size={16} color={color.muted} />
        </Pressable>
      </View>
      <View accessibilityRole="tablist" style={styles.tabs}>
        {TABS.map(({ value, label }) => (
          <Pressable
            key={value}
            accessibilityRole="tab"
            accessibilityState={{ selected: tab === value }}
            onPress={() => chooseTab(value)}
            style={[styles.tab, tab === value && styles.tabOn]}>
            <Text style={[styles.tabLabel, tab === value && styles.tabLabelOn]}>{label}</Text>
          </Pressable>
        ))}
      </View>
      <View style={styles.search}>
        <Search size={16} color={color.muted} />
        <TextInput
          value={query}
          onChangeText={setQuery}
          onSubmitEditing={search}
          placeholder="Search sounds"
          placeholderTextColor={color.muted}
          returnKeyType="search"
          autoCorrect={false}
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
      {tab !== 'project' && categories.length > 2 && (
        <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.chipList} contentContainerStyle={styles.chips}>
          {categories.map((item) => (
            <Pressable
              key={item}
              accessibilityRole="radio"
              accessibilityState={{ selected: item === category }}
              onPress={() => setCategory(item)}
              style={[styles.chip, item === category && styles.chipOn]}>
              <Text style={[styles.chipLabel, item === category && styles.chipLabelOn]}>{item}</Text>
            </Pressable>
          ))}
        </ScrollView>
      )}
      <FlatList
        data={rows}
        keyExtractor={(r) => r.id}
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={{ paddingBottom: 24 }}
        ListHeaderComponent={
          tab === 'effect' ? undefined : (
            <Pressable
              accessibilityRole="button"
              disabled={!!lock || adding !== null}
              onPress={importFile}
              style={[styles.row, (!!lock || adding !== null) && styles.dimmed]}>
              <View style={styles.play}>
                <Folder size={15} color={color.fg} />
              </View>
              <Text style={styles.rowTitle}>Import from Files</Text>
            </Pressable>
          )
        }
        ListEmptyComponent={
          <Text style={styles.empty}>
            {searching ? 'Searching…' : tab === 'project' ? 'No sounds in this project yet.' : 'No sounds found.'}
          </Text>
        }
        ListFooterComponent={searching && rows.length > 0 ? <Text style={styles.empty}>Searching…</Text> : undefined}
        renderItem={({ item }) => (
          <SoundRow
            row={item}
            playing={playing?.id === item.id}
            progress={playing?.id === item.id ? (progress?.phase === 'Playing' ? (progress.progress ?? 0) : 0) : 0}
            offline={!!item.online && !online}
            addDisabled={!!lock || adding !== null}
            adding={adding === item.id}
            onPlay={() => play(item)}
            onAdd={() => add(item)}
          />
        )}
      />
    </View>
  );
}

const BARS = [4, 8, 12, 6, 14, 10, 5, 9, 13, 7, 4, 11, 6, 3];

function SoundRow({
  row,
  playing,
  progress,
  offline,
  addDisabled,
  adding,
  onPlay,
  onAdd,
}: {
  row: Row;
  playing: boolean;
  progress: number;
  offline: boolean;
  addDisabled: boolean;
  adding: boolean;
  onPlay: () => void;
  onAdd: () => void;
}) {
  const byline = row.provider === 'Built in' ? 'Built in' : [row.author && `by ${row.author}`, row.provider].filter(Boolean).join(' · ');
  return (
    <View style={[styles.row, offline && styles.dimmed]} pointerEvents={offline ? 'none' : 'auto'}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${playing ? 'Stop' : 'Play'} ${row.title}`}
        onPress={onPlay}
        style={[styles.play, playing && styles.playOn]}>
        {playing ? <Pause size={15} color="#000" fill="#000" /> : <Play size={15} color={color.fg} />}
      </Pressable>
      <View style={styles.rowText}>
        <Text numberOfLines={1} style={styles.rowTitle}>
          {row.title}
        </Text>
        {playing ? (
          <View style={styles.wave}>
            {BARS.map((h, i) => (
              <View key={i} style={[styles.bar, { height: h, backgroundColor: i / BARS.length < progress ? color.accent : '#ffffff40' }]} />
            ))}
          </View>
        ) : (
          byline !== '' && (
            <Text numberOfLines={1} style={styles.byline}>
              {byline}
            </Text>
          )
        )}
      </View>
      {row.license === 'by' && (
        <View style={styles.licence}>
          <Text style={styles.licenceLabel}>CC BY</Text>
        </View>
      )}
      {row.durationUs > 0 && <Text style={styles.length}>{time(Math.ceil(row.durationUs / 1e6) * 1e6)}</Text>}
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`Add ${row.title}`}
        disabled={addDisabled}
        onPress={onAdd}
        style={[styles.add, addDisabled && !adding && styles.disabledAdd]}>
        <Plus size={15} color={adding ? color.accent : color.fg} />
      </Pressable>
    </View>
  );
}

const styles = StyleSheet.create({
  sheet: { flex: 1, paddingTop: 22, paddingHorizontal: 16, gap: 14, backgroundColor: color.panel },
  header: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  close: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  tabs: { height: 32, flexDirection: 'row', gap: 2, padding: 2, borderRadius: 9, backgroundColor: color.well },
  tab: { flex: 1, borderRadius: 7, alignItems: 'center', justifyContent: 'center' },
  tabOn: { backgroundColor: color.raised },
  tabLabel: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
  tabLabelOn: { color: color.fg, fontFamily: font.semibold },
  search: {
    height: 38,
    borderRadius: 10,
    backgroundColor: color.raised,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
    paddingHorizontal: 12,
  },
  searchInput: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14, paddingVertical: 0 },
  offline: { flexDirection: 'row', gap: 10, alignItems: 'center', backgroundColor: color.well, borderRadius: 12, padding: 12 },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  lock: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  chipList: { flexGrow: 0, flexShrink: 0, height: 30 },
  chips: { gap: 8 },
  chip: { height: 30, borderRadius: 15, paddingHorizontal: 12, justifyContent: 'center', borderWidth: 1, borderColor: '#ffffff24' },
  chipOn: { backgroundColor: color.fg, borderColor: color.fg },
  chipLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  chipLabelOn: { color: '#000' },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 13, paddingVertical: 16 },
  row: {
    height: 58,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    borderBottomWidth: StyleSheet.hairlineWidth,
    borderBottomColor: '#ffffff1a',
  },
  dimmed: { opacity: 0.35 },
  play: { width: 36, height: 36, borderRadius: 18, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  playOn: { backgroundColor: color.accent },
  rowText: { flex: 1, gap: 2 },
  rowTitle: { color: color.fg, fontFamily: font.medium, fontSize: 14 },
  byline: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  wave: { height: 14, flexDirection: 'row', alignItems: 'center', gap: 2 },
  bar: { width: 2, borderRadius: 1 },
  licence: { borderRadius: 5, borderWidth: 1, borderColor: '#ffffff24', paddingHorizontal: 6, paddingVertical: 2 },
  licenceLabel: { color: color.muted, fontFamily: font.semibold, fontSize: 10 },
  length: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  add: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  disabledAdd: { opacity: 0.4 },
});
