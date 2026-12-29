import { Redirect, useFocusEffect, useRouter } from 'expo-router';
import { Check, ChevronRight, Ellipsis, FileX, FolderInput, Play, Plus, Scissors, Trash2, X, type LucideIcon } from 'lucide-react-native';
import { useCallback, useMemo, useState } from 'react';
import { Animated, Image, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { showActionSheet } from '../../src/ActionSheet';
import { LastProject, useTallest } from '../../src/components/LastProject';
import { ClashNotice, ComputerRow, NewAccountNotice, ThereCard } from '../../src/components/Nearby';
import { useWorking } from '../../src/components/WorkLine';
import { sameProject, useEngine } from '../../src/engine';
import { CrashNotice, useGreeting } from '../../src/greet';
import {
  byName,
  collectionMenu,
  moveToCollection,
  newCollection,
  open,
  periodOf,
  projectMenu,
  refresh,
  trashProjects,
  unreadable,
  unreadableLabel,
  useLibrary,
} from '../../src/library';
import { useNearby } from '../../src/nearby';
import { setSettings, useSettings } from '../../src/settings';
import { startTour } from '../../src/tour';
import type { Collection, HomeProject } from '../../src/types';
import { FIXED_TEXT, LARGE_TEXT, color, font, time } from '../../src/theme';
import { Button, GlassButton, ScreenTitle } from '../../src/ui';
import { useBack } from '../../src/useBack';

const when = (ms: number) => {
  const minutes = Math.round((Date.now() - ms) / 60000);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 60 * 24) return `${Math.round(minutes / 60)} h ago`;
  const days = Math.round(minutes / 60 / 24);
  if (days === 1) return 'Yesterday';
  if (days < 7) return new Date(ms).toLocaleDateString('en', { weekday: 'short' });
  return new Date(ms).toLocaleDateString('en', { day: 'numeric', month: 'short' });
};

const EDGE = 20;
const COLUMNS = 3;
/** From this text size on the cards stand two in a row, so their names fit. */
const TWO_COLUMNS_FROM = 1.5;
const GAP = 10;
const TAB_BAR = 62;
const NEW_PROJECT = 48;
/** From this many on, projects sorted by date show under titles such as Today. */
const GROUPED_FROM = 12;

type Section = { title: string; projects: HomeProject[] };

/** The projects under their titles: by date when there are many, in one section otherwise. */
function sectionsOf(projects: HomeProject[], byDate: boolean, title: string): Section[] {
  if (projects.length === 0) return [];
  if (!byDate || projects.length < GROUPED_FROM) return [{ title, projects }];
  const sections: Section[] = [];
  for (const project of projects) {
    const period = periodOf(project.modifiedMs);
    if (sections.at(-1)?.title === period) sections.at(-1)!.projects.push(project);
    else sections.push({ title: period, projects: [project] });
  }
  return sections;
}

const editedLine = (ago: string, device: string | undefined) => (device ? `${ago} on ${device}` : `edited ${ago}`);

