import { Directory, File, Paths } from 'expo-file-system';
import * as ImagePicker from 'expo-image-picker';
import { useRouter } from 'expo-router';
import { ChevronLeft, CircleAlert, FileX, HardDrive, Maximize2, Pause, Play, Redo2, Undo2, VideoOff, X } from 'lucide-react-native';
import { useEffect, useEffectEvent, useMemo, useState } from 'react';
import {
  Alert,
  Keyboard,
  Linking,
  PixelRatio,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  useWindowDimensions,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { continueInBackground } from '../modules/nuzky-engine';
import { AI_EDITING, EditorWidth } from '../src/editor/state';
import { Notice } from '../src/components/Notice';
import { ExportDone, saveToPhotos, type Exported, type Target } from '../src/editor/ExportDone';
import { ExportSheet, RESOLUTIONS, format } from '../src/editor/ExportSheet';
import { FullScreen } from '../src/editor/FullScreen';
import { AiPanel, RunPill, useAiPanelHeight } from '../src/editor/panels/Ai';
import { useCaptionsAfterDownload } from '../src/editor/panels/Captions';
import { PickBar } from '../src/editor/panels/Edit';
import type { Project } from '../src/types';
import type { Asset as MediaAsset, ThumbnailFormat } from '../../src/lib/types';
import { TEXT_EDIT, coverBottom, mainClips, openPanel, projectDuration, select, selected, useEditor } from '../src/editor/state';
import { Timeline } from '../src/editor/Timeline';
import { PhotosNotice, keep } from '../src/editor/panels/Media';
import { LayerGestures } from '../src/editor/panels/Transform';
import { DOCK_TOOLS, ITEM_TOOLS, ItemToolbar } from '../src/editor/tools';
import {
  Preview,
  call,
  closeProject,
  edit,
  latestJob,
  localPath,
  message,
  redo,
  startJob,
  undo,
  useEngine,
  resolveRecovery,
} from '../src/engine';
import { Glass } from '../src/Glass';
import { refreshModels } from '../src/models';
import { useSettings } from '../src/settings';
import { color, font, gallery, liquidGlass, time } from '../src/theme';

const exportsDir = () => new Directory(Paths.cache, 'exports');

const DOCK_ROOM = 90;
const TIMELINE_UNDER_TALL_VIDEO = 152;
/** How long a message that needs no answer, such as why a tool cannot act now, stays over the preview. */
const ERROR_MS = 5000;

/** What the main track's pictures depend on, so its filmstrip is drawn again only when they change. */
const filmstripKey = (project: Project) =>
  JSON.stringify([
    project.canvas.width,
    project.canvas.height,
    mainClips(project).map((c) => [
      c.startUs,
      c.durationUs,
      c.content.type === 'media'
        ? [c.content.assetId, c.content.sourceInUs, c.content.speed, c.content.reverse, c.content.transform]
        : null,
      c.keyframes,
    ]),
  ]);

/** The playhead's time, which changes every frame, on its own so the editor around it does not redraw. */
function Timecode() {
  const tUs = useEngine((s) => s.transport.tUs);
  return <>{time(tUs, true)}</>;
}

export default function Editor() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const snapshot = useEngine((s) => s.snapshot);
  const playing = useEngine((s) => s.transport.playing);
  const saved = useEngine((s) => s.saved);
  const saveFailed = useEngine((s) => s.saveFailed);
  const expired = useEngine((s) => s.expired);
  const settings = useSettings();
  const thumbsJob = useEngine(latestJob('thumbs'));
  const exportJob = useEngine(latestJob('export'));
  const panel = useEditor((s) => s.panel);
  const covered = useEditor((s) => s.covered);
  const selection = useEditor((s) => s.selection);
  const picking = useEditor((s) => s.picked !== null);
  const full = DOCK_TOOLS.some((t) => t.id === panel && t.full);
  const [exporting, setExporting] = useState(false);
  const [saving, setSaving] = useState(false);
  const [side, setSide] = useState(settings.exportResolution);
  const [fps, setFps] = useState(30);
  const [postTo, setPostTo] = useState<Target | undefined>();
  const [exported, setExported] = useState<Exported | null>(null);
  const [extras, setExtras] = useState<{ cover: ThumbnailFormat | null; recap: boolean }>({ cover: null, recap: false });
  const [stopped, setStopped] = useState<'failed' | 'space' | 'photos' | null>(null);
  const [fullScreen, setFullScreen] = useState(false);
  const [finding, setFinding] = useState(false);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const [middle, setMiddle] = useState(0);
  const window = useWindowDimensions();
  const sideways = window.width > window.height;
  const aiHeight = useAiPanelHeight();
  const project = snapshot?.project ?? null;
  const hasProject = project !== null;
  const canvasWidth = project?.canvas.width ?? 0;
  const canvasHeight = project?.canvas.height ?? 0;
  const lost = useMemo(() => (project ? missingAssets(project) : []), [project]);
  const missing = lost[0] ?? null;
  const [skipped, setSkipped] = useState<string | null>(null);
  const [keyboard, setKeyboard] = useState(false);
  const typing = keyboard && panel === TEXT_EDIT;

  const filmstrip = useMemo(() => (project ? filmstripKey(project) : ''), [project]);

  useEffect(() => {
    refreshModels().catch(() => {});
  }, [snapshot?.sessionEpoch]);

  useEffect(() => {
    if (!hasProject) return;
    const k = 160 / Math.max(canvasWidth, canvasHeight);
    const draw = () =>
      startJob('thumbs', { count: 40, width: Math.round(canvasWidth * k) & ~1, height: Math.round(canvasHeight * k) & ~1 }).catch(() => {});
    const timer = setTimeout(draw, 400);
    return () => clearTimeout(timer);
  }, [snapshot?.sessionEpoch, missing?.id, filmstrip, hasProject, canvasWidth, canvasHeight]);

  useEffect(() => {
    if (hasProject && box.width > 0 && !fullScreen) {
      const pixels = PixelRatio.get();
      call('view', { width: Math.round(box.width * pixels), height: Math.round(box.height * pixels) }).catch(() => {});
    }
  }, [hasProject, box.width, box.height, fullScreen]);

  useCaptionsAfterDownload();
  useEffect(() => {
    if (!snapshot?.recovery) return;
    const ask = (failed?: string) =>
      Alert.alert(
        "An AI edit didn't finish",
        `${failed ? `${failed} ` : ''}Keep the changes it made, or go back to the version before it started?`,
        [
          { text: 'Restore previous version', onPress: answer(true) },
          { text: 'Keep changes', onPress: answer(false) },
        ],
      );
    const answer = (restore: boolean) => () => resolveRecovery(restore).catch((e) => ask(message(e)));
    ask();
  }, [snapshot?.sessionEpoch, snapshot?.recovery]);
  useEffect(() => () => select(null), []);
  useEffect(() => {
    const shown = Keyboard.addListener(Platform.OS === 'ios' ? 'keyboardWillShow' : 'keyboardDidShow', () => setKeyboard(true));
    const hidden = Keyboard.addListener(Platform.OS === 'ios' ? 'keyboardWillHide' : 'keyboardDidHide', () => setKeyboard(false));
    return () => {
      shown.remove();
      hidden.remove();
    };
  }, []);

  const exportEnded = useEffectEvent(() => {
    if (!exportJob?.done || !saving || !project) return;
    if (exportJob.error) {
      setSaving(false);
      if (!exportJob.cancelled || expired === exportJob.id) setStopped(exportJob.error.startsWith('NO_SPACE') ? 'space' : 'failed');
      return;
    }
    finishExport(exportJob.result.path, exportJob.result.bytes).finally(() => setSaving(false));
  });
  useEffect(() => exportEnded(), [exportJob?.done]);

  const item = selected(project, selection);

  if (!project || !snapshot) return <View style={styles.screen} />;

  const wide = project.canvas.width > project.canvas.height;
  const durationUs = projectDuration(project);
  const thumbs: string[] = thumbsJob?.done && thumbsJob.result ? thumbsJob.result.map((p: string) => `file://${p}`) : [];
  const dockBottom = liquidGlass ? Math.max(insets.bottom - 8, 12) : 0;
  const video = fitted(box, project.canvas.width / project.canvas.height);

  async function startExport(post?: Target) {
    setSaving(true);
    setStopped(null);
    setPostTo(post);
    try {
      const dir = exportsDir();
      if (!dir.exists) dir.create({ intermediates: true });
      const out = `${localPath(dir.uri)}/${project!.name.replace(/[/\\:]/g, ' ')} ${Date.now()}.mp4`;
      const job = await startJob('export', { path: out, resolution: side, fps });
      console.log(`background export: ${continueInBackground(job, project!.name)}`);
    } catch (e) {
      setSaving(false);
      useEngine.setState({ error: message(e) });
    }
  }

  async function finishExport(path: string, bytes: number) {
    let photo: string | undefined;
    try {
      photo = await saveToPhotos(path);
    } catch {
      setStopped('photos');
      return;
    }
    const { width, height } = project!.canvas;
    setExtras(await call<typeof extras>('exportExtras').catch(() => ({ cover: null, recap: false })));
    setExporting(false);
    const label = RESOLUTIONS.find((r) => r.side === side)?.label ?? `${side}p`;
    setExported({
      path,
      photo,
      post: postTo,
      meta: `${label} · ${fps} fps · ${time(durationUs)} · ${Math.round(bytes / 1_048_576)} MB`,
      aspect: width / height,
    });
  }

  const closeExported = (files: string[]) => {
    for (const path of [exported?.path, ...files]) {
      if (!path) continue;
      new File(`file://${path}`).delete();
      const credits = new File(`file://${path.replace(/\.mp4$/, '.credits.txt')}`);
      if (credits.exists) credits.delete();
    }
    setExported(null);
  };

  const askExport = () => {
    if (lost.length === 0) return setExporting(true);
    const kind = lost.every((a) => a.kind === 'image') ? 'photo' : lost.every((a) => a.kind !== 'image') ? 'video' : 'file';
    const title = lost.length === 1 ? `${fileName(lost[0].path)} is missing` : `${lost.length} ${kind}s are missing`;
    const find = { text: lost[0].kind === 'image' ? 'Find photo' : 'Find video', isPreferred: true, onPress: () => findVideo(lost[0]) };
    if (lost.some((a) => a.kind !== 'image'))
      return Alert.alert(
        title,
        `Nuzky needs the ${lost.length === 1 ? 'video' : 'videos'} to export their picture and sound. Find ${lost.length === 1 ? 'it' : 'them'} first.`,
        [{ text: 'Cancel', style: 'cancel' }, find],
      );
    Alert.alert(
      title,
      `${lost.length === 1 ? 'Its clips export' : 'Their clips export'} as black. Find the ${lost.length === 1 ? kind : `${kind}s`} first, or export anyway.`,
      [{ text: 'Cancel', style: 'cancel' }, { text: 'Export anyway', onPress: () => setExporting(true) }, find],
    );
  };

  const leave = async () => {
    await closeProject().catch(() => {});
    router.back();
  };

  async function findVideo(asset: MediaAsset) {
    setFinding(true);
    try {
      const picked = await ImagePicker.launchImageLibraryAsync({
        mediaTypes: [asset.kind === 'image' ? 'images' : 'videos'],
        preferredAssetRepresentationMode: ImagePicker.UIImagePickerPreferredAssetRepresentationMode.Current,
        videoExportPreset: ImagePicker.VideoExportPreset.Passthrough,
      });
      const chosen = picked.assets?.[0];
      if (picked.canceled || !chosen) return;
      const source = new File(chosen.uri);
      const probed = await call<{ assets: MediaAsset[] }>('probe', { paths: [keep(source, chosen.fileName ?? source.name)] });
      const found = probed.assets[0];
      if (!found) throw new Error(`${fileName(missing!.path)} could not be read. Pick the same video again.`);
      const clips = project!.tracks.flatMap((t) => t.clips).filter((c) => c.content.type === 'media' && c.content.assetId === asset.id);
      await edit([
        { type: 'addAssets', assets: [found] },
        ...clips.flatMap((clip) => [
          { type: 'replaceClip', clipId: clip.id, assetId: found.id },
          {
            type: 'trimClip',
            clipId: clip.id,
            startUs: clip.startUs,
            durationUs: clip.durationUs,
            sourceInUs: clip.content.type === 'media' ? clip.content.sourceInUs : null,
          },
        ]),
      ]);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setFinding(false);
    }
  }

  const meta = `${time(durationUs)} · ${format(project)} · ${saveFailed ? 'Not saved' : saved ? 'Saved' : 'Saving…'}`;
  const missingFrame = missing && missing.path === skipped && (
    <MissingFrame project={project} assets={lost} finding={finding} onFind={(asset) => !finding && findVideo(asset)} />
  );

  const back = (
    <Pressable accessibilityRole="button" accessibilityLabel="Back to projects" onPress={leave} style={styles.round36}>
      <ChevronLeft size={sideways ? 18 : 20} color={color.fg} />
    </Pressable>
  );
  const undoRedo = (
    <>
      <Pressable accessibilityRole="button" accessibilityLabel="Undo" disabled={!snapshot.canUndo} onPress={() => undo().catch(() => {})}>
        <Undo2 size={16} color={snapshot.canUndo ? color.fg : '#ffffff66'} />
      </Pressable>
      <Pressable accessibilityRole="button" accessibilityLabel="Redo" disabled={!snapshot.canRedo} onPress={() => redo().catch(() => {})}>
        <Redo2 size={16} color={snapshot.canRedo ? color.fg : '#ffffff66'} />
      </Pressable>
    </>
  );
  const playButton = (size: number) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={playing ? 'Pause' : 'Play'}
      onPress={() => call(playing ? 'pause' : 'play')}
      style={[styles.play, { width: size, height: size, borderRadius: size / 2 }]}>
      {playing ? <Pause size={size * 0.45} color="#000" fill="#000" /> : <Play size={size * 0.45} color="#000" />}
    </Pressable>
  );
  const timeline = (
    <Timeline
      project={project}
      thumbs={thumbs}
      compact={sideways}
      missing={lost.map((a) => a.id)}
      onMissing={() => setSkipped(null)}
      bottomInset={liquidGlass && !sideways ? covered || DOCK_ROOM + insets.bottom : 0}
      onScrubbing={(on) => {
        useEngine.setState({ scrubbing: on });
        if (on && playing) call('pause');
      }}
      onSeek={(tUs) => {
        useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
        call('seek', { tUs }).catch(() => {});
      }}
    />
  );
  const bottom = picking ? (
    <PickBar project={project} />
  ) : (
    <Bottom project={project} panel={panel} item={item} dockBottom={dockBottom} safeBottom={insets.bottom} />
  );

  return (
    <View style={styles.screen}>
      {sideways ? (
        <View style={styles.row}>
          <View
            style={[
              styles.rail,
              {
                width: 76 + insets.left,
                paddingLeft: insets.left + 14,
                paddingTop: Math.max(insets.top, 10),
                paddingBottom: Math.max(insets.bottom, 10),
              },
            ]}>
            <View style={styles.railBack}>{back}</View>
            <ScrollView showsVerticalScrollIndicator={false} contentContainerStyle={styles.railTools}>
              {DOCK_TOOLS.filter((t) => !t.hidden).map(({ id, label, Icon, open }) => {
                const on = id === 'ai' || id === panel;
                return (
                  <Pressable
                    key={id}
                    accessibilityRole="button"
                    accessibilityState={{ selected: on }}
                    onPress={() => (id === 'ai' ? openPanel(null) : open ? open() : openPanel(panel === id ? null : id))}
                    style={[styles.railTool, on && styles.railToolOn]}>
                    <Icon size={19} color={on ? color.accent : color.fg} />
                    <Text style={[styles.railLabel, on && { color: color.accent }]}>{label}</Text>
                  </Pressable>
                );
              })}
            </ScrollView>
          </View>
          <EditorWidth.Provider value={middle || null}>
            <View style={styles.middle} onLayout={(e) => setMiddle(e.nativeEvent.layout.width)}>
              <View style={[styles.sidePreview, { paddingTop: Math.max(insets.top, 10) }]}>
                <View style={styles.sideVideo} onLayout={(e) => setBox(e.nativeEvent.layout)}>
                  <Preview style={StyleSheet.absoluteFill} />
                  <LayerGestures project={project} item={item} box={box} />
                  {missingFrame}
                </View>
                {snapshot.openRunLabel ? (
                  <RunPill label={snapshot.openRunLabel} />
                ) : (
                  <View style={styles.sidePlayback}>
                    <Text style={styles.sideTime}>
                      <Timecode /> / {time(durationUs)}
                    </Text>
                    {playButton(36)}
                    <View style={styles.sideActions}>
                      {undoRedo}
                      <Pressable accessibilityRole="button" accessibilityLabel="Full screen" onPress={() => setFullScreen(true)}>
                        <Maximize2 size={16} color={color.muted} />
                      </Pressable>
                    </View>
                  </View>
                )}
              </View>
              {!full && timeline}
              {(item || picking || (panel && panel !== 'ai')) && bottom}
            </View>
          </EditorWidth.Provider>
          <View style={[styles.aiColumn, { width: 250 + insets.right, paddingRight: insets.right, paddingTop: Math.max(insets.top, 14) }]}>
            <AiPanel
              header={
                <View style={styles.aiHeader}>
                  <View style={styles.aiTitleGroup}>
                    <Text numberOfLines={1} style={styles.aiTitle}>
                      {project.name}
                    </Text>
                    <Text numberOfLines={1} style={styles.projectMeta}>
                      {meta}
                    </Text>
                  </View>
                  <Glass radius={15} tint={liquidGlass ? '#0071e3cc' : undefined} solid={color.accentStrong}>
                    <Pressable accessibilityRole="button" onPress={askExport} style={styles.sideExport}>
                      <Text style={styles.sideExportLabel}>Export</Text>
                    </Pressable>
                  </Glass>
                </View>
              }
            />
          </View>
        </View>
      ) : (
        <>
          <View
            style={[
              styles.previewArea,
              {
                height:
                  panel === 'ai'
                    ? window.height - aiHeight - (liquidGlass ? 16 : 0)
                    : typing && covered
                      ? window.height - covered
                      : panel && covered && !full
                        ? Math.max(260, window.height - covered - TIMELINE_UNDER_TALL_VIDEO)
                        : panel || wide
                          ? (full ? 350 : panel ? 300 : 340) + insets.top - 62
                          : window.height - insets.bottom - DOCK_ROOM - TIMELINE_UNDER_TALL_VIDEO,
              },
            ]}>
            <Preview ambient style={StyleSheet.absoluteFill} />
            <View style={{ height: insets.top }} />
            <View style={styles.topBar}>
              <Glass radius={18} solid="#26262c73">
                {back}
              </Glass>
              <View style={styles.titleGroup}>
                <Text numberOfLines={1} style={styles.projectTitle}>
                  {project.name}
                </Text>
                <Text style={styles.projectMeta}>{meta}</Text>
              </View>
              <Glass radius={18} tint={liquidGlass ? '#0071e3cc' : undefined} solid={color.accentStrong}>
                <Pressable accessibilityRole="button" onPress={askExport} style={styles.exportButton}>
                  <Text style={styles.exportLabel}>Export</Text>
                </Pressable>
              </Glass>
            </View>
            <View
              style={[styles.videoWrap, wide && (!panel || panel === 'ai') && styles.videoWide]}
              onLayout={(e) => setBox(e.nativeEvent.layout)}>
              <Preview style={StyleSheet.absoluteFill} />
              <LayerGestures project={project} item={item} box={box} />
              {missingFrame}
              {!panel && video && (
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel="Full screen"
                  onPress={() => setFullScreen(true)}
                  style={[styles.fullScreenButton, styles.target44, { top: video.top, right: video.right }]}>
                  <View pointerEvents="none">
                    <Glass radius={14} solid="#1c1c20b8">
                      <View style={styles.round28}>
                        <Maximize2 size={14} color={color.fg} />
                      </View>
                    </Glass>
                  </View>
                </Pressable>
              )}
            </View>
            {snapshot.openRunLabel && <RunPill label={snapshot.openRunLabel} />}
            <View style={[styles.playbackRow, snapshot.openRunLabel ? styles.gone : null]}>
              <Glass radius={14} solid="#26262c73">
                <View style={styles.pill}>
                  <Text style={styles.timecode}>
                    <Timecode /> / {time(durationUs)}
                  </Text>
                </View>
              </Glass>
              {playButton(44)}
              <Glass radius={14} solid="#26262c73">
                <View style={[styles.pill, { gap: 14 }]}>{undoRedo}</View>
              </Glass>
            </View>
          </View>
          {!full && !typing && timeline}
          {liquidGlass && <View style={[styles.underDock, { height: dockBottom }]} />}
          {bottom}
        </>
      )}
      {fullScreen && <FullScreen durationUs={durationUs} onClose={() => setFullScreen(false)} />}
      <ErrorToast top={insets.top + 50} />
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
          result={exported}
          cover={extras.cover}
          recap={extras.recap}
          top={insets.top}
          bottom={insets.bottom}
          onKeepEditing={closeExported}
          onDone={(files) => {
            closeExported(files);
            leave();
          }}
        />
      )}
      <PhotosNotice />
      {missing && missing.path !== skipped && !exporting && !exported && !fullScreen && (
        <Notice
          Icon={FileX}
          title={missing.kind === 'image' ? 'A photo is missing' : 'A video is missing'}
          text={`${fileName(missing.path)} was moved or deleted. Pick the same ${missing.kind === 'image' ? 'photo' : 'video'} again to put the clip back.`}
          action={finding ? 'Finding…' : missing.kind === 'image' ? 'Find photo' : 'Find video'}
          onAction={() => !finding && findVideo(missing)}
          onClose={() => setSkipped(missing.path)}
        />
      )}
      {stopped === 'failed' && (
        <Notice
          Icon={VideoOff}
          title="Export stopped"
          text={
            Platform.OS === 'ios'
              ? 'iOS closed Nuzky while it was saving. Your project is safe. Keep Nuzky open until the export finishes.'
              : 'Nuzky could not finish the export. Your project is safe.'
          }
          action="Try again"
          onAction={() => startExport()}
        />
      )}
      {stopped === 'space' && (
        <Notice
          Icon={HardDrive}
          title="Not enough space"
          text={spaceText(exportJob?.error)}
          action="Try again"
          onAction={() => startExport()}
        />
      )}
      {stopped === 'photos' && (
        <Notice
          Icon={VideoOff}
          title="Nuzky can't see your photos"
          text={`Allow access to ${gallery} in Settings to save the export there.`}
          action="Open Settings"
          onAction={() => Linking.openSettings()}
        />
      )}
    </View>
  );
}

