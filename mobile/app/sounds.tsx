import { useFocusEffect, useLocalSearchParams, useRouter } from 'expo-router';
import {
  Check,
  ChevronRight,
  CircleAlert,
  Copy,
  Ellipsis,
  ExternalLink,
  FileX,
  Folder,
  FolderPlus,
  Globe,
  Languages,
  Mic,
  Pause,
  Play,
  Plus,
  Replace,
  Search,
  SlidersHorizontal,
  Sparkles,
  Square,
  WifiOff,
} from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ActivityIndicator,
  Keyboard,
  Linking,
  Pressable,
  SectionList,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInputInstance,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { heardUs, soundStart } from '../../src/lib/soundPlace';
import { formatDuration } from '../../src/lib/time';
import type { Sound, SoundImport, SoundKind, SoundPage, SoundSettings } from '../../src/lib/types';
import { creditsNeeded, librarySounds } from '../../src/lib/usage';
import { showActionSheet } from '../src/ActionSheet';
import { Elapsed } from '../src/components/Elapsed';
import { useReported } from '../src/components/ReportAnswer';
import { copyCredits } from '../src/credits';
import { acceptLate, result, call, edit, fail, message, startJob, useEngine, waitJob } from '../src/engine';
import { Import, Stopped, type Progress } from '../src/importMedia';
import { say, sayWhy } from '../src/Messages';
import { findLost, useFinding } from '../src/editor/missing';
import { stopSound } from '../src/editor/panels/Sound';
import { importAssets, pickFiles, removeAssets, removeLabel, selections, type Asset } from '../src/editor/panels/Media';
import { loadPeaks, usePeaks } from '../src/editor/panels/Waveform';
import { select, selected, useEditor, useLock } from '../src/editor/state';
import { describe, stopMaking, useMaking } from '../src/makeSound';
import { useOnline } from '../src/settings';
import { choice, color, field, font, liquidGlass, time } from '../src/theme';
import { WholeRow } from '../src/WholeRow';
import type { Project, Snapshot } from '../src/types';
import { Button, Segmented, SheetHeader } from '../src/ui';

/** A row of the list: a sound of the library, or one the project has, played from its file. */
type Row = Pick<Sound, 'id' | 'title' | 'author' | 'durationUs' | 'license'> & {
  category?: string | null;
  /** What a built-in song feels like. */
  mood?: string | null;
  provider?: string;
  /** Its page at its source, where its licence can be checked. */
  url?: string;
  online?: boolean;
  asset?: Asset;
  missing?: boolean;
};

type Section = { title: string; data: Row[] };

type Tab = 'project' | 'music' | 'effect';
const TABS: { value: Tab; label: string }[] = [
  { value: 'project', label: 'In project' },
  { value: 'music', label: 'Music' },
  { value: 'effect', label: 'Sound effects' },
];

/** The online results of one search; `error` says why its last page did not come. */
type Found = {
  kind: Tab;
  query: string;
  sounds: Sound[];
  page: number;
  more: boolean;
  service: string | null;
  loading: boolean;
  error: string | null;
};

const MOODS = ['Upbeat', 'Cinematic', 'Lofi'];
const SHORT = 'Under 1 min';
/** Each search counts against the service's limit, so typing waits for a pause. */
const PAUSE_MS = 600;

/** Sounds under this length show it in tenths of a second, as most effects would all say 0:01. */
const SHORT_US = 10e6;
const lengthOf = (us: number) => (us < SHORT_US ? formatDuration(us) : time(Math.ceil(us / 1e6) * 1e6));

const isOwn = (row: Row) => row.id.startsWith('own:');
const madeByAi = (row: Row) => /^(openrouter|elevenlabs):/.test(row.id);

const isMood = (word: string) => MOODS.some((m) => m.toLowerCase() === word);

function projectSounds(project: Project, missing: string[]): Row[] {
  return project.assets
    .filter((a) => a.kind === 'audio')
    .map((a) => ({
      id: `asset:${a.id}`,
      title: a.credit?.title ?? a.name,
      author: a.credit?.author ?? '',
      durationUs: a.durationUs,
      license: a.credit?.license ?? null,
      asset: a,
      missing: missing.includes(a.id),
    }));
}

let visits = 0;