export default function Home() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const window = useWindowDimensions();
  const projects = useEngine((s) => s.projects);
  const collections = useEngine((s) => s.collections);
  const listError = useEngine((s) => s.listError);
  const { collection, selection } = useLibrary();
  const setUp = useSettings((s) => s.setUp);
  const signInOffered = useSettings((s) => s.signInOffered);
  const nearby = useNearby((s) => s.status);
  const changedOn = (p: HomeProject) => Object.entries(nearby?.changedOn ?? {}).find(([path]) => sameProject(path, p.path))?.[1];
  const sort = useSettings((s) => s.projectSort);
  const selecting = selection !== null;
  const whole = !selecting && collection === null;
  const working = useWorking();
  const there = whole ? (nearby?.there ?? []) : [];
  const openPath = useEngine((s) => s.snapshot?.path);
  const last = (working && projects?.find((p) => sameProject(p.path, openPath))) || projects?.find((p) => !unreadable(p));
  const led = whole && (projects === null ? !listError : !!last);
  const tallest = useTallest();
  const [scrollY] = useState(() => new Animated.Value(0));
  const [nameTop, setNameTop] = useState(tallest);
  const nameUnderBar = Math.max(61, nameTop - insets.top);
  const underBar = led
    ? scrollY.interpolate({ inputRange: [nameUnderBar - 60, nameUnderBar], outputRange: [0, 1], extrapolate: 'clamp' })
    : 1;
  const columns = window.fontScale >= TWO_COLUMNS_FROM ? 2 : COLUMNS;
  const tile = Math.floor((window.width - 2 * EDGE - (columns - 1) * GAP) / columns);
  const tabTop = Math.max(insets.bottom, 16) + TAB_BAR;
  const shown = useMemo(() => {
    const some = (projects ?? []).filter((p) => (collection === null ? !whole || p !== last : p.collection === collection));
    return sort === 'name' ? [...some].sort(byName) : some;
  }, [projects, collection, whole, last, sort]);
  const sections = useMemo(() => sectionsOf(shown, sort === 'recent', sort === 'name' ? 'By name' : 'Recent'), [shown, sort]);
  const chosen = (projects ?? []).filter((p) => selection?.includes(p.path));

  useFocusEffect(
    useCallback(() => {
      refresh();
    }, []),
  );
  useGreeting();
  useBack(() => {
    if (!selecting) return false;
    useLibrary.setState({ selection: null });
    return true;
  });

  const press = async (project: HomeProject) => {
    if (selection) {
      const { path } = project;
      const others = selection.filter((x) => x !== path);
      return useLibrary.setState({ selection: others.length < selection.length ? others : [...selection, path] });
    }
    if (await open(project)) router.push('/editor');
  };

  const more = () => {
    const sorts = sort === 'name' ? 'Sort by last opened' : 'Sort by name';
    const options = [...(projects?.length ? [sorts, 'Select projects'] : []), 'New collection…', 'Trash', 'Cancel'];
    showActionSheet({ options, cancelButtonIndex: options.length - 1, userInterfaceStyle: 'dark' }, (i) => {
      if (options[i] === sorts) setSettings({ projectSort: sort === 'name' ? 'recent' : 'name' });
      else if (options[i] === 'Select projects') useLibrary.setState({ selection: [] });
      else if (options[i] === 'New collection…') newCollection();
      else if (options[i] === 'Trash') router.push('/trash');
    });
  };

  if (!setUp) return <Redirect href={signInOffered ? '/setup' : '/sign-in'} />;

  return (
    <View style={styles.screen}>
      <Animated.ScrollView
        contentInsetAdjustmentBehavior="never"
        scrollEventThrottle={16}
        onScroll={Animated.event([{ nativeEvent: { contentOffset: { y: scrollY } } }], { useNativeDriver: true })}
        contentContainerStyle={[styles.content, { paddingTop: led ? 0 : insets.top + 4, paddingBottom: tabTop + 22 + NEW_PROJECT + 24 }]}>
        {led && last && (
          <LastProject
            key={last.path}
            project={last}
            edited={editedLine(when(last.modifiedMs).replace('Yesterday', 'yesterday'), changedOn(last))}
            working={working}
            scrollY={scrollY}
            onNameTop={setNameTop}
            onOpen={() => press(last)}
            onMore={more}
          />
        )}
        {led && !last && <View style={[styles.waiting, { height: tallest }]} />}
        {!led && (
          <View style={styles.titleRow}>
            <ScreenTitle>{selection ? `${selection.length} selected` : 'Projects'}</ScreenTitle>
            {selecting ? (
              <GlassButton Icon={X} label="Stop selecting" onPress={() => useLibrary.setState({ selection: null })} />
            ) : (
              <GlassButton Icon={Ellipsis} label="More" onPress={more} />
            )}
          </View>
        )}
        {whole && <ComputerRow />}
        {collections.length > 0 && <Collections collections={collections} current={collection} />}
        {projects === null && (listError ? <ListError why={listError} /> : <Loading tile={tile} />)}
        {projects?.length === 0 && (
          <View style={styles.empty}>
            <Text style={styles.recent}>Start your first video</Text>
            <Button kind="raised" Icon={Play} label="Try the sample video" onPress={() => startTour(router)} />
          </View>
        )}
        {whole && projects !== null && (
          <Pressable accessibilityRole="button" onPress={() => router.push('/reels-from-video')} style={styles.reels}>
            <View style={styles.reelsIcon}>
              <Scissors size={18} color={color.fg} />
            </View>
            <Text style={styles.reelsLabel}>Make reels from a long video</Text>
            <ChevronRight size={18} color={color.subtle} />
          </Pressable>
        )}
        {collection !== null && shown.length === 0 && (
          <View style={styles.empty}>
            <Text style={styles.emptyText}>No projects here yet. Touch and hold a project to move it here, or start a new one.</Text>
            <Button kind="raised" label="Show all projects" onPress={() => useLibrary.setState({ collection: null })} />
          </View>
        )}
        {there.length > 0 && (
          <View style={styles.section}>
            <Text accessibilityRole="header" style={styles.recent}>
              On your computer
            </Text>
            <View style={styles.grid}>
              {there.map((project) => (
                <ThereCard key={project.id} project={project} width={tile} />
              ))}
            </View>
          </View>
        )}
        {sections.map((section, i) => (
          <View key={section.title} style={styles.section}>
            <View style={styles.recentHeader}>
              <Text accessibilityRole="header" style={styles.recent}>
                {section.title}
              </Text>
              {i === 0 && <Text style={styles.count}>{shown.length === 1 ? '1 project' : `${shown.length} projects`}</Text>}
            </View>
            <View style={styles.grid}>
              {section.projects.map((project) => (
                <Card
                  key={project.path}
                  project={project}
                  width={tile}
                  selected={selection ? selection.includes(project.path) : null}
                  onPress={() => press(project)}
                />
              ))}
            </View>
          </View>
        ))}
      </Animated.ScrollView>
      <Animated.View pointerEvents="none" style={[styles.statusBar, { height: insets.top, opacity: underBar }]} />
      {selecting ? (
        <View style={[styles.actions, { bottom: tabTop + 22 }]}>
          <Act Icon={FolderInput} label="Move" projects={chosen} run={moveToCollection} />
          <Act Icon={Trash2} label="Delete" projects={chosen} run={trashProjects} />
        </View>
      ) : (
        <Button
          Icon={Plus}
          label="New project"
          height={NEW_PROJECT}
          onPress={() => router.push('/new')}
          style={[styles.newProject, { bottom: tabTop + 22 }]}
        />
      )}
      <CrashNotice bottom={tabTop + 12} />
      <ClashNotice bottom={tabTop + 12} />
      <NewAccountNotice bottom={tabTop + 12} />
    </View>
  );
}

