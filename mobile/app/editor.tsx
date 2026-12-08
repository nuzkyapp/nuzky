import { Directory, File, Paths } from 'expo-file-system';
import { Asset, requestPermissionsAsync } from 'expo-media-library/next';
import { useRouter } from 'expo-router';
import { ChevronLeft, HardDrive, Pause, Play, Redo2, Undo2, VideoOff } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Linking, PixelRatio, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { AI_EDITING } from '../src/editor/state';
import { Notice } from '../src/components/Notice';
import { ExportDone, type Exported } from '../src/editor/ExportDone';
import { ExportSheet, RESOLUTIONS, format } from '../src/editor/ExportSheet';
import { RunPill, useAiPanelHeight } from '../src/editor/panels/Ai';
import { useCaptionsAfterDownload } from '../src/editor/panels/Captions';
import { PickBar } from '../src/editor/panels/Edit';
import type { Project } from '../src/types';
import { openPanel, projectDuration, select, selected, useEditor } from '../src/editor/state';
import { Timeline } from '../src/editor/Timeline';
import { PhotosNotice } from '../src/editor/panels/Media';
import { OverlayBox, overlayRect } from '../src/editor/panels/Overlay';
import { DOCK_TOOLS, ITEM_TOOLS, ItemToolbar } from '../src/editor/tools';
import { Preview, call, closeProject, latestJob, localPath, message, redo, startJob, undo, useEngine } from '../src/engine';
import { Glass } from '../src/Glass';
import { refreshModels } from '../src/models';
import { useSettings } from '../src/settings';
import { color, font, liquidGlass, time } from '../src/theme';

const exportsDir = () => new Directory(Paths.cache, 'exports');

