import { File } from 'expo-file-system';
import { Redirect, useFocusEffect, useRouter } from 'expo-router';
import { ChevronRight, FileX, Play, Plus, Scissors } from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Image, PixelRatio, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { StopWork, WorkLine, useWorking } from '../../src/components/WorkLine';
import { call, loadProjects, message, openProject, sameProject, useEngine } from '../../src/engine';
import { Glass } from '../../src/Glass';
import { useSettings } from '../../src/settings';
import type { Project, ProjectSummary } from '../../src/types';
import { color, font, time } from '../../src/theme';
import { Button, ScreenTitle } from '../../src/ui';

export type HomeProject = ProjectSummary & {
  width: number;
  height: number;
  poster: string | null;
  cover: string | null;
  missing: boolean;
};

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
const LONGEST = 1920;

type Area = { x: number; y: number; width: number; height: number };
type Box = { width: number; height: number };

const WHOLE: Area = { x: 0, y: 0, width: 1, height: 1 };

async function pictured(path: string): Promise<Area> {
  const project = JSON.parse(await new File(`file://${path}`).text()) as Project;
  const { width: cw, height: ch } = project.canvas;
  const clip = project.tracks.find((t) => t.id === 'main')?.clips.find((c) => c.startUs <= 0 && c.startUs + c.durationUs > 0);
  if (clip?.content.type !== 'media') return WHOLE;
  const content = clip.content;
  const asset = project.assets.find((a) => a.id === content.assetId);
  const t = clip.keyframes[0]?.transform ?? content.transform;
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

function covering(area: Area, ratio: number, box: Box) {
  const width = Math.max(box.width / area.width, (box.height / area.height) * ratio);
  const height = width / ratio;
  return {
    width,
    height,
    left: box.width / 2 - (area.x + area.width / 2) * width,
    top: box.height / 2 - (area.y + area.height / 2) * height,
  };
}

const pictures = new Map<string, { area: Area; uri?: string }>();

function usePicture(project: HomeProject | undefined, box: Box) {
  const path = project?.path;
  const [pw, ph] = [project?.width ?? 0, project?.height ?? 0];
  const key = `${path}:${project?.modifiedMs}:${box.width}x${box.height}`;
  const wanted = !!project && !project.missing && project.durationUs > 0;
  const cover = project?.cover && project.poster ? project.poster : null;
  const [, redraw] = useState(0);
  useEffect(() => {
    if (!wanted || !path || cover || pictures.has(key)) return;
    let live = true;
    (async () => {
      const area = await pictured(path).catch(() => WHOLE);
      pictures.set(key, { area });
      if (live) redraw((n) => n + 1);
      const shown = covering(area, pw / ph, box);
      const scale = Math.min((shown.width / pw) * PixelRatio.get(), LONGEST / Math.max(pw, ph));
      const frame = await call<string>('projectFrame', {
        path,
        tUs: 0,
        width: Math.round(pw * scale) & ~1,
        height: Math.round(ph * scale) & ~1,
      });
      pictures.set(key, { area, uri: `file://${frame}` });
      if (live) redraw((n) => n + 1);
    })().catch(() => {});
    return () => {
      live = false;
    };
  }, [key, wanted, cover, path, pw, ph, box]);
  if (wanted && cover) return { uri: `file://${cover}`, style: { left: 0, top: 0, width: box.width, height: box.height } };
  const picture = pictures.get(key);
  if (!wanted || !picture) return null;
  const uri = picture.uri ?? (project.poster ? `file://${project.poster}` : null);
  return uri ? { uri, style: covering(picture.area, pw / ph, box) } : null;
}

export default function Home() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const window = useWindowDimensions();
  const projects = useEngine((s) => s.projects) as HomeProject[] | null;
  const setUp = useSettings((s) => s.setUp);
  const working = useWorking();
  const openPath = useEngine((s) => s.snapshot?.path);
  const last = (working && projects?.find((p) => sameProject(p.path, openPath))) || projects?.[0];
  const others = (projects ?? []).filter((p) => p !== last);
  const resumeBox = useMemo(() => ({ width: window.width - 2 * EDGE, height: RESUME_HEIGHT }), [window.width]);
  const resume = usePicture(last, resumeBox);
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
          <View>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={`Continue ${last.name}`}
              onPress={() => open(last.path)}
              style={styles.resume}>
              {resume && <Image source={{ uri: resume.uri }} style={[styles.picture, resume.style]} />}
              {last.missing && <Missing />}
              <View pointerEvents="none" style={styles.scrim} />
              <View style={styles.resumeInfo}>
                <View style={styles.resumeText}>
                  <Text numberOfLines={1} style={styles.resumeTitle}>
                    {last.name}
                  </Text>
                  {working ? (
                    <WorkLine />
                  ) : (
                    <Text numberOfLines={1} style={styles.resumeMeta}>
                      {time(last.durationUs)}
                      {'  ·  '}
                      {aspect(last)}
                      {'  ·  '}
                      {when(last.modifiedMs)}
                    </Text>
                  )}
                </View>
                <Glass radius={20} tint="#26262a80" shadow={false}>
                  <Pressable accessible={false} onPress={() => open(last.path)} style={styles.continue}>
                    <Play size={15} color="#fff" />
                    <Text style={styles.continueLabel}>Continue</Text>
                  </Pressable>
                </Glass>
              </View>
            </Pressable>
            {working && <StopWork />}
          </View>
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
  picture: { position: 'absolute' },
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