const MENU = [{ name: 'menu', label: 'Rename, duplicate, move or delete' }];

/** All projects, then each collection; touching and holding one renames or deletes it. */
function Collections({ collections, current }: { collections: Collection[]; current: string | null }) {
  const chips: { id: string | null; name: string; collection?: Collection }[] = [
    { id: null, name: 'All' },
    ...collections.map((c) => ({ id: c.id, name: c.name, collection: c })),
  ];
  return (
    <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.chipRow} contentContainerStyle={styles.chips}>
      {chips.map(({ id, name, collection }) => {
        const on = id === current;
        const menu = collection && (() => collectionMenu(collection));
        return (
          <Pressable
            key={id ?? 'all'}
            accessibilityRole="radio"
            accessibilityState={{ selected: on }}
            accessibilityActions={menu && [{ name: 'menu', label: 'Rename or delete' }]}
            onAccessibilityAction={menu}
            hitSlop={{ top: 4, bottom: 4 }}
            onPress={() => useLibrary.setState({ collection: id, selection: null })}
            onLongPress={menu}
            style={[styles.chip, on && styles.chipOn]}>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.chipLabel, on && styles.chipLabelOn]}>
              {name}
            </Text>
          </Pressable>
        );
      })}
    </ScrollView>
  );
}

/** What the selected projects can have done to them at once, off with the reason while none is selected. */
function Act({
  Icon,
  label,
  projects,
  run,
}: {
  Icon: LucideIcon;
  label: string;
  projects: HomeProject[];
  run: (p: HomeProject[]) => void;
}) {
  const movable = label === 'Move' ? projects.filter((p) => !unreadable(p)) : projects;
  const reason =
    projects.length === 0 ? 'Choose projects first.' : movable.length === 0 ? "A project that can't be opened can't be moved." : null;
  return (
    <Button
      kind="raised"
      danger={label === 'Delete'}
      Icon={Icon}
      label={label}
      height={NEW_PROJECT}
      reason={reason}
      onPress={() => run(movable)}
      style={styles.act}
    />
  );
}

function Loading({ tile }: { tile: number }) {
  return (
    <View accessible accessibilityLabel="Loading projects" style={styles.section}>
      <View style={styles.grid}>
        {[0, 1, 2].map((i) => (
          <View key={i} style={[styles.thumb, { width: tile }]} />
        ))}
      </View>
    </View>
  );
}

function ListError({ why }: { why: string }) {
  return (
    <View style={styles.empty}>
      <Text style={styles.recent}>Your projects couldn't be listed</Text>
      <Text style={styles.emptyText}>{why}</Text>
      <Button kind="raised" label="Try again" onPress={refresh} />
    </View>
  );
}

/** What is wrong with a project's files, `over` its picture when it still has one. */
function Lost({ label, over }: { label: string; over: boolean }) {
  return (
    <View style={[styles.missing, over && styles.missingOver]}>
      <FileX size={22} color={over ? color.fg : color.muted} />
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={[styles.missingText, over && styles.missingTextOver]}>
        {label}
      </Text>
    </View>
  );
}