export default function Sounds() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const params = useLocalSearchParams<{ as?: string; tab?: Tab }>();
  const asReplace = params.as === 'replace';
  const project = useEngine((s) => s.snapshot?.project);
  const missing = useEngine((s) => s.snapshot?.missing);
  const selection = useEditor((s) => s.selection);
  const lock = useLock();
  const { online } = useOnline();
  const made = useMaking((s) => s.made);
  const finding = useFinding((s) => s.assetId);
  const [tab, setTab] = useState<Tab>(params.tab ?? 'music');
  const [library, setLibrary] = useState<Sound[]>([]);
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<string | null>(null);
  const [short, setShort] = useState(false);
  const [found, setFound] = useState<Found | null>(null);
  const [playing, setPlaying] = useState<{ id: string; job: string } | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [getting, setGetting] = useState<Getting | null>(null);
  const bringing = useRef<Import | null>(null);
  const [adding, setAdding] = useState<{ id: string; job: string | null } | null>(null);
  const progress = useEngine((s) => (playing ? s.jobs[playing.job] : undefined));
  const addJob = useEngine((s) => (adding?.job ? s.jobs[adding.job] : undefined));
  const shown = useRef(true);
  const searches = useRef(0);
  const asked = useRef('');
  const typing = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const freesound = useRef<boolean | null>(null);
  // What is imported and added in one visit is one undo step.
  const [step] = useState(() => `sounds:${++visits}`);

  useEffect(() => {
    call('pause').catch(() => {});
    shown.current = true;
    return () => {
      shown.current = false;
      clearTimeout(typing.current);
      bringing.current?.stop();
      stopSound();
    };
  }, []);

  const readLibrary = () => call<Sound[]>('sounds').then(setLibrary).catch(fail);

  useEffect(() => {
    readLibrary();
    if (made) setChosen(made.id);
  }, [made]);

  useEffect(() => {
    useMaking.setState({ shown: tab === 'project' ? null : tab });
    return () => useMaking.setState({ shown: null });
  }, [tab]);

  useEffect(() => {
    if (!progress?.done) return;
    setPlaying(null);
    if (progress.error && !progress.cancelled) useEngine.setState({ error: message(progress.error) });
  }, [progress]);

  const categories = useMemo(
    () => [...new Set(library.filter((s) => s.kind === 'effect' && s.category).map((s) => s.category!))],
    [library],
  );

  /** Page 1 replaces the results, a later page adds to them. An answer to an older search is dropped. */
  const search = async (text: string, kind = tab, page = 1) => {
    clearTimeout(typing.current);
    const mine = ++searches.current;
    const terms = text.trim();
    asked.current = terms;
    if (kind === 'project' || !online || !terms) return setFound(null);
    const before: Found =
      found && page > 1 ? found : { kind, query: terms, sounds: [], page: 0, more: false, service: null, loading: true, error: null };
    setFound({ ...before, loading: true, error: null });
    try {
      const { sounds, more, service } = await result<SoundPage>('searchSounds', { query: terms, kind, page });
      if (mine === searches.current)
        setFound({ ...before, sounds: [...before.sounds, ...sounds], page, more, service, loading: false, error: null });
    } catch (e) {
      if (mine === searches.current) setFound({ ...before, loading: false, error: message(e) });
    }
  };
  const latest = useRef(search);
  latest.current = search;

  // Effects are searched elsewhere once Where to search says so.
  useFocusEffect(
    useCallback(() => {
      call<SoundSettings>('soundSettings')
        .then((settings) => {
          const now = settings.freesound && settings.hasKey;
          const changed = freesound.current !== null && freesound.current !== now;
          freesound.current = now;
          if (changed && shown.current) latest.current(asked.current);
        })
        .catch(() => {});
    }, []),
  );

  if (!project) return null;

  const item = selected(project, selection);
  const target = asReplace && item?.kind === 'audio' ? item.clip : null;
  const action = target ? 'Replace' : 'Add';
  const typed = query.trim().toLowerCase();
  const words = typed.split(/\s+/).filter(Boolean);
  const mood = MOODS.find((m) => words.includes(m.toLowerCase())) ?? null;
  const matches = (s: Row) => !typed || [s.title, s.author, s.category ?? '', s.mood ?? ''].some((t) => t.toLowerCase().includes(typed));
  const fits = (s: Row) => !short || tab !== 'music' || (s.durationUs > 0 && s.durationUs < 60e6);
  const results = found?.kind === tab ? found : null;
  const justMade: Row | null = made?.kind === tab ? made : null;
  const inTab = library.filter((s) => s.kind === tab && (!category || tab !== 'effect' || s.category === category) && matches(s));
  const own = inTab.filter(isOwn);
  const named = own.length > 0;
  const lists: Section[] =
    tab === 'project'
      ? [{ title: '', data: projectSounds(project, missing ?? []).filter(matches) }]
      : [
          { title: tab === 'music' ? 'Your music' : 'Your sounds', data: own },
          { title: named ? 'Made with AI' : '', data: inTab.filter(madeByAi) },
          { title: named ? 'Built in' : '', data: inTab.filter((s) => !isOwn(s) && !madeByAi(s)) },
          { title: named ? 'Online' : '', data: results?.sounds.map((s) => ({ ...s, online: true })) ?? [] },
        ];
  const listed = lists.map(({ title, data }) => ({ title, data: data.filter((s) => fits(s) && s.id !== justMade?.id) }));
  const sections = [...(justMade ? [{ title: '', data: [justMade] }] : []), ...listed].filter((s) => s.data.length > 0);
  const inProject = librarySounds(project.assets);
  const credits = creditsNeeded(project);

  const chooseTab = (next: Tab) => {
    setTab(next);
    setCategory(null);
    if (typed && next !== 'project') search(query, next);
  };

  const type = (text: string) => {
    useMaking.setState({ made: null });
    setQuery(text);
    clearTimeout(typing.current);
    if (!text.trim()) search('');
    else if (text.trim().length >= 2) typing.current = setTimeout(() => latest.current(text), PAUSE_MS);
  };

  const chooseMood = (next: string) => {
    useMaking.setState({ made: null });
    const rest = words.filter((w) => !isMood(w));
    const text = (next === mood ? rest : [next.toLowerCase(), ...rest]).join(' ');
    setQuery(text);
    search(text);
  };

  const play = async (row: Row) => {
    Keyboard.dismiss();
    if (playing?.id === row.id) {
      setPlaying(null);
      return stopSound();
    }
    setChosen(row.id);
    if (row.missing) return;
    try {
      const job = await startJob('playSound', row.asset ? { path: row.asset.path } : { id: row.id });
      if (shown.current) setPlaying({ id: row.id, job });
      else stopSound();
    } catch (e) {
      useEngine.setState({ error: message(e) });
    }
  };

  /** Keeps sound files in the project, the first of them ready to add. */
  const importFiles = async () => {
    if (lock) return sayWhy(lock);
    setImporting(true);
    try {
      const picked = await pickFiles(['audio/*']);
      const sounds = picked.filter((a) => a.kind === 'audio');
      if (picked.length > sounds.length) {
        useEngine.setState({ error: 'Choose a sound file, such as MP3, M4A or WAV.' });
      }
      if (sounds.length === 0) return;
      await importAssets(sounds, step);
      setChosen(`asset:${sounds[0].id}`);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setImporting(false);
    }
  };

  /** Copies sound files into the library, for this video and every other one. The first of them is ready to add. */
  const addOwn = async (kind: Sound['kind']) => {
    if (bringing.current) return;
    const running = new Import();
    bringing.current = running;
    setGetting({ kind, progress: null });
    try {
      const paths = await running.pickFiles((progress) => shown.current && setGetting({ kind, progress }), ['audio/*']);
      if (paths.length === 0) return;
      const { sounds, failed } = await result<SoundImport>('importSounds', { paths, kind });
      await readLibrary();
      if (sounds[0]) setChosen(sounds[0].id);
      if (failed.length > 0) useEngine.setState({ error: failed.join(' ') });
    } catch (e) {
      if (!(e instanceof Stopped)) useEngine.setState({ error: message(e) });
    } finally {
      running.discard();
      bringing.current = null;
      setGetting(null);
    }
  };

  const removeOwn = (row: Row) => {
    const list = async (listed: boolean) => {
      await call('listOwnSound', { id: row.id, listed });
      await readLibrary();
    };
    const options = ['Remove from your sounds', 'Cancel'];
    showActionSheet({ title: row.title, message: 'Videos that use it keep it.', options, cancelButtonIndex: 1, destructiveButtonIndex: 0 }, (i) => {
      if (i !== 0) return;
      if (playing?.id === row.id) stopSound();
      list(false)
        .then(() => say(`Removed ${row.title}`, { label: 'Undo', run: () => void list(true).catch(fail) }))
        .catch(fail);
    });
  };

  const add = async (row: Row) => {
    if (lock) return sayWhy(lock);
    if (adding) return sayWhy('Another sound is being added. Stop it first.');
    const neededUs = target?.content.type === 'media' ? heardUs(project, target) * target.content.speed : 0;
    if (row.durationUs > 0 && row.durationUs < neededUs - 1e5)
      return useEngine.setState({
        error: `${row.title} is ${(row.durationUs / 1e6).toFixed(1)} s and the clip needs ${(neededUs / 1e6).toFixed(1)} s. Pick a longer sound or shorten the clip first.`,
      });
    setAdding({ id: row.id, job: null });
    try {
      const { snapshot, transport } = useEngine.getState();
      const place = target ? { clipId: target.id } : { startUs: soundStart(project, Math.round(transport.tUs)) };
      let after: Snapshot;
      if (row.asset) {
        const assetId = row.asset.id;
        after = await edit(
          [target ? { type: 'replaceClip', assetId, ...place } : { type: 'addClip', assetId, trackId: null, ...place }],
          step,
        );
      } else {
        const job = await startJob('addSound', { id: row.id, epoch: snapshot?.sessionEpoch, ...place });
        setAdding({ id: row.id, job });
        const { cancelled, error, result } = await waitJob(job);
        if (cancelled) return;
        if (error) throw new Error(error);
        after = result;
        if (!acceptLate(after)) return;
      }
      if (shown.current) router.back();
      const added = selections(after.project, after.select);
      if (added[0]) select(added[0]);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setAdding(null);
    }
  };

  const report = (row: Row) => {
    showActionSheet({ title: row.title, options: ['Report this sound', 'Cancel'], cancelButtonIndex: 1 }, (i) => {
      if (i !== 0) return;
      useReported.setState({ text: `AI made this sound from: ${row.title}`, model: row.provider ?? null, what: 'sound' });
      router.push({ pathname: '/report-answer', params: { over: 'sheet' } });
    });
  };

  const more = ({ asset }: Row) => {
    if (!asset) return;
    if (lock) return sayWhy(lock);
    const options = [removeLabel(project, [asset]), 'Cancel'];
    showActionSheet({ title: asset.name, options, cancelButtonIndex: 1, destructiveButtonIndex: 0 }, (i) => {
      if (i !== 0) return;
      if (playing?.id === `asset:${asset.id}`) stopSound();
      removeAssets(project, [asset]).catch((e) => useEngine.setState({ error: message(e) }));
    });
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

  const empty =
    tab === 'project'
      ? 'No sounds in this project yet.'
      : results?.page
        ? `Nothing free to use in videos matches “${results.query}”. Try a simpler word in English.`
        : 'No sounds found.';

  return (
    <View collapsable={false} style={styles.sheet}>
      <SheetHeader title={target ? 'Replace sound' : 'Sounds'} grabber={false} onClose={() => router.back()} />
      <View style={styles.controls}>
        <Segmented
          options={TABS}
          value={tab}
          onChange={chooseTab}
          label="Sounds"
          fill
          segmentStyle={styles.tab}
        />
        <View style={styles.searchRow}>
          <View style={styles.search}>
            <Search size={16} color={color.subtle} />
            <TextInput
              value={query}
              onChangeText={type}
              onSubmitEditing={() => search(query)}
              placeholder="Search sounds"
              placeholderTextColor={color.muted}
              returnKeyType="search"
              autoCorrect={false}
              autoCapitalize="none"
              style={styles.searchInput}
            />
          </View>
          {tab !== 'project' && (
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Where to search"
              hitSlop={3}
              onPress={() => router.push('/sound-sources')}
              style={styles.sources}>
              <SlidersHorizontal size={18} color={color.fg} />
            </Pressable>
          )}
        </View>
        {!online && tab !== 'project' && (
          <View style={styles.offline}>
            <WifiOff size={16} color={color.muted} />
            <Text style={styles.offlineText}>Built-in sounds work offline. Connect to search for more.</Text>
          </View>
        )}
        {lock && <Text style={styles.lock}>{lock}</Text>}
        {chips.length > 0 && (
          <WholeRow key={tab} inset={16} style={styles.chipList}>
            {chips.map((chip) => (
              <Pressable
                key={chip.label}
                accessibilityRole="checkbox"
                accessibilityState={{ checked: chip.on }}
                onPress={chip.onPress}
                style={[styles.chip, choice.chip, chip.on && choice.on]}>
                <Text style={[styles.chipLabel, choice.label, chip.on && choice.labelOn]}>{chip.label}</Text>
              </Pressable>
            ))}
          </WholeRow>
        )}
      </View>
      <SectionList
        sections={sections}
        stickySectionHeadersEnabled={false}
        style={styles.fill}
        keyExtractor={(r) => r.id}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
        contentContainerStyle={[styles.list, { paddingBottom: credits ? 16 : insets.bottom + 16 }]}
        ListHeaderComponent={
          tab === 'project' ? (
            <Pressable
              accessibilityRole="button"
              accessibilityHint={lock ?? undefined}
              accessibilityState={{ disabled: !!lock, busy: importing }}
              disabled={importing}
              onPress={importFiles}
              style={[styles.row, styles.top, !!lock && styles.dimmed]}>
              <View style={styles.play}>
                {importing ? <ActivityIndicator size="small" color="#fff" /> : <Folder size={16} color="#fff" />}
              </View>
              <Text style={styles.rowTitle}>Import from Files</Text>
            </Pressable>
          ) : (
            <>
              <AddOwn kind={tab} getting={getting?.kind === tab ? getting : null} onAdd={() => addOwn(tab)} onStop={() => bringing.current?.stop()} />
              <MakeRow kind={tab} typed={query.trim()} />
              {!query.trim() && !target && <MoreWays />}
            </>
          )
        }
        renderSectionHeader={({ section }) =>
          section.title ? (
            <View accessible accessibilityRole="header" accessibilityLabel={section.title} style={styles.section}>
              <Text style={styles.sectionTitle}>{section.title}</Text>
              <Text style={styles.sectionCount}>{section.title === 'Online' ? '' : section.data.length}</Text>
            </View>
          ) : null
        }
        ListEmptyComponent={results?.loading || results?.error ? undefined : <Text style={styles.empty}>{empty}</Text>}
        ListFooterComponent={
          results ? (
            <View style={styles.footer}>
              {results.loading && <Text style={styles.empty}>Searching…</Text>}
              {results.error && (
                <View accessibilityRole="alert" style={styles.failed}>
                  <Text style={styles.failedText}>{results.error}</Text>
                  <Button label="Try again" kind="raised" height={44} onPress={() => search(results.query, tab, results.page + 1)} />
                </View>
              )}
              {results.more && !results.loading && !results.error && (
                <Button label="More results" kind="raised" height={44} onPress={() => search(results.query, tab, results.page + 1)} />
              )}
              {results.service && (
                <Text style={styles.notice}>
                  {results.service === 'Openverse' && 'Search uses Openverse. Nuzky is not endorsed or certified by Openverse. '}Licence
                  data can be wrong, so check a sound's page before you publish.
                </Text>
              )}
            </View>
          ) : tab === 'music' && online && !typed ? (
            <View style={styles.footer}>
              <Button Icon={Globe} label="More songs online" kind="raised" height={44} onPress={() => chooseMood(MOODS[0])} />
            </View>
          ) : undefined
        }
        renderItem={({ item }) => {
          const on = playing?.id === item.id;
          const mine = adding?.id === item.id;
          return (
            <SoundRow
              row={item}
              action={action}
              playing={on}
              chosen={chosen === item.id}
              inProject={inProject.has(item.id)}
              loading={on && progress?.phase === 'Downloading'}
              progress={on && progress?.phase === 'Playing' ? (progress.progress ?? 0) : 0}
              offline={!!item.online && !online}
              lock={lock}
              finding={finding === item.asset?.id}
              adding={mine ? (addJob?.phase === 'Downloading' ? (addJob.progress ?? 0) : -1) : null}
              onPlay={() => play(item)}
              onAdd={() => (mine ? adding.job && call('cancel', { id: adding.job }) : add(item))}
              onFind={() => item.asset && findLost(item.asset)}
              onMore={item.asset ? () => more(item) : isOwn(item) ? () => removeOwn(item) : madeByAi(item) ? () => report(item) : undefined}
            />
          );
        }}
      />
      {credits && (
        <View style={[styles.credits, { paddingBottom: Math.max(insets.bottom, 12) }]}>
          <Text style={styles.creditsText}>{credits}</Text>
          <Button
            label="Copy credits"
            kind="raised"
            Icon={Copy}
            height={44}
            onPress={() =>
              call<string | null>('credits')
                .then((text) => (text ? copyCredits(text) : undefined))
                .catch((e) => useEngine.setState({ error: message(e) }))
            }
          />
        </View>
      )}
    </View>
  );
}