export default function Editor() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const snapshot = useEngine((s) => s.snapshot);
  const transport = useEngine((s) => s.transport);
  const saved = useEngine((s) => s.saved);
  const error = useEngine((s) => s.error);
  const settings = useSettings();
  const thumbsJob = useEngine(latestJob('thumbs'));
  const exportJob = useEngine(latestJob('export'));
  const stillJob = useEngine(latestJob('still'));
  const panel = useEditor((s) => s.panel);
  const selection = useEditor((s) => s.selection);
  const picking = useEditor((s) => s.picked !== null);
  const full = DOCK_TOOLS.some((t) => t.id === panel && t.full);
  const [exporting, setExporting] = useState(false);
  const [saving, setSaving] = useState(false);
  const [side, setSide] = useState(settings.exportResolution);
  const [fps, setFps] = useState(30);
  const [exported, setExported] = useState<Exported | null>(null);
  const [stopped, setStopped] = useState<'failed' | 'space' | 'photos' | null>(null);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const window = useWindowDimensions();
  const aiHeight = useAiPanelHeight();
  const project = snapshot?.project ?? null;

  useEffect(() => {
    if (!project) return;
    const { width, height } = project.canvas;
    const k = 160 / Math.max(width, height);
    startJob('thumbs', { count: 40, width: Math.round(width * k) & ~1, height: Math.round(height * k) & ~1 }).catch(() => {});
    refreshModels().catch(() => {});
  }, [snapshot?.sessionEpoch]);

  useEffect(() => {
    if (project && box.width > 0) {
      const pixels = PixelRatio.get();
      call('view', { width: Math.round(box.width * pixels), height: Math.round(box.height * pixels) }).catch(() => {});
    }
  }, [project !== null, box.width, box.height]);

  useCaptionsAfterDownload();
  useEffect(() => () => select(null), []);

  useEffect(() => {
    if (!exportJob?.done || !saving || !project) return;
    if (exportJob.error) {
      setSaving(false);
      if (!exportJob.cancelled) setStopped(exportJob.error.startsWith('NO_SPACE') ? 'space' : 'failed');
      return;
    }
    finishExport(exportJob.result.path, exportJob.result.bytes).finally(() => setSaving(false));
  }, [exportJob?.done]);

  if (!project || !snapshot) return <View style={styles.screen} />;

  const wide = project.canvas.width > project.canvas.height;
  const durationUs = projectDuration(project);
  const item = selected(project, selection);
  const shown = item && transport.tUs >= item.clip.startUs && transport.tUs < item.clip.startUs + item.clip.durationUs;
  const overlay = item?.kind === 'overlay' && shown ? overlayRect(project, item.clip, box) : null;
  const thumbs: string[] = thumbsJob?.done && thumbsJob.result ? thumbsJob.result.map((p: string) => `file://${p}`) : [];
  const dockBottom = liquidGlass ? Math.max(insets.bottom - 8, 12) : 0;

  async function startExport() {
    setSaving(true);
    setStopped(null);
    try {
      const dir = exportsDir();
      if (!dir.exists) dir.create({ intermediates: true });
      const out = `${localPath(dir.uri)}/${project!.name.replace(/[/\\:]/g, ' ')} ${Date.now()}.mp4`;
      await startJob('export', { path: out, resolution: side, fps });
    } catch (e) {
      setSaving(false);
      useEngine.setState({ error: message(e) });
    }
  }

  async function finishExport(path: string, bytes: number) {
    if (useSettings.getState().saveToAlbum) {
      const permission = await requestPermissionsAsync(true);
      if (!permission.granted) {
        setStopped('photos');
        return;
      }
      await Asset.create(`file://${path}`);
    }
    const { width, height } = project!.canvas;
    const k = 960 / Math.max(width, height);
    await startJob('thumbs', { still: true, count: 1, width: Math.round(width * k) & ~1, height: Math.round(height * k) & ~1 }).catch(
      () => {},
    );
    setExporting(false);
    setExported({
      path,
      bytes,
      fps,
      label: RESOLUTIONS.find((r) => r.side === side)?.label ?? `${side}p`,
      durationUs,
      aspect: width / height,
    });
  }

  const closeExported = () => {
    if (exported) new File(`file://${exported.path}`).delete();
    setExported(null);
  };

  const leave = async () => {
    await closeProject().catch(() => {});
    router.back();
  };

  return (
    <View style={styles.screen}>
      <View
        style={[
          styles.previewArea,
          {
            height:
              panel === 'ai'
                ? window.height - aiHeight - (liquidGlass ? 16 : 0)
                : (full ? 350 : panel ? 300 : wide ? 340 : 470) + insets.top - 62,
          },
        ]}>
        <Preview ambient style={StyleSheet.absoluteFill} />
        <View style={{ height: insets.top }} />
        <View style={styles.topBar}>
          <Glass radius={18} solid="#26262c73">
            <Pressable accessibilityRole="button" accessibilityLabel="Back to projects" onPress={leave} style={styles.round36}>
              <ChevronLeft size={20} color={color.fg} />
            </Pressable>
          </Glass>
          <View style={styles.titleGroup}>
            <Text numberOfLines={1} style={styles.projectTitle}>
              {project.name}
            </Text>
            <Text style={styles.projectMeta}>
              {time(durationUs)} · {format(project)} · {saved ? 'Saved' : 'Saving…'}
            </Text>
          </View>
          <Glass radius={18} tint={liquidGlass ? '#0071e3cc' : undefined} solid={color.accentStrong}>
            <Pressable accessibilityRole="button" onPress={() => setExporting(true)} style={styles.exportButton}>
              <Text style={styles.exportLabel}>Export</Text>
            </Pressable>
          </Glass>
        </View>
        <View style={[styles.videoWrap, wide && !panel && styles.videoWide]} onLayout={(e) => setBox(e.nativeEvent.layout)}>
          <Preview style={StyleSheet.absoluteFill} />
          {overlay && <OverlayBox rect={overlay} />}
        </View>
        {snapshot.openRunLabel && <RunPill label={snapshot.openRunLabel} />}
        <View style={[styles.playbackRow, snapshot.openRunLabel ? styles.gone : null]}>
          <Glass radius={14} solid="#26262c73">
            <View style={styles.pill}>
              <Text style={styles.timecode}>
                {time(transport.tUs, true)} / {time(durationUs)}
              </Text>
            </View>
          </Glass>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={transport.playing ? 'Pause' : 'Play'}
            onPress={() => call(transport.playing ? 'pause' : 'play')}
            style={styles.play}>
            {transport.playing ? <Pause size={20} color="#000" fill="#000" /> : <Play size={20} color="#000" />}
          </Pressable>
          <Glass radius={14} solid="#26262c73">
            <View style={[styles.pill, { gap: 14 }]}>
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Undo"
                disabled={!snapshot.canUndo}
                onPress={() => undo().catch(() => {})}>
                <Undo2 size={16} color={snapshot.canUndo ? color.fg : '#ffffff66'} />
              </Pressable>
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Redo"
                disabled={!snapshot.canRedo}
                onPress={() => redo().catch(() => {})}>
                <Redo2 size={16} color={snapshot.canRedo ? color.fg : '#ffffff66'} />
              </Pressable>
            </View>
          </Glass>
        </View>
      </View>
      {!full && (
        <Timeline
          project={project}
          tUs={transport.tUs}
          thumbs={thumbs}
          bottomInset={liquidGlass ? 90 + insets.bottom : 0}
          onScrubbing={(on) => {
            useEngine.setState({ scrubbing: on });
            if (on && transport.playing) call('pause');
          }}
          onSeek={(tUs) => {
            useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
            call('seek', { tUs }).catch(() => {});
          }}
        />
      )}
      {picking ? (
        <PickBar project={project} />
      ) : (
        <Bottom project={project} panel={panel} item={item} dockBottom={dockBottom} safeBottom={insets.bottom} />
      )}
      {error && (
        <Pressable
          accessibilityRole="alert"
          onPress={() => useEngine.setState({ error: null })}
          style={[styles.error, { top: insets.top + 50 }]}>
          <Text style={styles.errorLabel}>{error}</Text>
        </Pressable>
      )}
      {exporting && (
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
          onExport={startExport}
          onCancel={() => exportJob && call('cancel', { id: exportJob.id })}
          onClose={() => setExporting(false)}
        />
      )}
      {exported && (
        <ExportDone
          result={{ ...exported, thumb: stillJob?.result?.[0] ? `file://${stillJob.result[0]}` : undefined }}
          top={insets.top}
          bottom={insets.bottom}
          onKeepEditing={closeExported}
          onDone={() => {
            closeExported();
            leave();
          }}
        />
      )}
      <PhotosNotice />
      {stopped === 'failed' && (
        <Notice
          Icon={VideoOff}
          title="Export stopped"
          text="iOS closed Nuzky while it was saving. Your project is safe. Keep Nuzky open until the export finishes."
          action="Try again"
          onAction={startExport}
        />
      )}
      {stopped === 'space' && (
        <Notice Icon={HardDrive} title="Not enough space" text={spaceText(exportJob?.error)} action="Try again" onAction={startExport} />
      )}
      {stopped === 'photos' && (
        <Notice
          Icon={VideoOff}
          title="Nuzky can't see your photos"
          text="Allow access to Photos in Settings to save the export there."
          action="Open Settings"
          onAction={() => Linking.openSettings()}
        />
      )}
    </View>
  );
}