const fileName = (path: string) => path.split('/').pop() ?? path;

/** The videos and photos on the timeline whose files are gone. */
function missingAssets(project: Project): MediaAsset[] {
  const used = new Set(project.tracks.flatMap((t) => t.clips.flatMap((c) => (c.content.type === 'media' ? [c.content.assetId] : []))));
  return project.assets.filter((a) => a.kind !== 'audio' && used.has(a.id) && !new File(encodeURI(`file://${a.path}`)).exists);
}

/** Over a preview that is black because the clip under the playhead has lost its file: which file, and Find. */
function MissingFrame({
  project,
  assets,
  finding,
  onFind,
}: {
  project: Project;
  assets: MediaAsset[];
  finding: boolean;
  onFind: (asset: MediaAsset) => void;
}) {
  const asset = useEngine((s) => {
    const t = s.transport.tUs;
    for (const track of project.tracks)
      for (const { content, startUs, durationUs } of track.clips)
        if (content.type === 'media' && t >= startUs && t < startUs + durationUs && assets.some((a) => a.id === content.assetId))
          return content.assetId;
    return null;
  });
  const lost = assets.find((a) => a.id === asset);
  if (!lost) return null;
  return (
    <View pointerEvents="box-none" style={styles.missing}>
      <FileX size={22} color={color.danger} />
      <Text numberOfLines={2} style={styles.missingLabel}>
        {fileName(lost.path)} is missing
      </Text>
      <Pressable accessibilityRole="button" onPress={() => onFind(lost)} style={styles.missingButton}>
        <Text style={styles.missingButtonLabel}>{finding ? 'Finding…' : lost.kind === 'image' ? 'Find photo' : 'Find video'}</Text>
      </Pressable>
    </View>
  );
}

