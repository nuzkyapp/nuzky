import { File } from 'expo-file-system';
import { Redirect, useFocusEffect, useRouter } from 'expo-router';
import { Check, ChevronRight, Ellipsis, FileX, FolderInput, Play, Plus, Scissors, Trash2, X, type LucideIcon } from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Image, PixelRatio, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { transformAtPlayhead } from '../../../src/lib/keyframes';
import { posterTime } from '../../../src/lib/time';
import { showActionSheet } from '../../src/ActionSheet';
import { StopWork, WorkLine, useWorking } from '../../src/components/WorkLine';
import { call, sameProject, useEngine } from '../../src/engine';
import { Glass } from '../../src/Glass';
import { CrashNotice, useGreeting } from '../../src/greet';
import {
  byName,
  collectionMenu,
  damaged,
  moveToCollection,
  newCollection,
  open,
  periodOf,
  projectMenu,
  refresh,
  trashProjects,
  useLibrary,
} from '../../src/library';
import { setSettings, useSettings } from '../../src/settings';
import { startTour } from '../../src/tour';
import type { Collection, HomeProject, Project } from '../../src/types';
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

export const aspect = ({ width, height }: { width: number; height: number }) => {
  const r = width / height;
  if (Math.abs(r - 9 / 16) < 0.02) return '9:16';
  if (Math.abs(r - 16 / 9) < 0.02) return '16:9';
  if (Math.abs(r - 1) < 0.02) return '1:1';
  if (Math.abs(r - 4 / 5) < 0.02) return '4:5';
  return `${width}×${height}`;
};

const EDGE = 20;
const COLUMNS = 3;
/** From this text size on the cards stand two in a row, so their names fit. */
const TWO_COLUMNS_FROM = 1.5;
const GAP = 10;
const RESUME_HEIGHT = 232;
const TAB_BAR = 62;
const NEW_PROJECT = 48;
const LONGEST = 1920;
/** From this many on, projects sorted by date show under titles such as Today. */
const GROUPED_FROM = 12;

type Area = { x: number; y: number; width: number; height: number };
type Box = { width: number; height: number };

const WHOLE: Area = { x: 0, y: 0, width: 1, height: 1 };

/** The part of the frame that the main video's clip at `tUs` covers. */
async function pictured(path: string, tUs: number): Promise<Area> {
  const project = JSON.parse(await new File(`file://${path}`).text()) as Project;
  const { width: cw, height: ch } = project.canvas;
  const clip = project.tracks.find((t) => t.id === 'main')?.clips.find((c) => c.startUs <= tUs && c.startUs + c.durationUs > tUs);
  if (clip?.content.type !== 'media') return WHOLE;
  const content = clip.content;
  const asset = project.assets.find((a) => a.id === content.assetId);
  const t = transformAtPlayhead(clip, tUs);
  if (!asset?.width || !asset.height || t.rotation % 360 !== 0) return WHOLE;
  const fit = Math.min(cw / asset.width, ch / asset.height) * t.scale;
  const [w, h] = [asset.width * fit, asset.height * fit];
  const [left, top] = [cw * (0.5 + t.x) - w / 2, ch * (0.5 + t.y) - h / 2];
  const crop = t.crop ?? { left: 0, top: 0, right: 0, bottom: 0 };
  const [x0, y0] = [Math.max(0, left + crop.left * w), Math.max(0, top + crop.top * h)];
  const [x1, y1] = [Math.min(cw, left + (1 - crop.right) * w), Math.min(ch, top + (1 - crop.bottom) * h)];
  if (x1 - x0 < 1 || y1 - y0 < 1) return WHOLE;
  return { x: x0 / cw, y: y0 / ch, width: (x1 - x0) / cw, height: (y1 - y0) / ch };
}

/** Where a picture of the shape `ratio` lies so `area` of it fills the box, a tall one around its upper third, where a
 * face is. */
function covering(area: Area, ratio: number, box: Box) {
  const width = Math.max(box.width / area.width, (box.height / area.height) * ratio);
  const height = width / ratio;
  const top = box.height / 2 - (area.y + area.height / 3) * height;
  return {
    width,
    height,
    left: box.width / 2 - (area.x + area.width / 2) * width,
    top: Math.min(-area.y * height, Math.max(box.height - (area.y + area.height) * height, top)),
  };
}

