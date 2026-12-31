import { useFocusEffect, useLocalSearchParams, useRouter } from 'expo-router';
import {
  ChevronRight,
  CircleAlert,
  Copy,
  Folder,
  FolderPlus,
  Globe,
  Languages,
  Mic,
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
  Pressable,
  SectionList,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { heardUs, soundStart } from '../../src/lib/soundPlace';
import type { Sound, SoundImport, SoundKind, SoundPage, SoundSettings } from '../../src/lib/types';
import { creditsNeeded, librarySounds } from '../../src/lib/usage';
import { showActionSheet } from '../src/ActionSheet';
import { Elapsed } from '../src/components/Elapsed';
import { useReported } from '../src/components/ReportAnswer';
import { SoundRow, type SoundItem } from '../src/components/SoundRow';
import { copyCredits } from '../src/credits';
import { acceptLate, result, call, edit, fail, message, startJob, useEngine, waitJob } from '../src/engine';
import { Import, Stopped, type Progress } from '../src/importMedia';
import { say, sayWhy } from '../src/Messages';
import { findLost, useFinding } from '../src/editor/missing';
import { stopSound } from '../src/editor/panels/Sound';
import { importAssets, pickFiles, removeAssets, removeLabel, selections } from '../src/editor/panels/Media';
import { select, selected, useEditor, useLock } from '../src/editor/state';
import { describe, stopMaking, useMaking } from '../src/makeSound';
import { useOnline } from '../src/settings';
import { projectTeam, putInVideo, teams, useTeams } from '../src/teams';
import { addOwnThing } from '../src/team/items';
import { TeamMark, useTeamItems } from '../src/team/parts';
import { isShared, sharedId, sharedSounds } from '../src/team/sounds';
import { choice, color, field, font, liquidGlass } from '../src/theme';
import { WholeRow } from '../src/WholeRow';
import type { Project, Snapshot } from '../src/types';
import { Button, Segmented, SheetHeader } from '../src/ui';

type Section = {
  title: string;
  data: SoundItem[];
  /** The team whose sounds they are. */
  team?: string;
  /** How many there are, when not all of them show. */
  count?: number;
  /** Before it stand the ways to new sounds. */
  ways?: boolean;
  /** What shows the rest of them or hides them again. */
  more?: { label: string; run: () => void };
};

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
/** How many sounds of the team show before Show all. */
const TEAM_SHOWN = 5;

const isOwn = (row: SoundItem) => row.id.startsWith('own:');
const madeByAi = (row: SoundItem) => /^(openrouter|elevenlabs):/.test(row.id);

const isMood = (word: string) => MOODS.some((m) => m.toLowerCase() === word);

function projectSounds(project: Project, missing: string[]): SoundItem[] {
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
  const [allShared, setAllShared] = useState(false);
  const [ownShown, setOwnShown] = useState(false);
  const [adding, setAdding] = useState<{ id: string; job: string | null } | null>(null);
  const progress = useEngine((s) => (playing ? s.jobs[playing.job] : undefined));
  const addJob = useEngine((s) => (adding?.job ? s.jobs[adding.job] : undefined));
  const shown = useRef(true);
  const searches = useRef(0);
  const asked = useRef('');
  const typing = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const freesound = useRef<boolean | null>(null);
  const team = useTeams((s) => projectTeam(s.view, project))?.team ?? null;
  const shared = useTeamItems(team?.id);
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
  const matches = (s: SoundItem) => !typed || [s.title, s.author, s.category ?? '', s.mood ?? ''].some((t) => t.toLowerCase().includes(typed));
  const fits = (s: SoundItem) => !short || tab !== 'music' || (s.durationUs > 0 && s.durationUs < 60e6);
  const results = found?.kind === tab ? found : null;
  const justMade: SoundItem | null = made?.kind === tab ? made : null;
  const inTab = library.filter((s) => s.kind === tab && (!category || tab !== 'effect' || s.category === category) && matches(s));
  const own = inTab.filter(isOwn);
  const named = own.length > 0 || !!team;
  const theirs = team && tab !== 'project' ? sharedSounds(shared ?? [], tab).filter(matches) : [];
  const theirsShown = allShared || typed ? theirs : theirs.slice(0, TEAM_SHOWN);
  const ownHidden = !!team && !typed && !ownShown && !own.some((s) => s.id === chosen);
  const lists: Section[] =
    tab === 'project'
      ? [{ title: '', data: projectSounds(project, missing ?? []).filter(matches) }]
      : [
          {
            title: team?.name ?? '',
            team: team?.name,
            count: theirs.length,
            more: theirsShown.length < theirs.length ? { label: 'Show all', run: () => setAllShared(true) } : undefined,
            data: theirsShown,
          },
          { title: '', ways: !!team, data: [] },
          {
            title: tab === 'music' ? 'Your music' : 'Your sounds',
            count: own.length,
            more: team && !typed && own.length > 0 ? { label: ownHidden ? 'Show' : 'Hide', run: () => setOwnShown(ownHidden) } : undefined,
            data: ownHidden ? [] : own,
          },
          { title: named ? 'Made with AI' : '', data: inTab.filter(madeByAi) },
          { title: named ? 'Built in' : '', data: inTab.filter((s) => !isOwn(s) && !madeByAi(s)) },
          { title: named ? 'Online' : '', data: results?.sounds.map((s) => ({ ...s, online: true })) ?? [] },
        ];
  const listed = lists.map((list) => ({ ...list, data: list.data.filter((s) => fits(s) && s.id !== justMade?.id) }));
  const sections: Section[] = [...(justMade ? [{ title: '', data: [justMade] }] : []), ...listed].filter((s) => s.data.length > 0 || s.more || s.ways);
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

  const play = async (row: SoundItem) => {
    Keyboard.dismiss();
    if (playing?.id === row.id) {
      setPlaying(null);
      return stopSound();
    }
    setChosen(row.id);
    if (row.missing) return;
    try {
      const path = isShared(row) && team ? await teams.soundFile(team.id, sharedId(row)) : row.asset?.path;
      const job = await startJob('playSound', path ? { path } : { id: row.id });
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

  const removeOwn = (row: SoundItem) => {
    const list = async (listed: boolean) => {
      await call('listOwnSound', { id: row.id, listed });
      await readLibrary();
    };
    const share = team ? [`Add to ${team.name}`] : [];
    const options = [...share, 'Remove from your sounds', 'Cancel'];
    const last = share.length;
    showActionSheet({ title: row.title, message: 'Videos that use it keep it.', options, cancelButtonIndex: last + 1, destructiveButtonIndex: last }, (i) => {
      if (team && i < last) return void addOwnThing(team, `sound:${row.id}`, row.title, !row.license);
      if (i !== last) return;
      if (playing?.id === row.id) stopSound();
      list(false)
        .then(() => say(`Removed ${row.title}`, { label: 'Undo', run: () => void list(true).catch(fail) }))
        .catch(fail);
    });
  };

  const add = async (row: SoundItem) => {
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
      } else if (isShared(row) && team) {
        const put = await putInVideo(team.id, sharedId(row), place);
        if (!put) return;
        after = put;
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

  const report = (row: SoundItem) => {
    showActionSheet({ title: row.title, options: ['Report this sound', 'Cancel'], cancelButtonIndex: 1 }, (i) => {
      if (i !== 0) return;
      useReported.setState({ text: `AI made this sound from: ${row.title}`, model: row.provider ?? null, what: 'sound' });
      router.push({ pathname: '/report-answer', params: { over: 'sheet' } });
    });
  };

  const more = ({ asset }: SoundItem) => {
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

  const ways = tab === 'project' ? undefined : (
    <>
      <AddOwn kind={tab} getting={getting?.kind === tab ? getting : null} onAdd={() => addOwn(tab)} onStop={() => bringing.current?.stop()} />
      <MakeRow kind={tab} typed={query.trim()} />
      {!query.trim() && !target && <MoreWays />}
    </>
  );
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
          ) : team ? undefined : (
            ways
          )
        }
        renderSectionHeader={({ section }) =>
          section.ways ? (
            <View style={styles.ways}>{ways}</View>
          ) : section.title ? (
            <View style={styles.section}>
              {section.team && <TeamMark name={section.team} size={18} />}
              <Text accessibilityRole="header" numberOfLines={1} style={styles.sectionTitle}>
                {section.title}
              </Text>
              <Text style={styles.sectionCount}>{section.title === 'Online' ? '' : (section.count ?? section.data.length)}</Text>
              {section.more && (
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={`${section.more.label}, ${section.title}`}
                  hitSlop={12}
                  onPress={section.more.run}
                  style={styles.sectionMore}>
                  <Text style={styles.sectionMoreLabel}>{section.more.label}</Text>
                </Pressable>
              )}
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
              onMore={
                item.asset
                  ? () => more(item)
                  : isShared(item) && team
                    ? () => router.push({ pathname: '/team-item', params: { team: team.id, item: sharedId(item) } })
                    : isOwn(item) ? () => removeOwn(item) : madeByAi(item) ? () => report(item) : undefined}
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
    <View style={styles.others}>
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

const styles = StyleSheet.create({
  ways: { marginTop: 8, paddingTop: 8, borderTopWidth: 1, borderTopColor: color.hairline },
  others: { flexDirection: 'row', gap: 8, paddingVertical: 6, paddingHorizontal: 8 },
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
  top: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  dimmed: { opacity: 0.35 },
  pressed: { opacity: 0.6 },
  section: { flexDirection: 'row', alignItems: 'center', gap: 6, paddingTop: 16, paddingBottom: 4, paddingHorizontal: 8 },
  sectionMore: { marginLeft: 'auto' },
  sectionMoreLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  sectionTitle: { flexShrink: 1, color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  sectionCount: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  play: { width: 36, height: 36, borderRadius: 18, backgroundColor: '#ffffff14', alignItems: 'center', justifyContent: 'center' },
  rowText: { flex: 1, gap: 2 },
  rowTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  byline: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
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
});