/** The editor's message over the preview: it goes by itself after a moment unless it tells of a state that lasts. */
function ErrorToast({ top }: { top: number }) {
  const error = useEngine((s) => s.error);
  const lasting = useEngine((s) => s.saveFailed || (!!s.error && s.error === s.previewError));
  useEffect(() => {
    if (!error || lasting) return;
    const timer = setTimeout(() => useEngine.setState((s) => (s.error === error ? { error: null } : {})), ERROR_MS);
    return () => clearTimeout(timer);
  }, [error, lasting]);
  if (!error) return null;
  return (
    <Pressable
      accessibilityRole="alert"
      accessibilityHint="Dismisses the message"
      onPress={() => useEngine.setState({ error: null })}
      style={[styles.error, { top }]}>
      <CircleAlert size={18} color={color.danger} />
      <Text style={styles.errorLabel}>{error}</Text>
      <X size={16} color={color.muted} />
    </Pressable>
  );
}

/** Where the video sits in the preview box, drawn to fit as the native preview draws it. */
function fitted(box: { width: number; height: number }, aspect: number) {
  if (!box.width || !box.height) return null;
  const width = Math.min(box.width, box.height * aspect);
  const height = width / aspect;
  return { top: (box.height - height) / 2, right: (box.width - width) / 2 };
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
        onLayout={coverBottom(liquidGlass ? dockBottom : 0)}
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
      onLayout={coverBottom(liquidGlass ? dockBottom : 0)}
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
  round28: { width: 28, height: 28, alignItems: 'center', justifyContent: 'center' },
  target44: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  fullScreenButton: { position: 'absolute' },
  row: { flex: 1, flexDirection: 'row' },
  rail: {
    backgroundColor: color.panel,
    borderRightWidth: 1,
    borderRightColor: '#ffffff12',
    alignItems: 'center',
  },
  railBack: { borderRadius: 18, backgroundColor: color.raised, marginBottom: 6 },
  railTools: { gap: 2 },
  railTool: { width: 62, borderRadius: 10, alignItems: 'center', gap: 3, paddingVertical: 7 },
  railToolOn: { backgroundColor: '#2997ff1f' },
  railLabel: { color: color.muted, fontFamily: font.medium, fontSize: 10 },
  middle: { flex: 1 },
  sidePreview: { flex: 1, backgroundColor: '#000', gap: 8 },
  sideVideo: { flex: 1 },
  sidePlayback: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: 14, paddingBottom: 8 },
  sideTime: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  sideActions: { flexDirection: 'row', alignItems: 'center', gap: 16 },
  aiColumn: { backgroundColor: color.panel, borderLeftWidth: 1, borderLeftColor: '#ffffff12' },
  aiHeader: { flexDirection: 'row', alignItems: 'center', gap: 8, paddingHorizontal: 14, paddingBottom: 10 },
  aiTitleGroup: { flex: 1, gap: 1 },
  aiTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  sideExport: { height: 30, paddingHorizontal: 12, justifyContent: 'center' },
  sideExportLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 12 },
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
  play: { backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  floatingPanel: { position: 'absolute', left: 12, right: 12, gap: 8 },
  solidDock: { backgroundColor: color.panel, borderTopWidth: 1, borderTopColor: color.hairline },
  dockItems: { paddingVertical: 4, paddingHorizontal: 6 },
  tool: { width: 56, alignItems: 'center', gap: 5, paddingVertical: 7 },
  toolLabel: { color: color.muted, fontFamily: font.medium, fontSize: 11 },
  locked: { opacity: 0.35 },
  gone: { display: 'none' },
  underDock: { position: 'absolute', left: 0, right: 0, bottom: 0, backgroundColor: color.well },
  error: {
    position: 'absolute',
    left: 16,
    right: 16,
    padding: 12,
    borderRadius: 12,
    backgroundColor: '#3a1513',
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
  },
  errorLabel: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13 },
  missing: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center', gap: 10, padding: 24 },
  missingLabel: { color: color.fg, fontFamily: font.medium, fontSize: 14, textAlign: 'center' },
  missingButton: { height: 36, paddingHorizontal: 16, borderRadius: 18, backgroundColor: color.fg, justifyContent: 'center' },
  missingButtonLabel: { color: '#000', fontFamily: font.semibold, fontSize: 13 },
});