const pictures = new Map<string, { area: Area; uri?: string }>();

function usePicture(project: HomeProject | undefined, box: Box) {
  const path = project?.path;
  const [pw, ph, durationUs] = [project?.width ?? 0, project?.height ?? 0, project?.durationUs ?? 0];
  const key = `${path}:${project?.modifiedMs}:${box.width}x${box.height}`;
  /** The picture of its card, when that is a cover or when a file is gone and the frame itself could be black. */
  const still = project && (project.cover || project.missing) ? project.poster : null;
  const wanted = !!project && project.durationUs > 0 && (!project.missing || !!still);
  const [, redraw] = useState(0);
  useEffect(() => {
    if (!wanted || !path || still || pictures.has(key)) return;
    let live = true;
    (async () => {
      const tUs = posterTime(durationUs);
      const area = await pictured(path, tUs).catch(() => WHOLE);
      pictures.set(key, { area });
      if (live) redraw((n) => n + 1);
      const shown = covering(area, pw / ph, box);
      const scale = Math.min((shown.width / pw) * PixelRatio.get(), LONGEST / Math.max(pw, ph));
      const frame = await call<string>('projectFrame', {
        path,
        tUs,
        width: Math.round(pw * scale) & ~1,
        height: Math.round(ph * scale) & ~1,
      });
      pictures.set(key, { area, uri: `file://${frame}` });
      if (live) redraw((n) => n + 1);
    })().catch(() => {});
    return () => {
      live = false;
    };
  }, [key, wanted, still, path, pw, ph, durationUs, box]);
  // The file is gone once the cache was cleared: it is drawn again.
  const onError = () => {
    if (pictures.delete(key)) redraw((n) => n + 1);
  };
  if (wanted && still) {
    const ratio = project.cover ? (project.cover === 'cover_9x16' ? 9 / 16 : 16 / 9) : pw / ph;
    return { uri: `file://${still}`, style: covering(WHOLE, ratio, box), onError };
  }
  const picture = pictures.get(key);
  if (!wanted || !picture) return null;
  const uri = picture.uri ?? (project.poster ? `file://${project.poster}` : null);
  return uri ? { uri, style: covering(picture.area, pw / ph, box), onError } : null;
}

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