/** Files being brought into the library; `progress` is null while the picker is still open. */
type Getting = { kind: Sound['kind']; progress: Progress | null };

function AddOwn({
  kind,
  getting,
  onAdd,
  onStop,
}: {
  kind: Sound['kind'];
  getting: Getting | null;
  onAdd: () => void;
  onStop: () => void;
}) {
  const progress = getting?.progress;
  const title = kind === 'music' ? 'Add your own music' : 'Add your own sounds';
  const detail = !progress
    ? 'MP3, M4A, WAV and more from Files'
    : progress.of === 1
      ? 'Getting it'
      : `Getting ${progress.index + 1} of ${progress.of}`;
  return (
    <View style={[styles.row, styles.top]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={title}
        accessibilityHint={detail}
        accessibilityState={{ busy: !!getting }}
        disabled={!!getting}
        onPress={onAdd}
        style={({ pressed }) => [styles.top, styles.fill, pressed && styles.pressed]}>
        <View style={styles.play}>{progress ? <ActivityIndicator size="small" color="#fff" /> : <FolderPlus size={16} color="#fff" />}</View>
        <View style={styles.rowText}>
          <Text style={styles.rowTitle}>{title}</Text>
          <Text numberOfLines={1} style={styles.byline}>
            {detail}
          </Text>
        </View>
      </Pressable>
      {progress && (
        <Pressable accessibilityRole="button" accessibilityLabel="Stop adding your files" hitSlop={6} onPress={onStop} style={[styles.add, styles.stop]}>
          <Square size={10} color="#fff" fill="#fff" />
          <Text style={styles.addLabel}>Stop</Text>
        </Pressable>
      )}
    </View>
  );
}

/** The other ways to new sound, on the user's ElevenLabs account. */
function MoreWays() {
  const router = useRouter();
  const open = (sheet: '/read-aloud' | '/dub') => {
    stopSound();
    router.push(sheet);
  };
  return (
    <View style={styles.ways}>
      <Button Icon={Mic} kind="raised" height={44} label="Read aloud" onPress={() => open('/read-aloud')} style={styles.way} />
      <Button Icon={Languages} kind="raised" height={44} label="Dub" onPress={() => open('/dub')} style={styles.way} />
    </View>
  );
}

/** Above the library's sounds: has AI make a new one, and says how that goes. */
function MakeRow({ kind, typed }: { kind: SoundKind; typed: string }) {
  const router = useRouter();
  const making = useMaking((s) => (s.making?.kind === kind ? s.making : null));
  const failed = useMaking((s) => (s.failed?.kind === kind ? s.failed : null));
  const what = kind === 'music' ? 'music' : 'a sound';
  const open = () => {
    stopSound();
    if (typed && !useMaking.getState().drafts[kind].trim()) describe(kind, typed);
    router.push({ pathname: '/make-sound', params: { kind } });
  };
  if (making)
    return (
      <View style={[styles.row, styles.top]}>
        <View style={styles.play}>
          <ActivityIndicator size="small" color="#fff" />
        </View>
        <View accessible accessibilityLiveRegion="polite" accessibilityLabel={`Making ${what}: ${making.description}`} style={styles.rowText}>
          <Text style={styles.rowTitle}>Making {what}</Text>
          <Text numberOfLines={1} style={styles.byline}>
            <Elapsed start={making.startedAt} /> · {making.description}
          </Text>
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`Stop making ${what}`}
          accessibilityHint="It can still cost the full price"
          accessibilityState={{ disabled: !making.job }}
          disabled={!making.job}
          hitSlop={6}
          onPress={stopMaking}
          style={[styles.add, styles.stop]}>
          <Square size={10} color="#fff" fill="#fff" />
          <Text style={styles.addLabel}>Stop</Text>
        </Pressable>
      </View>
    );
  return (
    <Pressable accessibilityRole="button" onPress={open} style={[styles.row, styles.top]}>
      <View style={styles.play}>{failed ? <CircleAlert size={16} color={color.warn} /> : <Sparkles size={16} color="#fff" />}</View>
      <View accessibilityRole={failed ? 'alert' : undefined} style={styles.rowText}>
        <Text style={styles.rowTitle}>{failed ? `${kind === 'music' ? 'The music' : 'The sound'} was not made` : `Make ${what}`}</Text>
        <Text style={styles.byline}>{failed ? failed.why : 'With OpenRouter or ElevenLabs'}</Text>
      </View>
      <ChevronRight size={16} color={color.subtle} />
    </Pressable>
  );
}

