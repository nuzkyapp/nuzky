import { Redirect, useFocusEffect, useRouter } from 'expo-router';
import { ChevronRight, FileX, Play, Plus, Scissors } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { Image, PixelRatio, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { call, loadProjects, message, openProject, useEngine } from '../../src/engine';
import { Glass } from '../../src/Glass';
import { useSettings } from '../../src/settings';
import type { ProjectSummary } from '../../src/types';
import { color, font, time } from '../../src/theme';
import { Button, ScreenTitle } from '../../src/ui';

export type HomeProject = ProjectSummary & { width: number; height: number; poster: string | null; missing: boolean };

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
const GAP = 10;
const RESUME_HEIGHT = 232;
const TAB_BAR = 62;
const NEW_PROJECT = 48;
const LONGEST = 1280;

const pictures = new Map<string, string>();

function usePicture(project: HomeProject | undefined, box: { width: number; height: number }) {
  const fill = project ? Math.max(box.width / project.width, box.height / project.height) * PixelRatio.get() : 0;
  const scale = project ? Math.min(fill, LONGEST / Math.max(project.width, project.height)) : 0;
  const path = project?.path;
  const width = project ? Math.round(project.width * scale) & ~1 : 0;
  const height = project ? Math.round(project.height * scale) & ~1 : 0;
  const key = `${path}:${project?.modifiedMs}:${width}x${height}`;
  const wanted = !!project && !project.missing && project.durationUs > 0;
  const [, redraw] = useState(0);
  useEffect(() => {
    if (!wanted || pictures.has(key)) return;
    let live = true;
    call<string>('projectFrame', { path, tUs: 0, width, height })
      .then((frame) => {
        pictures.set(key, `file://${frame}`);
        if (live) redraw((n) => n + 1);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [key, wanted, path, width, height]);
  if (!wanted) return null;
  return pictures.get(key) ?? (project.poster ? `file://${project.poster}` : null);
}

export default function Home() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const window = useWindowDimensions();
  const projects = useEngine((s) => s.projects) as HomeProject[] | null;
  const setUp = useSettings((s) => s.setUp);
  const [last, ...others] = projects ?? [];
  const resume = usePicture(last, { width: window.width - 2 * EDGE, height: RESUME_HEIGHT });
  const tile = (window.width - 2 * EDGE - (COLUMNS - 1) * GAP) / COLUMNS;
  const tabTop = Math.max(insets.bottom, 16) + TAB_BAR;

  useFocusEffect(
    useCallback(() => {
      loadProjects().catch((e) => useEngine.setState({ error: message(e) }));
    }, []),
  );

  const open = async (path: string) => {
    try {
      await openProject(path);
      router.push('/editor');
    } catch (e) {
      useEngine.setState({ error: message(e) });
    }
  };

  if (!setUp) return <Redirect href="/setup" />;

  const rows: HomeProject[][] = [];
  for (let i = 0; i < others.length; i += COLUMNS) rows.push(others.slice(i, i + COLUMNS));

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView
        contentInsetAdjustmentBehavior="never"
        contentContainerStyle={[styles.content, { paddingBottom: tabTop + 22 + NEW_PROJECT + 24 }]}>
        <View style={styles.titleRow}>
          <ScreenTitle large>Projects</ScreenTitle>
        </View>
        {last && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`Continue ${last.name}`}
            onPress={() => open(last.path)}
            style={styles.resume}>
            {resume && <Image source={{ uri: resume }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
            {last.missing && <Missing />}
            <View pointerEvents="none" style={styles.scrim} />
            <View style={styles.resumeInfo}>
              <View style={styles.resumeText}>
                <Text numberOfLines={1} style={styles.resumeTitle}>
                  {last.name}
                </Text>
                <Text numberOfLines={1} style={styles.resumeMeta}>
                  {time(last.durationUs)}
                  {'  ·  '}
                  {aspect(last)}
                  {'  ·  '}
                  {when(last.modifiedMs)}
                </Text>
              </View>
              <Glass radius={20} tint="#26262a80" shadow={false}>
                <Pressable accessible={false} onPress={() => open(last.path)} style={styles.continue}>
                  <Play size={15} color="#fff" />
                  <Text style={styles.continueLabel}>Continue</Text>
                </Pressable>
              </Glass>
            </View>
          </Pressable>
        )}
        <Pressable accessibilityRole="button" onPress={() => router.push('/reels-from-video')} style={styles.reels}>
          <View style={styles.reelsIcon}>
            <Scissors size={18} color={color.fg} />
          </View>
          <Text style={styles.reelsLabel}>Make reels from a long video</Text>
          <ChevronRight size={18} color={color.subtle} />
        </Pressable>
        {others.length > 0 && (
          <View style={styles.recentHeader}>
            <Text style={styles.recent}>Recent</Text>
            <Text style={styles.count}>{projects!.length === 1 ? '1 project' : `${projects!.length} projects`}</Text>
          </View>
        )}
        {rows.map((row) => (
          <View key={row[0].path} style={styles.row}>
            {row.map((project) => (
              <Card key={project.path} project={project} width={tile} onPress={() => open(project.path)} />
            ))}
          </View>
        ))}
      </ScrollView>
      <Button
        Icon={Plus}
        label="New project"
        height={NEW_PROJECT}
        onPress={() => router.push('/new')}
        style={[styles.newProject, { bottom: tabTop + 22 }]}
      />
    </SafeAreaView>
  );
}

function Missing() {
  return (
    <View style={styles.missing}>
      <FileX size={22} color={color.muted} />
      <Text style={styles.missingText}>Media missing</Text>
    </View>
  );
}

function Card({ project, width, onPress }: { project: HomeProject; width: number; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={`Open ${project.name}`} onPress={onPress} style={[styles.card, { width }]}>
      <View style={styles.thumb}>
        {project.poster && !project.missing && (
          <Image source={{ uri: `file://${project.poster}` }} style={StyleSheet.absoluteFill} resizeMode="cover" />
        )}
        {project.missing && <Missing />}
        {project.durationUs > 0 && (
          <View style={styles.duration}>
            <Text style={styles.durationLabel}>{time(project.durationUs)}</Text>
          </View>
        )}
      </View>
      <View style={styles.caption}>
        <Text numberOfLines={1} style={styles.name}>
          {project.name}
        </Text>
        <Text numberOfLines={1} style={styles.date}>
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
  titleRow: { minHeight: 44, flexDirection: 'row', alignItems: 'center' },
  resume: { height: RESUME_HEIGHT, borderRadius: 24, overflow: 'hidden', backgroundColor: color.raised },
  scrim: {
    position: 'absolute',
    left: 0,
    right: 0,
    top: 96,
    bottom: 0,
    backgroundImage: 'linear-gradient(180deg, #00000000 0%, #000000b8 100%)',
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
  missingText: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  reels: {
    height: 60,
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
  recentHeader: { paddingTop: 4, flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  recent: { color: color.fg, fontFamily: font.bold, fontSize: 20, letterSpacing: -0.3 },
  count: { color: color.muted, fontFamily: font.medium, fontSize: 13, ...tabular },
  row: { flexDirection: 'row', gap: GAP },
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
  newProject: { position: 'absolute', right: EDGE, width: 160 },
});
