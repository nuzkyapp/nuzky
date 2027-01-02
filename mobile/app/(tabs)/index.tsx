import { Redirect, useFocusEffect, useRouter } from 'expo-router';
import { ArrowDownAZ, Check, ChevronRight, CircleCheck, Clock, Ellipsis, FileX, FolderInput, FolderPlus, GalleryVerticalEnd, Play, Plus, Trash2, X, type LucideIcon } from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Animated, Image, Pressable, StyleSheet, Text, View, type GestureResponderEvent } from 'react-native';

import { daysAgo, whenLabel } from '../../../src/lib/time';
import { LastProject, contentPad, useTallest } from '../../src/components/LastProject';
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
import { hasRail, leftPageOf, useRoom, useSides, useWhole } from '../../src/layout';
import { showMenu, type MenuItem } from '../../src/Menu';
import { useNearby } from '../../src/nearby';
import { RailButton } from '../../src/Rail';
import { EdgeButtons, useTabTop } from '../../src/Screen';
import { setSettings, useSettings } from '../../src/settings';
import { startIntro } from '../../src/intro';
import { listedIn, useHasTeams, useShownTeam } from '../../src/teams';
import { HomeSwitcher, useTeamItems } from '../../src/team/parts';
import { TemplateRow } from '../../src/team/TemplateCard';
import type { Collection, HomeProject } from '../../src/types';
import { FIXED_TEXT, LARGE_TEXT, choice, color, font, time, timecode } from '../../src/theme';
import { WholeRow } from '../../src/WholeRow';
import { Button, GlassButton, ScreenTitle } from '../../src/ui';
import { useBack } from '../../src/useBack';
import { useWelcome } from '../../src/welcome/steps';

const DATE = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short' });
const DATE_YEAR = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric' });

/** When a project was edited, by the calendar's days as on the desktop. */
const when = (ms: number) => {
  const now = Date.now();
  if (daysAgo(ms, now) < 7) return whenLabel(ms, now).replace('Just now', 'just now');
  return (new Date(ms).getFullYear() === new Date(now).getFullYear() ? DATE : DATE_YEAR).format(ms);
};

