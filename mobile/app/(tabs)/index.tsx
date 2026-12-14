import { Redirect, useFocusEffect, useRouter } from 'expo-router';
import { ChevronRight, FileX, Plus, Scissors, Search } from 'lucide-react-native';
import { useCallback } from 'react';
import { Image, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { loadProjects, message, openProject, useEngine } from '../../src/engine';
import { useSettings } from '../../src/settings';
import type { ProjectSummary } from '../../src/types';
import { color, font, liquidGlass, time } from '../../src/theme';

export type HomeProject = ProjectSummary & { width: number; height: number; poster: string | null; missing: boolean };

const ago = (ms: number) => {
  const minutes = Math.round((Date.now() - ms) / 60000);
  if (minutes < 1) return 'Edited just now';
  if (minutes < 60) return `Edited ${minutes} min ago`;
  if (minutes < 60 * 24) return `Edited ${Math.round(minutes / 60)} h ago`;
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

export default function Home() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const projects = useEngine((s) => s.projects) as HomeProject[] | null;
  const setUp = useSettings((s) => s.setUp);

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

  const columns: [HomeProject[], HomeProject[]] = [[], []];
  const heights = [0, 0];
  for (const project of projects ?? []) {
    const side = heights[0] <= heights[1] ? 0 : 1;
    columns[side].push(project);
    heights[side] += project.height / project.width + 0.3;
  }

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <ScrollView
        contentInsetAdjustmentBehavior="never"
        contentContainerStyle={[styles.content, { paddingTop: 4, paddingBottom: insets.bottom + 96 }]}>
        <View style={styles.header}>
          <Text style={styles.title}>Projects</Text>
          {!liquidGlass && (
            <Pressable accessibilityLabel="Search projects" onPress={() => router.push('/search')} style={styles.search}>
              <Search size={18} color={color.fg} />
            </Pressable>
          )}
        </View>
        <Pressable accessibilityRole="button" onPress={() => router.push('/new')} style={styles.newProject}>
          <View style={styles.plus}>
            <Plus size={26} color="#fff" />
          </View>
          <Text style={styles.newLabel}>New project</Text>
        </Pressable>
        <Pressable accessibilityRole="button" onPress={() => router.push('/reels-from-video')} style={styles.reels}>
          <View style={styles.reelsIcon}>
            <Scissors size={17} color="#fff" />
          </View>
          <Text style={styles.reelsLabel}>Make reels from a long video</Text>
          <ChevronRight size={18} color={color.muted} />
        </Pressable>
        {projects && projects.length > 0 && (
          <>
            <View style={styles.recentHeader}>
              <Text style={styles.recent}>Recent</Text>
            </View>
            <View style={styles.grid}>
              {columns.map((column, i) => (
                <View key={i} style={styles.column}>
                  {column.map((project) => (
                    <Card key={project.path} project={project} onPress={() => open(project.path)} />
                  ))}
                </View>
              ))}
            </View>
          </>
        )}
      </ScrollView>
    </SafeAreaView>
  );
}

function Card({ project, onPress }: { project: HomeProject; onPress: () => void }) {
  const tall = project.height > project.width;
  return (
    <Pressable accessibilityRole="button" accessibilityLabel={`Open ${project.name}`} onPress={onPress} style={styles.card}>
      <View style={[styles.thumb, { height: tall ? 300 : 100 }]}>
        {project.poster && !project.missing && <Image source={{ uri: `file://${project.poster}` }} style={StyleSheet.absoluteFill} />}
        {project.missing && (
          <View style={styles.missing}>
            <FileX size={22} color={color.muted} />
            <Text style={styles.missingText}>Media missing</Text>
          </View>
        )}
        <View style={styles.badge}>
          <Text style={styles.badgeText}>{aspect(project)}</Text>
        </View>
        {project.durationUs > 0 && (
          <View style={styles.duration}>
            <Text style={styles.badgeText}>{time(project.durationUs)}</Text>
          </View>
        )}
      </View>
      <View style={styles.info}>
        <Text numberOfLines={1} style={styles.name}>
          {project.name}
        </Text>
        <Text style={styles.date}>{ago(project.modifiedMs)}</Text>
      </View>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  missing: { position: 'absolute', top: 0, right: 0, bottom: 0, left: 0, alignItems: 'center', justifyContent: 'center', gap: 8 },
  missingText: { color: color.muted, fontFamily: font.medium, fontSize: 13 },
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingHorizontal: 16, gap: 16 },
  header: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 28, letterSpacing: -0.4 },
  search: { width: 36, height: 36, borderRadius: 18, backgroundColor: color.panel, alignItems: 'center', justifyContent: 'center' },
  newProject: {
    height: 80,
    borderRadius: 18,
    backgroundColor: color.accentStrong,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 14,
    paddingHorizontal: 20,
  },
  reels: {
    height: 56,
    borderRadius: 14,
    backgroundColor: color.panel,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    paddingHorizontal: 14,
  },
  reelsIcon: { width: 32, height: 32, borderRadius: 9, backgroundColor: color.captions, alignItems: 'center', justifyContent: 'center' },
  reelsLabel: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  plus: { width: 48, height: 48, borderRadius: 24, backgroundColor: '#ffffff26', alignItems: 'center', justifyContent: 'center' },
  newLabel: { color: '#fff', fontFamily: font.bold, fontSize: 20 },
  recentHeader: { paddingTop: 8 },
  recent: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  grid: { flexDirection: 'row', gap: 12 },
  column: { flex: 1, gap: 14 },
  card: { gap: 8 },
  thumb: {
    borderRadius: 12,
    overflow: 'hidden',
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: '#ffffff1f',
    backgroundColor: color.raised,
    padding: 6,
    justifyContent: 'space-between',
  },
  badge: {
    alignSelf: 'flex-start',
    height: 20,
    borderRadius: 10,
    paddingHorizontal: 7,
    justifyContent: 'center',
    backgroundColor: '#1c1c20b8',
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: '#ffffff1f',
  },
  duration: {
    alignSelf: 'flex-end',
    height: 20,
    borderRadius: 10,
    paddingHorizontal: 7,
    justifyContent: 'center',
    backgroundColor: '#1c1c20b8',
  },
  badgeText: { color: color.fg, fontFamily: font.semibold, fontSize: 11 },
  info: { gap: 2 },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  date: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
});
