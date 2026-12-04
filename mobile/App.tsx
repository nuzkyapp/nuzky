import {
  Inter_400Regular,
  Inter_500Medium,
  Inter_600SemiBold,
  Inter_700Bold,
  Inter_800ExtraBold,
  useFonts,
} from '@expo-google-fonts/inter';
import { File, Paths } from 'expo-file-system';
import * as ImagePicker from 'expo-image-picker';
import * as MediaLibrary from 'expo-media-library';
import { StatusBar } from 'expo-status-bar';
import {
  AudioLines,
  Captions,
  ChevronLeft,
  Layers,
  Play,
  Pause,
  Redo2,
  Scissors,
  SlidersHorizontal,
  Sparkles,
  Type,
  Undo2,
  WandSparkles,
} from 'lucide-react-native';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Linking, PixelRatio, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaProvider, useSafeAreaInsets } from 'react-native-safe-area-context';

import { Preview, call, listen } from './modules/nuzky-engine';
import { CaptionsPanel } from './src/CaptionsPanel';
import { ExportDone, type Exported } from './src/ExportDone';
import { ExportSheet, RESOLUTIONS, format } from './src/ExportSheet';
import { Glass } from './src/Glass';
import { Timeline } from './src/Timeline';
import type { Job, Project, Snapshot, SpeechModels } from './src/types';
import { color, font, liquidGlass, time } from './src/theme';