const EDGE = 20;
const COLUMNS = 3;
/** From this text size on the cards stand two in a row, so their names fit. */
const TWO_COLUMNS_FROM = 1.5;
/** The least a card of a wide window takes, which has room for more of them. */
const CARD_LEAST = 130;
const GAP = 10;
/** The picture of a card beside the last project, lower so that more rows show. */
const CARD_SHAPE = 114 / 170;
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
  const router = useRouter();
  const { fontScale } = useRoom();
  const whole = useWhole();
  const { insets, layout } = whole;
  const rail = hasRail(layout);
  const leftPage = leftPageOf(whole);
  const sides = useSides();
  const pad = leftPage ? { left: sides.left + 21, right: sides.right + 8 } : rail ? contentPad(whole) : { left: EDGE, right: EDGE };
  const all = useEngine((s) => s.projects);
  const everyCollection = useEngine((s) => s.collections);
  const hasTeams = useHasTeams();
  const team = useShownTeam();
  const hasTemplates = useTeamItems(team?.team.id)?.some(({ item }) => item.kind === 'template');
  const teamId = team?.team.id ?? null;
  const projects = useMemo(() => all?.filter((p) => listedIn(p, teamId)) ?? null, [all, teamId]);
  /** Without those that hold only projects shown elsewhere. */
  const collections = useMemo(
    () => everyCollection.filter((c) => projects?.some((p) => p.collection === c.id) || (!teamId && !all?.some((p) => p.collection === c.id))),
    [everyCollection, projects, all, teamId],
  );
  const listError = useEngine((s) => s.listError);
  const { collection: chosenCollection, selection } = useLibrary();
  const collection = collections.some((c) => c.id === chosenCollection) ? chosenCollection : null;
  const welcome = useWelcome((s) => s.due);
  const nearby = useNearby((s) => s.status);
  const changedOn = (p: HomeProject) => Object.entries(nearby?.changedOn ?? {}).find(([path]) => sameProject(path, p.path))?.[1];
  const sort = useSettings((s) => s.projectSort);
  const selecting = selection !== null;
  const allShown = !selecting && collection === null;
  const working = useWorking();
  const there = allShown ? (nearby?.there ?? []) : [];
  const openPath = useEngine((s) => s.snapshot?.path);
  // Work on the open project shows here whoever the project is for, as Stop is here.
  const last = (working && all?.find((p) => sameProject(p.path, openPath))) || projects?.find((p) => !unreadable(p));
  const led = allShown && (projects === null ? !listError : !!last);
  /** The last project has the left page to itself, whatever the right one shows. */
  const beside = !!leftPage && !!last;
  const tallest = useTallest();
  const [scrollY] = useState(() => new Animated.Value(0));
  const [nameTop, setNameTop] = useState(tallest);
  const nameUnderBar = Math.max(61, nameTop - insets.top);
  const underBar = led
    ? scrollY.interpolate({ inputRange: [nameUnderBar - 60, nameUnderBar], outputRange: [0, 1], extrapolate: 'clamp' })
    : 1;
  const room = whole.width - pad.left - pad.right;
  const most = layout === 'phone' ? COLUMNS : Math.max(COLUMNS, Math.floor((room + GAP) / (CARD_LEAST + GAP)));
  const columns = fontScale >= TWO_COLUMNS_FROM ? 2 : most;
  const tile = Math.floor((room - (columns - 1) * GAP) / columns);
  const shape = leftPage ? CARD_SHAPE : undefined;
  const tabTop = useTabTop();
  const floats = tabTop + (rail ? 8 : 22);
  const shown = useMemo(() => {
    const some = (projects ?? []).filter((p) => (collection === null ? !allShown || p !== last : p.collection === collection));
    return sort === 'name' ? [...some].sort(byName) : some;
  }, [projects, collection, allShown, last, sort]);
  const sections = useMemo(() => sectionsOf(shown, sort === 'recent', sort === 'name' ? 'By name' : 'Recent'), [shown, sort]);
  const chosen = (projects ?? []).filter((p) => selection?.includes(p.path));

  useFocusEffect(
    useCallback(() => {
      refresh();
    }, []),
  );
  useGreeting();
  useEffect(() => useLibrary.setState({ collection: null, selection: null }), [teamId]);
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
    if (await open(project)) router.navigate('/editor');
  };

  const reels = allShown && !team && projects !== null && (
    <Pressable accessibilityRole="button" onPress={() => router.push('/reels-from-video')} style={[styles.reels, beside && styles.reelsOver]}>
      <View style={styles.reelsIcon}>
        <GalleryVerticalEnd size={18} color={color.fg} />
      </View>
      <Text style={styles.reelsLabel}>Make reels from a long video</Text>
      <ChevronRight size={18} color={color.subtle} />
    </Pressable>
  );
  const stop = <GlassButton Icon={X} label="Stop selecting" onPress={() => useLibrary.setState({ selection: null })} />;

  const more = (event: GestureResponderEvent) => {
    const sorts: MenuItem =
      sort === 'name'
        ? { Icon: Clock, label: 'Sort by last opened', run: () => setSettings({ projectSort: 'recent' }) }
        : { Icon: ArrowDownAZ, label: 'Sort by name', run: () => setSettings({ projectSort: 'name' }) };
    const select = { Icon: CircleCheck, label: 'Select projects', run: () => useLibrary.setState({ selection: [] }) };
    showMenu(event, [
      ...(projects?.length ? [sorts, select] : []),
      { Icon: FolderPlus, label: 'New collection…', run: () => newCollection() },
      { Icon: Trash2, label: 'Trash', run: () => router.push('/trash') },
    ]);
  };

  if (welcome) return <Redirect href="/welcome" />;

  return (
    <View style={styles.screen}>
      <Animated.ScrollView
        contentInsetAdjustmentBehavior="never"
        scrollEventThrottle={16}
        onScroll={Animated.event([{ nativeEvent: { contentOffset: { y: scrollY } } }], { useNativeDriver: true })}
        automaticallyAdjustsScrollIndicatorInsets={!rail}
        scrollIndicatorInsets={rail ? { right: sides.right } : undefined}
        contentContainerStyle={[
          styles.content,
          leftPage && { minHeight: whole.height },
          {
            paddingLeft: pad.left,
            paddingRight: pad.right,
            paddingTop: leftPage ? insets.top + 22 : led ? 0 : insets.top + 4,
            paddingBottom: rail ? floats + (selecting ? NEW_PROJECT + 16 : 16) : tabTop + 22 + NEW_PROJECT + 24,
          },
        ]}>
        {(led || beside) && last && (
          <LastProject
            key={last.path}
            project={last}
            edited={editedLine(when(last.modifiedMs).replace('Yesterday', 'yesterday'), changedOn(last))}
            working={working}
            scrollY={scrollY}
            onNameTop={setNameTop}
            switcher={hasTeams && <HomeSwitcher />}
            foot={reels}
            off={selecting}
            onOpen={() => press(last)}
            onMore={rail && layout !== 'sideways' ? undefined : more}
          />
        )}
        {led && !last && <View style={[styles.waiting, leftPage ? [styles.waitingBeside, leftPage, { top: 0, height: whole.height }] : { marginLeft: -pad.left, marginRight: -pad.right, height: tallest }]} />}
        {selecting && beside && (
          <View style={styles.titleRow}>
            <ScreenTitle>{`${selection.length} selected`}</ScreenTitle>
          </View>
        )}
        {!led && !beside && (
          <View style={[styles.titleRow, leftPage && [styles.titleBeside, { top: leftPage.top + 22, left: leftPage.left + 28, width: leftPage.width - 56 }]]}>
            {selection || !hasTeams ? <ScreenTitle>{selection ? `${selection.length} selected` : 'Projects'}</ScreenTitle> : <HomeSwitcher />}
            {(!rail || layout === 'sideways') && (selecting ? stop : <GlassButton Icon={Ellipsis} label="More" onPress={more} />)}
          </View>
        )}
        {allShown && <ComputerRow />}
        {collections.length > 0 && <Collections collections={collections} current={collection} />}
        {projects === null && (listError ? <ListError why={listError} /> : <Loading tile={tile} shape={shape} />)}
        {allShown && team && projects !== null && <TemplateRow team={team} />}
        {projects?.length === 0 && team && (
          <View style={styles.empty}>
            <Text style={styles.recent}>Start your first {team.team.name} video</Text>
            <Text style={styles.emptyText}>
              {hasTemplates ? 'Pick a template and put your videos in, or start an empty project. Only you see them.' : 'New projects you start here follow the style of the team. Only you see them.'}
            </Text>
          </View>
        )}
        {projects?.length === 0 && !team && (
          <View style={styles.empty}>
            <Text style={styles.recent}>Start your first video</Text>
            <Button kind="raised" Icon={Play} label="Play the intro" onPress={() => startIntro(router)} />
          </View>
        )}
        {!beside && reels}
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
                <ThereCard key={project.id} project={project} width={tile} shape={shape} />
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
                  shape={shape}
                  selected={selection ? selection.includes(project.path) : null}
                  onPress={() => press(project)}
                />
              ))}
            </View>
          </View>
        ))}
      </Animated.ScrollView>
      <Animated.View key={led ? 'fading' : 'solid'} pointerEvents="none" style={[styles.statusBar, { height: insets.top, left: leftPage ? leftPage.left + leftPage.width : 0, opacity: underBar }]} />
      {selecting ? (
        // Android keeps the size a label was fitted to while the window changed, so the buttons start anew in another layout.
        <View key={layout} style={[styles.actions, { left: pad.left, right: pad.right, bottom: floats }]}>
          <Act Icon={FolderInput} label="Move" projects={chosen} run={moveToCollection} />
          <Act Icon={Trash2} label="Move to Trash" projects={chosen} run={trashProjects} />
        </View>
      ) : rail ? null : (
        <Button
          Icon={Plus}
          label="New project"
          height={NEW_PROJECT}
          onPress={() => router.push('/new')}
          style={[styles.newProject, { bottom: tabTop + 22 }]}
        />
      )}
      {rail && (
        <EdgeButtons order={-1}>
          <RailButton
            kind="main"
            Icon={Plus}
            label="New project"
            reason={selecting ? 'Stop selecting projects first.' : null}
            onPress={() => router.push('/new')}
          />
        </EdgeButtons>
      )}
      {rail && layout !== 'sideways' && (
        <EdgeButtons order={1}>{selecting ? stop : <GlassButton Icon={Ellipsis} label="More" onPress={more} />}</EdgeButtons>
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
    <WholeRow inset={EDGE} style={styles.chipRow}>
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
            style={[styles.chip, choice.chip, on && choice.on]}>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.chipLabel, choice.label, on && choice.labelOn]}>
              {name}
            </Text>
          </Pressable>
        );
      })}
    </WholeRow>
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
    <View style={styles.act}>
      <Button
        kind="raised"
        danger={label === 'Move to Trash'}
        Icon={Icon}
        label={label}
        height={NEW_PROJECT}
        reason={reason}
        onPress={() => run(movable)}
      />
    </View>
  );
}