function SoundRow({
  row,
  action,
  playing,
  chosen,
  inProject,
  loading,
  progress,
  offline,
  lock,
  finding,
  adding,
  onPlay,
  onAdd,
  onFind,
  onMore,
}: {
  row: Row;
  action: 'Add' | 'Replace';
  playing: boolean;
  chosen: boolean;
  /** A sound of the library the project has already. */
  inProject: boolean;
  loading: boolean;
  progress: number;
  offline: boolean;
  lock: string | null;
  finding: boolean;
  /** How far its download is, -1 before it says, null while it is not being added. */
  adding: number | null;
  onPlay: () => void;
  onAdd: () => void;
  onFind: () => void;
  onMore?: () => void;
}) {
  const licence = row.license === 'by' ? 'CC BY' : row.license === 'cc0' ? 'CC0' : '';
  const mood = row.mood ? row.mood[0].toUpperCase() + row.mood.slice(1) : '';
  const byline = row.missing ? 'Missing' : [mood, licence, row.author].filter(Boolean).join(' · ');
  const length = row.durationUs > 0 ? lengthOf(row.durationUs) : '';
  const Icon = action === 'Add' ? Plus : Replace;
  const { url } = row;
  return (
    <View style={[styles.row, playing && styles.rowOn, offline && styles.dimmed]} pointerEvents={offline ? 'none' : 'auto'}>
      <View style={styles.top}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={`${playing ? 'Stop' : 'Play'} ${row.title}`}
          accessibilityState={{ disabled: row.missing }}
          disabled={row.missing}
          onPress={onPlay}
          hitSlop={4}
          style={[styles.play, playing && styles.playOn]}>
          {row.missing ? (
            <FileX size={16} color={color.danger} />
          ) : loading ? (
            <ActivityIndicator size="small" color="#fff" />
          ) : playing ? (
            <Pause size={16} color="#fff" />
          ) : (
            <Play size={16} color="#fff" fill="#fff" />
          )}
        </Pressable>
        <Pressable accessibilityElementsHidden importantForAccessibility="no" onPress={onPlay} style={styles.rowText}>
          <Text numberOfLines={1} style={styles.rowTitle}>
            {row.title}
          </Text>
          {byline !== '' && (
            <Text numberOfLines={1} style={[styles.byline, row.missing && styles.lost]}>
              {byline}
            </Text>
          )}
        </Pressable>
        {inProject && (
          <View accessible accessibilityLabel="In this project">
            <Check size={16} color={color.ok} strokeWidth={2.5} />
          </View>
        )}
        {length !== '' && !row.missing && <Text style={styles.length}>{length}</Text>}
        {row.missing && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`Find ${row.title}`}
            hitSlop={6}
            disabled={finding}
            onPress={onFind}
            style={styles.add}>
            {finding ? <ActivityIndicator size="small" color="#fff" /> : <Text style={styles.addLabel}>Find</Text>}
          </Pressable>
        )}
        {!row.missing && (playing || chosen) && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={adding === null ? `${action} ${row.title}` : `Stop adding ${row.title}`}
            accessibilityHint={lock ?? undefined}
            accessibilityState={{ disabled: !!lock, busy: adding !== null }}
            hitSlop={6}
            onPress={onAdd}
            style={[styles.add, !!lock && styles.dimmed]}>
            {adding === null ? (
              <>
                <Icon size={14} color="#fff" />
                <Text style={styles.addLabel}>{action}</Text>
              </>
            ) : adding >= 0 ? (
              <>
                <Square size={10} color="#fff" fill="#fff" />
                <Text style={styles.addLabel}>{Math.round(adding * 100)}%</Text>
              </>
            ) : (
              <ActivityIndicator size="small" color="#fff" />
            )}
          </Pressable>
        )}
        {onMore && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`More for ${row.title}`}
            hitSlop={10}
            onPress={onMore}
            style={styles.more}>
            <Ellipsis size={18} color={color.muted} />
          </Pressable>
        )}
      </View>
      {playing && <Playback row={row} progress={progress} />}
      {(playing || chosen) && row.online && !!url?.startsWith('https://') && (
        <Pressable
          accessibilityRole="link"
          accessibilityLabel={`${licence}, open ${row.title} at ${row.provider}`}
          hitSlop={{ top: 8, bottom: 8 }}
          onPress={() => Linking.openURL(url).catch((e) => useEngine.setState({ error: message(e) }))}
          style={styles.page}>
          <Text style={styles.pageText}>{`${licence} at ${row.provider}`}</Text>
          <ExternalLink size={12} color={color.accent} />
        </Pressable>
      )}
    </View>
  );
}