const languageName = (code?: string) => {
  if (!code || code === 'auto') return undefined;
  return typeof Intl.DisplayNames === 'function' ? new Intl.DisplayNames(['en'], { type: 'language' }).of(code) : code;
};
const message = (error: unknown) => String(error).replace(/^Error: /, '').replace(/^[A-Z_]{4,}: /, '');
const path = (uri: string) => decodeURI(uri.replace(/^file:\/\//, ''));
const TOOLS = [
  { label: 'AI', Icon: Sparkles },
  { label: 'Edit', Icon: Scissors },
  { label: 'Audio', Icon: AudioLines },
  { label: 'Text', Icon: Type },
  { label: 'Captions', Icon: Captions },
  { label: 'Effects', Icon: WandSparkles },
  { label: 'Overlay', Icon: Layers },
  { label: 'Adjust', Icon: SlidersHorizontal },
];

export default function App() {
  const [loaded] = useFonts({ Inter_400Regular, Inter_500Medium, Inter_600SemiBold, Inter_700Bold, Inter_800ExtraBold });
  return <SafeAreaProvider>{loaded && <Editor />}</SafeAreaProvider>;
}

function Editor() {
  const insets = useSafeAreaInsets();
  const [project, setProject] = useState<Project | null>(null);
  const [tUs, setTUs] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [jobs, setJobs] = useState<Record<string, Job>>({});
  const [thumbs, setThumbs] = useState<string[]>([]);
  const [panel, setPanel] = useState<'captions' | null>(null);
  const [models, setModels] = useState<SpeechModels | null>(null);
  const [model, setModel] = useState('small');
  const [exactTimes, setExactTimes] = useState(true);
  const [preset, setPreset] = useState('Karaoke');
  const [exporting, setExporting] = useState(false);
  const [side, setSide] = useState(1080);
  const [fps, setFps] = useState(30);
  const [exported, setExported] = useState<Exported | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const [saving, setSaving] = useState(false);
  const [pending, setPending] = useState(false);
  const scrubbing = useRef(false);
  const latest = useRef<{ kind: string; id: string }[]>([]);
  const waiting = useRef(new Map<string, (job: Job) => void>());
  const captionsAfterDownload = useRef(false);
  const demoRef = useRef(() => {});
  const openPath = useRef<(paths: string[], name?: string) => Promise<void>>(async () => {});
  const waitFor = (id: string) => new Promise<Job>((resolve) => waiting.current.set(id, resolve));

  const job = (kind: string) => {
    const id = [...latest.current].reverse().find((j) => j.kind === kind)?.id;
    return id ? (jobs[id] ?? null) : null;
  };
  const started = (kind: string, id: string) => {
    latest.current.push({ kind, id });
    setJobs((all) => ({ ...all, [id]: { id, kind } }));
  };

  useEffect(() => {
    const sub = listen((kind, value) => {
      if (kind === 'frame' && !scrubbing.current) setTUs(value.tUs);
      if (kind === 'transport') setPlaying(value.playing);
      if (kind === 'project') setProject(value.project);
      if (kind === 'error') setError(message(value.message));
      if (kind === 'job') setJobs((all) => ({ ...all, [value.id]: { ...all[value.id], ...value } }));
      if (kind === 'job' && value.done) waiting.current.get(value.id)?.(value);
    });
    call('setup', { dataDir: path(Paths.document.uri) + 'nuzky', cacheDir: path(Paths.cache.uri) + 'nuzky' })
      .then(() => call<SpeechModels>('speechModels'))
      .then(setModels)
      .catch((e) => setError(message(e)));
    const bench = async (url?: string | null) => {
      if (!url?.startsWith('nuzky://')) return;
      const dir = path(Paths.document.uri) + 'bench/';
      const params = new URL(url).searchParams;
      const models = params.get('models')?.split(',');
      if (url.startsWith('nuzky://bench')) {
        started('bench', await call('bench', { video: dir + 'video.mov', speech: dir + 'speech.mov', out: dir + 'result.json', models }));
      } else if (url.startsWith('nuzky://models')) {
        started('models', await call('downloadModels', { models }));
      } else if (url.startsWith('nuzky://background')) {
        const task = params.get('task');
        if (task === 'export') started('export', await call('benchExport', { video: dir + 'video.mov', side: 2160, out: dir + 'background.mp4' }));
        else started('captions', await call('benchCaptions', { speech: dir + 'speech.mov', model: params.get('model') ?? 'large-v3-turbo-q5_0' }));
      } else if (url.startsWith('nuzky://demo')) {
        await demo(dir + (params.get('file') ?? 'speech.mov'));
      }
    };
    const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const demo = async (file: string) => {
      await openPath.current([file], 'Demo');
      await pause(2500);
      await call('play');
      await pause(8000);
      await call('pause');
      setPanel('captions');
      await pause(1500);
      const captions = await call<string>('captions', { model: 'small', measureWords: true, preset: 'Karaoke', language: 'auto' });
      started('captions', captions);
      await waitFor(captions);
      await pause(1500);
      setPanel(null);
      await call('seek', { tUs: 8_800_000 });
      await pause(800);
      await call('play');
      await pause(6000);
      await call('pause');
      setExporting(true);
      await pause(1500);
      setSaving(true);
      const out = `${path(Paths.cache.uri)}Demo ${Date.now()}.mp4`;
      started('export', await call('export', { path: out, resolution: 1080, fps: 30 }));
    };
    demoRef.current = () => bench('nuzky://demo');
    Linking.getInitialURL().then(bench);
    const link = Linking.addEventListener('url', (e) => bench(e.url).catch((err) => setError(message(err))));
    return () => {
      sub.remove();
      link.remove();
    };
  }, []);

  useEffect(() => {
    if (project && box.width > 0) {
      const pixels = PixelRatio.get();
      call('view', { width: Math.round(box.width * pixels), height: Math.round(box.height * pixels) }).catch(() => {});
    }
  }, [project !== null, box.width, box.height]);

  const thumbsJob = job('thumbs');
  useEffect(() => {
    if (thumbsJob?.done && thumbsJob.result) setThumbs(thumbsJob.result.map((p: string) => `file://${p}`));
  }, [thumbsJob?.done]);

  const modelsJob = job('models');
  const captionsJob = job('captions');
  const exportJob = job('export');
  const benchJob = job('bench');
  const stillJob = job('still');
  useEffect(() => {
    if (modelsJob?.done && modelsJob.result) {
      setModels(modelsJob.result);
      if (!modelsJob.error && captionsAfterDownload.current) makeCaptions(false);
      captionsAfterDownload.current = false;
    }
  }, [modelsJob?.done]);

  useEffect(() => {
    if (!exportJob?.done || exportJob.error || !project) return;
    const { path: file, bytes } = exportJob.result;
    MediaLibrary.requestPermissionsAsync(true)
      .then((permission) => {
        if (!permission.granted) throw new Error('Allow Nuzky to add to Photos in Settings, then export again.');
        return MediaLibrary.Asset.create(`file://${file}`);
      })
      .then(async () => {
        const { width, height } = project.canvas;
        const k = 960 / Math.max(width, height);
        started('still', await call('thumbs', { still: true, count: 1, width: Math.round(width * k) & ~1, height: Math.round(height * k) & ~1 }));
        setExported({
          path: file,
          bytes,
          fps,
          label: RESOLUTIONS.find((r) => r.side === side)?.label ?? `${side}p`,
          durationUs: duration(project),
          aspect: width / height,
        });
      })
      .catch((e) => setError(`Saving to Photos failed. ${message(e)}`))
      .finally(() => {
        setExporting(false);
        setSaving(false);
      });
  }, [exportJob?.done]);

  useEffect(() => {
    if (exportJob?.done && exportJob.error) setSaving(false);
  }, [exportJob?.done]);

  const open = useCallback(async () => {
    const picked = await ImagePicker.launchImageLibraryAsync({
      mediaTypes: ['videos'],
      preferredAssetRepresentationMode: ImagePicker.UIImagePickerPreferredAssetRepresentationMode.Current,
      videoExportPreset: ImagePicker.VideoExportPreset.Passthrough,
    });
    if (picked.canceled) return;
    const name = picked.assets[0].fileName?.replace(/\.[^.]+$/, '');
    await openPath.current(picked.assets.map((a) => path(a.uri)), name);
  }, []);

  openPath.current = async (paths: string[], name?: string) => {
    try {
      const snap = await call<Snapshot>('newProject', { paths, name });
      setProject(snap.project);
      setTUs(0);
      setThumbs([]);
      const { width, height } = snap.project.canvas;
      const k = 160 / Math.max(width, height);
      started('thumbs', await call('thumbs', { count: 40, width: Math.round(width * k) & ~1, height: Math.round(height * k) & ~1 }));
    } catch (e) {
      setError(message(e));
    }
  };

  async function makeCaptions(download = true) {
    setPending(true);
    try {
      const fresh = await call<SpeechModels>('speechModels');
      setModels(fresh);
      const chosen = fresh.models.find((m) => m.id === model);
      const missing = !chosen?.installed || !fresh.voiceDetector.installed || (exactTimes && !fresh.wordTiming.installed);
      captionsAfterDownload.current = missing && download;
      if (missing && download) started('models', await call('downloadModels', { models: [model] }));
      else started('captions', await call('captions', { model, measureWords: exactTimes, preset, language: 'auto' }));
    } catch (e) {
      setError(message(e));
    } finally {
      setPending(false);
    }
  }

  const close = (done: Exported) => {
    setExported(null);
    try {
      new File(`file://${done.path}`).delete();
    } catch {}
  };

  const durationUs = project ? duration(project) : 0;
  const words = project?.tracks
    .filter((t) => t.kind === 'text')
    .flatMap((t) => t.clips)
    .reduce((n, c) => n + (c.content.text ?? '').split(/\s+/).filter(Boolean).length, 0);
  const dockBottom = liquidGlass ? Math.max(insets.bottom - 8, 12) : 0;
  const captionsRun = [modelsJob, captionsJob].find((j) => j && !j.done) ?? captionsJob ?? modelsJob;

  return (
    <View style={styles.screen}>
      <StatusBar style="light" />
      <View style={[styles.previewArea, { height: (panel ? 300 : 470) + insets.top - 62 }]}>
        <Preview ambient style={StyleSheet.absoluteFill} />
        <View style={{ height: insets.top }} />
        <View style={styles.topBar}>
          <Glass radius={18} solid="#26262c73">
            <Pressable accessibilityLabel="Back" disabled style={[styles.round36, { opacity: 0.4 }]}>
              <ChevronLeft size={20} color={color.fg} />
            </Pressable>
          </Glass>
          <Pressable onLongPress={() => demoRef.current()} delayLongPress={1500} style={styles.titleGroup}>
            <Text numberOfLines={1} style={styles.projectTitle}>
              {project?.name ?? 'Nuzky'}
            </Text>
            {project && (
              <Text style={styles.projectMeta}>
                {time(durationUs)} · {format(project)} · Saved
              </Text>
            )}
          </Pressable>
          <Glass radius={18} tint={liquidGlass ? '#0071e3cc' : undefined} solid={color.accentStrong}>
            <Pressable disabled={!project} onPress={() => setExporting(true)} style={styles.exportButton}>
              <Text style={styles.exportLabel}>Export</Text>
            </Pressable>
          </Glass>
        </View>
        <View style={styles.videoWrap} onLayout={(e) => setBox(e.nativeEvent.layout)}>
          {project || benchJob ? (
            <Preview style={StyleSheet.absoluteFill} />
          ) : (
            <Pressable onPress={open} style={styles.empty}>
              <Text style={styles.emptyLabel}>Choose a video</Text>
            </Pressable>
          )}
        </View>
        <View style={styles.playbackRow}>
          <Glass radius={14} solid="#26262c73">
            <View style={styles.pill}>
              <Text style={styles.timecode}>
                {time(tUs, true)} / {time(durationUs)}
              </Text>
            </View>
          </Glass>
          <Pressable
            accessibilityLabel={playing ? 'Pause' : 'Play'}
            disabled={!project}
            onPress={() => call(playing ? 'pause' : 'play')}
            style={styles.play}>
            {playing ? <Pause size={20} color="#000" fill="#000" /> : <Play size={20} color="#000" />}
          </Pressable>
          <Glass radius={14} solid="#26262c73">
            <View style={[styles.pill, { gap: 14 }]}>
              <Pressable accessibilityLabel="Undo" onPress={() => call('undo').then((s: any) => setProject(s.project)).catch(() => {})}>
                <Undo2 size={16} color={color.fg} />
              </Pressable>
              <Pressable accessibilityLabel="Redo" onPress={() => call('redo').then((s: any) => setProject(s.project)).catch(() => {})}>
                <Redo2 size={16} color="#ffffff66" />
              </Pressable>
            </View>
          </Glass>
        </View>
      </View>
      <Timeline
        project={project}
        tUs={tUs}
        playing={playing}
        thumbs={thumbs}
        bottomInset={liquidGlass ? 90 + insets.bottom : 0}
        onAdd={project ? undefined : open}
        onScrubbing={(on) => {
          scrubbing.current = on;
          if (on && playing) call('pause');
        }}
        onSeek={(t) => {
          setTUs(t);
          call('seek', { tUs: t }).catch(() => {});
        }}
      />
      {panel === 'captions' ? (
        <CaptionsPanel
          models={models}
          model={model}
          exactTimes={exactTimes}
          preset={preset}
          words={words ?? 0}
          language={languageName(captionsJob?.result?.language)}
          job={pending ? { id: '', kind: 'captions', phase: 'Starting' } : captionsRun}
          bottom={liquidGlass ? dockBottom : insets.bottom}
          onModel={setModel}
          onExactTimes={setExactTimes}
          onPreset={setPreset}
          onMake={() => makeCaptions()}
          onCancel={() => captionsRun && call('cancel', { id: captionsRun.id })}
          onClose={() => setPanel(null)}
        />
      ) : (
        <Dock bottom={dockBottom} safeBottom={insets.bottom} onTool={(tool) => tool === 'Captions' && project && setPanel('captions')} />
      )}
      {benchJob && (
        <View style={[styles.error, { top: insets.top + 50, backgroundColor: '#13233a' }]}>
          <Text style={styles.errorLabel}>
            {benchJob.done ? (benchJob.error ?? `Measured in ${Math.round(benchJob.seconds ?? 0)} s`) : `${benchJob.phase ?? 'Starting'} · ${Math.round((benchJob.progress ?? 0) * 100)}%`}
          </Text>
        </View>
      )}
      {error && (
        <Pressable onPress={() => setError(null)} style={[styles.error, { top: insets.top + 50 }]}>
          <Text style={styles.errorLabel}>{error}</Text>
        </Pressable>
      )}
      {exporting && project && (
        <ExportSheet
          project={project}
          durationUs={durationUs}
          thumb={thumbs[0]}
          side={side}
          fps={fps}
          job={saving && !exportJob?.done ? { id: '', kind: 'export', phase: 'Starting', ...exportJob } : exportJob}
          saving={saving && !!exportJob?.done}
          bottom={liquidGlass ? 24 : insets.bottom + 16}
          onSide={setSide}
          onFps={setFps}
          onExport={async () => {
            setSaving(true);
            try {
              const out = `${path(Paths.cache.uri)}${project.name} ${Date.now()}.mp4`;
              started('export', await call('export', { path: out, resolution: side, fps }));
            } catch (e) {
              setSaving(false);
              setError(message(e));
            }
          }}
          onCancel={() => exportJob && call('cancel', { id: exportJob.id })}
          onClose={() => setExporting(false)}
        />
      )}
      {exported && (
        <ExportDone
          result={{ ...exported, thumb: stillJob?.result?.[0] ? `file://${stillJob.result[0]}` : undefined }}
          top={insets.top}
          bottom={insets.bottom}
          onKeepEditing={() => close(exported)}
          onDone={() => close(exported)}
        />
      )}
    </View>
  );
}

function Dock({ bottom, safeBottom, onTool }: { bottom: number; safeBottom: number; onTool: (tool: string) => void }) {
  const items = (
    <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.dockItems}>
      {TOOLS.map(({ label, Icon }) => (
        <Pressable key={label} onPress={() => onTool(label)} style={styles.tool}>
          <Icon size={22} color={color.fg} />
          <Text style={styles.toolLabel}>{label}</Text>
        </Pressable>
      ))}
    </ScrollView>
  );
  if (liquidGlass) {
    return (
      <Glass radius={30} fill style={[styles.floatingDock, { bottom }]}>
        <View style={{ width: '100%' }}>{items}</View>
      </Glass>
    );
  }
  return <View style={[styles.solidDock, { paddingBottom: safeBottom }]}>{items}</View>;
}

function duration(project: Project): number {
  return Math.max(0, ...project.tracks.flatMap((t) => t.clips.map((c) => c.startUs + c.durationUs)));
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  previewArea: { overflow: 'hidden' },
  topBar: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: 16 },
  round36: { width: 36, height: 36, alignItems: 'center', justifyContent: 'center' },
  titleGroup: { flex: 1, alignItems: 'center', gap: 1 },
  projectTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  projectMeta: { color: '#ffffffb3', fontFamily: font.regular, fontSize: 11 },
  exportButton: { height: 36, paddingHorizontal: 16, justifyContent: 'center' },
  exportLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 13 },
  videoWrap: { flex: 1, marginVertical: 12 },
  empty: { flex: 1, alignItems: 'center', justifyContent: 'center' },
  emptyLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  playbackRow: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingHorizontal: 16,
    paddingBottom: 12,
  },
  pill: { height: 28, paddingHorizontal: 10, flexDirection: 'row', alignItems: 'center' },
  timecode: { color: color.fg, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  play: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  floatingDock: { position: 'absolute', left: 12, right: 12 },
  solidDock: { backgroundColor: color.panel, borderTopWidth: 1, borderTopColor: color.hairline },
  dockItems: { paddingVertical: 4, paddingHorizontal: 6 },
  tool: { width: 56, alignItems: 'center', gap: 5, paddingVertical: 7 },
  toolLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  error: { position: 'absolute', left: 16, right: 16, padding: 12, borderRadius: 12, backgroundColor: '#3a1513' },
  errorLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
});