function Loading({ tile, shape }: { tile: number; shape?: number }) {
  return (
    <View accessible accessibilityLabel="Loading projects" style={styles.section}>
      <View style={styles.grid}>
        {[0, 1, 2].map((i) => (
          <View key={i} style={[styles.thumb, { width: tile }, !!shape && { aspectRatio: shape }]} />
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
  shape,
  selected,
  onPress,
}: {
  project: HomeProject;
  width: number;
  /** Of its picture, 9:16 without it. */
  shape?: number;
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
      <View style={[styles.thumb, !!shape && { aspectRatio: shape }]}>
        {project.poster && <Image source={{ uri: `file://${project.poster}` }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
        {(project.missing || broken) && <Lost label={broken ? unreadableLabel(project) : 'Media missing'} over={!!project.poster} />}
        {project.durationUs > 0 && (
          <View style={styles.duration}>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.durationLabel}>
              {timecode(project.durationUs, false)}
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
        <Text numberOfLines={project.teamLeft ? 2 : 1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.date}>
          {when(project.modifiedMs)}
          {project.teamLeft && project.team && ` · Was for ${project.team.name}`}
        </Text>
      </View>
    </Pressable>
  );
}

const tabular = { fontVariant: ['tabular-nums' as const] };

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { gap: 16 },
  statusBar: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.bg },
  waiting: {
    backgroundImage: `linear-gradient(180deg, ${color.panel} 0%, ${color.bg} 100%)`,
  },
  waitingBeside: { position: 'absolute', marginHorizontal: 0 },
  titleBeside: { position: 'absolute' },
  titleRow: { minHeight: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  chipRow: { marginHorizontal: -EDGE },
  chip: { height: 36, maxWidth: 200, borderRadius: 18, paddingHorizontal: 14, justifyContent: 'center' },
  chipLabel: { fontFamily: font.medium, fontSize: 13 },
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
  reelsOver: { backgroundColor: '#26262ae6', borderWidth: 1, borderColor: color.rim },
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
  durationLabel: { color: '#fff', fontFamily: font.monoSemibold, fontSize: 11 },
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
  actions: { position: 'absolute', flexDirection: 'row', gap: 10 },
  act: { flex: 1, borderRadius: NEW_PROJECT / 2, backgroundColor: color.bg },
});