export default function Home() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const window = useWindowDimensions();
  const projects = useEngine((s) => s.projects);
  const collections = useEngine((s) => s.collections);
  const listError = useEngine((s) => s.listError);
  const { collection, selection } = useLibrary();
  const setUp = useSettings((s) => s.setUp);
  const sort = useSettings((s) => s.projectSort);
  const selecting = selection !== null;
  const whole = !selecting && collection === null;
  const working = useWorking();
  const openPath = useEngine((s) => s.snapshot?.path);
  const last = (working && projects?.find((p) => sameProject(p.path, openPath))) || projects?.find((p) => !damaged(p));
  const resumeBox = useMemo(() => ({ width: window.width - 2 * EDGE, height: RESUME_HEIGHT }), [window.width]);
  const resume = usePicture(whole ? last : undefined, resumeBox);
  const columns = window.fontScale >= TWO_COLUMNS_FROM ? 2 : COLUMNS;
  const tile = Math.floor((window.width - 2 * EDGE - (columns - 1) * GAP) / columns);
  const tabTop = Math.max(insets.bottom, 16) + TAB_BAR;
  const shown = useMemo(() => {
    const some = (projects ?? []).filter((p) => (collection === null ? !whole || p !== last : p.collection === collection));
    return sort === 'name' ? [...some].sort(byName) : some;
  }, [projects, collection, whole, last, sort]);
  const sections = useMemo(() => sectionsOf(shown, sort === 'recent', sort === 'name' ? 'By name' : 'Recent'), [shown, sort]);
  const count = collection === null ? (projects?.length ?? 0) : shown.length;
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

  if (!setUp) return <Redirect href="/setup" />;

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView
        contentInsetAdjustmentBehavior="never"
        contentContainerStyle={[styles.content, { paddingBottom: tabTop + 22 + NEW_PROJECT + 24 }]}>
        <View style={styles.titleRow}>
          <ScreenTitle large>{selection ? `${selection.length} selected` : 'Projects'}</ScreenTitle>
          {selecting ? (
            <GlassButton Icon={X} label="Stop selecting" onPress={() => useLibrary.setState({ selection: null })} />
          ) : (
            <GlassButton Icon={Ellipsis} label="More" onPress={more} />
          )}
        </View>
        {collections.length > 0 && <Collections collections={collections} current={collection} />}
        {projects === null && (listError ? <ListError why={listError} /> : <Loading tile={tile} />)}
        {whole && last && (
          <View>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={`Continue ${last.name}`}
              accessibilityActions={MENU}
              onAccessibilityAction={() => projectMenu(last)}
              onPress={() => press(last)}
              onLongPress={() => projectMenu(last)}
              style={styles.resume}>
              {resume && <Image source={{ uri: resume.uri }} onError={resume.onError} style={[styles.picture, resume.style]} />}
              {last.missing && <Lost label="Media missing" over={!!resume} />}
              <View pointerEvents="none" style={styles.scrim} />
              <View style={styles.resumeInfo}>
                <View style={styles.resumeText}>
                  <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.resumeTitle}>
                    {last.name}
                  </Text>
                  {working ? (
                    <WorkLine />
                  ) : (
                    <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.resumeMeta}>
                      {time(last.durationUs)}
                      {'  ·  '}
                      {aspect(last)}
                      {'  ·  '}
                      {when(last.modifiedMs)}
                    </Text>
                  )}
                </View>
                <Glass radius={20} tint="#26262a80" shadow={false}>
                  <Pressable accessible={false} onPress={() => press(last)} style={styles.continue}>
                    <Play size={15} color="#fff" />
                    <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.continueLabel}>
                      Continue
                    </Text>
                  </Pressable>
                </Glass>
              </View>
            </Pressable>
            {working && <StopWork />}
          </View>
        )}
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
        {sections.map((section, i) => (
          <View key={section.title} style={styles.section}>
            <View style={styles.recentHeader}>
              <Text accessibilityRole="header" style={styles.recent}>
                {section.title}
              </Text>
              {i === 0 && <Text style={styles.count}>{count === 1 ? '1 project' : `${count} projects`}</Text>}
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
      </ScrollView>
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
    </SafeAreaView>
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
  const movable = label === 'Move' ? projects.filter((p) => !damaged(p)) : projects;
  const reason = projects.length === 0 ? 'Choose projects first.' : movable.length === 0 ? "A damaged file can't be moved." : null;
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
      <View style={styles.resume} />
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
  const broken = !!damaged(project);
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
        {(project.missing || broken) && <Lost label={broken ? 'Damaged file' : 'Media missing'} over={!!project.poster} />}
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
  content: { paddingTop: 4, paddingHorizontal: EDGE, gap: 16 },
  titleRow: { minHeight: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12 },
  chipRow: { flexGrow: 0, marginHorizontal: -EDGE },
  chips: { gap: 8, paddingHorizontal: EDGE },
  chip: { height: 36, maxWidth: 200, borderRadius: 18, paddingHorizontal: 14, justifyContent: 'center', backgroundColor: '#ffffff14' },
  chipOn: { backgroundColor: color.fg },
  chipLabel: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  chipLabelOn: { color: '#000' },
  empty: { gap: 12, paddingVertical: 8 },
  emptyText: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  resume: { height: RESUME_HEIGHT, borderRadius: 24, overflow: 'hidden', backgroundColor: color.raised },
  picture: { position: 'absolute' },
  scrim: {
    position: 'absolute',
    left: 0,
    right: 0,
    top: 96,
    bottom: 0,
    backgroundImage: 'linear-gradient(180deg, #00000000 0%, #000000a6 40%, #000000d9 100%)',
  },
  resumeInfo: {
    position: 'absolute',
    left: 16,
    right: 16,
    top: 150,
    flexDirection: 'row',
    alignItems: 'flex-end',
    justifyContent: 'space-between',
    gap: 12,
  },
  resumeText: { flexShrink: 1, gap: 4 },
  resumeTitle: { color: '#fff', fontFamily: font.bold, fontSize: 22, letterSpacing: -0.4 },
  resumeMeta: { color: '#ffffffcc', fontFamily: font.medium, fontSize: 13, ...tabular },
  continue: { height: 40, paddingHorizontal: 16, gap: 6, flexDirection: 'row', alignItems: 'center' },
  continueLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 15 },
  missing: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center', gap: 8 },
  missingOver: { backgroundColor: '#00000080' },
  missingText: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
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