const spaceText = (error?: string) => {
  const [need, free] = (error?.match(/\d+/g) ?? []).map(Number);
  if (!need) return 'Free up some space on the phone, then try again.';
  const mb = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.round(b / 1e6)} MB`);
  return `This export needs ${mb(need)}, and the phone has ${mb(free)} free. Free up ${mb(need - free)}, then try again.`;
};

/** The dock, an open tool's panel, or the selected item's toolbar with its open tool's panel above it. */
function Bottom({
  project,
  panel,
  item,
  dockBottom,
  safeBottom,
}: {
  project: Project;
  panel: string | null;
  item: ReturnType<typeof selected>;
  dockBottom: number;
  safeBottom: number;
}) {
  const locked = useEngine((s) => !!s.snapshot?.openRunLabel);
  if (item) {
    const tool = ITEM_TOOLS.find((t) => t.id === panel && t.Panel);
    return (
      <View
        style={liquidGlass ? [styles.floatingPanel, { bottom: dockBottom }] : { paddingBottom: safeBottom, backgroundColor: color.panel }}>
        {tool?.Panel && <tool.Panel project={project} item={item} />}
        <Bar floating={liquidGlass}>
          <ItemToolbar item={item} project={project} active={panel} />
        </Bar>
      </View>
    );
  }
  const tool = DOCK_TOOLS.find((t) => t.id === panel);
  if (tool?.Panel) return <tool.Panel project={project} />;
  return (
    <View
      style={liquidGlass ? [styles.floatingPanel, { bottom: dockBottom }] : { paddingBottom: safeBottom, backgroundColor: color.panel }}>
      <Bar floating={liquidGlass}>
        <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.dockItems}>
          {DOCK_TOOLS.filter((t) => !t.hidden).map(({ id, label, Icon, open }) => {
            const off = locked && id !== 'ai';
            return (
              <Pressable
                key={id}
                accessibilityRole="button"
                accessibilityState={{ disabled: off }}
                accessibilityHint={off ? AI_EDITING : undefined}
                onPress={() => (off ? useEngine.setState({ error: AI_EDITING }) : open ? open() : openPanel(id))}
                style={[styles.tool, off && styles.locked]}>
                <Icon size={22} color={color.fg} />
                <Text style={styles.toolLabel}>{label}</Text>
              </Pressable>
            );
          })}
        </ScrollView>
      </Bar>
    </View>
  );
}

/** The dock's surface: a floating glass capsule on iOS 26, a solid bar elsewhere. */
function Bar({ floating, children }: { floating: boolean; children: React.ReactNode }) {
  if (!floating) return <View style={styles.solidDock}>{children}</View>;
  return (
    <Glass radius={30} fill style={{ width: '100%' }}>
      <View style={{ width: '100%' }}>{children}</View>
    </Glass>
  );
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
  videoWide: { marginHorizontal: 40 },
  playbackRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: 16, paddingBottom: 12 },
  pill: { height: 28, paddingHorizontal: 10, flexDirection: 'row', alignItems: 'center' },
  timecode: { color: color.fg, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  play: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  floatingPanel: { position: 'absolute', left: 12, right: 12, gap: 8 },
  solidDock: { backgroundColor: color.panel, borderTopWidth: 1, borderTopColor: color.hairline },
  dockItems: { paddingVertical: 4, paddingHorizontal: 6 },
  tool: { width: 56, alignItems: 'center', gap: 5, paddingVertical: 7 },
  toolLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  locked: { opacity: 0.35 },
  gone: { display: 'none' },
  error: { position: 'absolute', left: 16, right: 16, padding: 12, borderRadius: 12, backgroundColor: '#3a1513' },
  errorLabel: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
});