const BAR = 3;
const PITCH = 5.4;
const WAVE = 28;

function Playback({ row, progress }: { row: Row; progress: number }) {
  const [width, setWidth] = useState(0);
  const { id, path } = row.asset ?? {};
  const peaks = usePeaks((s) => (path ? s[path]?.fine : undefined));
  useEffect(() => {
    if (id && path) loadPeaks(id, path);
  }, [id, path]);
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
        <Text style={styles.elapsed}>
          {row.durationUs < SHORT_US ? formatDuration(progress * row.durationUs) : time(progress * row.durationUs)}
        </Text>
        <Text style={styles.total}>{lengthOf(row.durationUs)}</Text>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  ways: { flexDirection: 'row', gap: 8, paddingVertical: 6, paddingHorizontal: 8 },
  way: { flex: 1 },
  sheet: { flex: 1, backgroundColor: liquidGlass ? '#1c1c1fe6' : color.panel },
  controls: { paddingHorizontal: 16, paddingBottom: 12, gap: 12 },
  tab: { height: 32 },
  fill: { flex: 1 },
  searchRow: { flexDirection: 'row', gap: 8 },
  sources: { width: 38, height: 38, borderRadius: 12, backgroundColor: '#ffffff14', alignItems: 'center', justifyContent: 'center' },
  search: {
    ...field.box,
    flex: 1,
    height: 38,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
    paddingHorizontal: 12,
  },
  searchInput: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 15, paddingVertical: 0 },
  offline: { flexDirection: 'row', gap: 10, alignItems: 'center', backgroundColor: color.well, borderRadius: 12, padding: 12 },
  offlineText: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  lock: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  chipList: { height: 30, marginHorizontal: -16 },
  chip: { height: 30, borderRadius: 15, paddingHorizontal: 12, justifyContent: 'center' },
  chipLabel: { fontFamily: font.medium, fontSize: 13 },
  list: { paddingHorizontal: 8 },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingVertical: 16, paddingHorizontal: 8 },
  footer: { gap: 12, paddingTop: 8, paddingHorizontal: 8 },
  failed: { gap: 12, paddingVertical: 8 },
  failedText: { color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18, textAlign: 'center' },
  notice: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 16 },
  credits: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    paddingTop: 12,
    paddingHorizontal: 16,
    borderTopWidth: 1,
    borderTopColor: color.hairline,
  },
  creditsText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13 },
  row: { borderRadius: 16, paddingVertical: 10, paddingHorizontal: 8, gap: 8 },
  rowOn: { backgroundColor: '#ffffff12' },
  top: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  dimmed: { opacity: 0.35 },
  pressed: { opacity: 0.6 },
  section: { flexDirection: 'row', alignItems: 'baseline', gap: 6, paddingTop: 16, paddingBottom: 4, paddingHorizontal: 8 },
  sectionTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  sectionCount: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  play: { width: 36, height: 36, borderRadius: 18, backgroundColor: '#ffffff14', alignItems: 'center', justifyContent: 'center' },
  playOn: { backgroundColor: color.accentStrong },
  rowText: { flex: 1, gap: 2 },
  rowTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  byline: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  lost: { color: color.danger },
  more: { width: 28, height: 32, alignItems: 'center', justifyContent: 'center' },
  page: { minHeight: 28, flexDirection: 'row', alignItems: 'center', alignSelf: 'flex-start', gap: 4, paddingLeft: 48 },
  pageText: { color: color.accent, fontFamily: font.medium, fontSize: 12 },
  length: { color: color.fg, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  add: {
    height: 32,
    minWidth: 72,
    borderRadius: 16,
    paddingHorizontal: 14,
    backgroundColor: color.accentStrong,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 4,
  },
  stop: { backgroundColor: '#ffffff1a' },
  addLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 13, fontVariant: ['tabular-nums'] },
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