function Card({
  project,
  width,
  selected,
  onPress,
}: {
  project: HomeProject;
  width: number;
  /** Whether it is selected, or `null` while nothing is being selected. */
  selected: boolean | null;
  onPress: () => void;
}) {
  const broken = !!unreadable(project);
  const menu = () => projectMenu(project);
  return (
    <Pressable
      accessibilityRole={selected === null ? 'button' : 'checkbox'}
      accessibilityState={selected === null ? undefined : { checked: selected }}
      accessibilityLabel={selected === null ? `Open ${project.name}` : project.name}
      accessibilityActions={selected === null ? MENU : undefined}
      onAccessibilityAction={menu}
      onPress={onPress}
      onLongPress={selected === null ? menu : undefined}
      style={[styles.card, { width }]}>
      <View style={styles.thumb}>
        {project.poster && <Image source={{ uri: `file://${project.poster}` }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
        {(project.missing || broken) && <Lost label={broken ? unreadableLabel(project) : 'Media missing'} over={!!project.poster} />}
        {project.durationUs > 0 && (
          <View style={styles.duration}>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.durationLabel}>
              {time(project.durationUs)}
            </Text>
          </View>
        )}
        {selected && <View pointerEvents="none" style={styles.picked} />}
        {selected !== null && (
          <View style={[styles.select, selected && styles.selectOn]}>{selected && <Check size={14} color="#fff" strokeWidth={3} />}</View>
        )}
      </View>
      <View style={styles.caption}>
        <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.name}>
          {project.name}
        </Text>
        <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.date}>
          {when(project.modifiedMs)}
        </Text>
      </View>
    </Pressable>
  );
}

const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingHorizontal: EDGE, gap: 16 },
  statusBar: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.bg },
  waiting: {
    marginHorizontal: -EDGE,
    backgroundImage: `linear-gradient(180deg, ${color.panel} 0%, ${color.bg} 100%)`,
  },
  titleRow: { minHeight: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  chipRow: { flexGrow: 0, marginHorizontal: -EDGE },
  chips: { gap: 8, paddingHorizontal: EDGE },
  chip: { height: 36, maxWidth: 200, borderRadius: 18, paddingHorizontal: 14, justifyContent: 'center', backgroundColor: '#ffffff14' },
  chipOn: { backgroundColor: color.fg },
  chipLabel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  chipLabelOn: { color: '#000' },
  empty: { gap: 12, paddingVertical: 8 },
  emptyText: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  missing: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center', gap: 8 },
  missingOver: { backgroundColor: '#00000080' },
  missingText: { color: color.muted, fontFamily: font.medium, fontSize: 13, textAlign: 'center' },
  missingTextOver: { color: color.fg },
  reels: {
    minHeight: 60,
    paddingVertical: 10,
    borderRadius: 18,
    backgroundColor: color.panel,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    paddingLeft: 12,
    paddingRight: 16,
  },
  reelsIcon: { width: 36, height: 36, borderRadius: 10, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  reelsLabel: { flex: 1, color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  recentHeader: {
    paddingTop: 4,
    flexDirection: 'row',
    flexWrap: 'wrap',
    columnGap: 12,
    justifyContent: 'space-between',
    alignItems: 'center',
  },
  recent: { color: color.fg, fontFamily: font.bold, fontSize: 20, letterSpacing: -0.3 },
  count: { color: color.muted, fontFamily: font.medium, fontSize: 13, ...tabular },
  section: { gap: 16 },
  grid: { flexDirection: 'row', flexWrap: 'wrap', columnGap: GAP, rowGap: 16 },
  card: { gap: 6 },
  thumb: {
    aspectRatio: 9 / 16,
    borderRadius: 14,
    overflow: 'hidden',
    backgroundColor: color.raised,
    padding: 6,
    justifyContent: 'flex-end',
    alignItems: 'flex-end',
  },
  duration: { borderRadius: 6, paddingVertical: 2, paddingHorizontal: 6, backgroundColor: '#000000a0' },
  durationLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 11, ...tabular },
  caption: { gap: 1 },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  date: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
  picked: { ...StyleSheet.absoluteFill, borderRadius: 14, borderWidth: 3, borderColor: color.accent, backgroundColor: '#00000040' },
  select: {
    position: 'absolute',
    top: 6,
    right: 6,
    width: 24,
    height: 24,
    borderRadius: 12,
    borderWidth: 1.5,
    borderColor: '#ffffffd0',
    backgroundColor: '#00000040',
    alignItems: 'center',
    justifyContent: 'center',
  },
  selectOn: { backgroundColor: color.accentStrong, borderColor: '#fff' },
  newProject: { position: 'absolute', right: EDGE, width: 160 },
  actions: { position: 'absolute', left: EDGE, right: EDGE, flexDirection: 'row', gap: 10 },
  act: { flex: 1 },
});
