import { useFocusEffect, useRouter } from 'expo-router';
import {
  ArrowUpFromLine,
  ChevronLeft,
  FileX,
  Maximize2,
  Pause,
  Play,
  Plus,
  Redo2,
  StepBack,
  StepForward,
  Undo2,
} from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { AccessibilityInfo, Alert, PixelRatio, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { AI_EDITING, EditorWidth, useLock } from '../src/editor/state';
import { Notice } from '../src/components/Notice';
import { ExportDone } from '../src/editor/ExportDone';
import { format } from '../src/editor/ExportSheet';
import { Exports } from '../src/editor/export/Exports';
import { openExport, useExportCovers } from '../src/editor/export/exporting';
import { CompareVersions } from '../src/editor/ai/CompareVersions';
import { closeMade, madeTitle, useMade } from '../src/editor/ai/made';
import { closeVersions, useVersions } from '../src/editor/ai/versions';
import { useFaces } from '../src/editor/faces';
import { Compare, useComparing } from '../src/editor/Compare';
import { FullScreen } from '../src/editor/FullScreen';
import { useLookIssues } from '../src/editor/looks';
import { Preparing } from '../src/editor/Preparing';
import { togglePlay, useMutedPreview } from '../src/editor/playback';
import { PreviewButtons, SafeZone } from '../src/editor/PreviewButtons';
import { AiPanel, RunPill, useRoomOverAi } from '../src/editor/panels/Ai';
import { FacesBar } from '../src/editor/panels/Faces';
import { PickPanel, PickToolbar } from '../src/editor/panels/Pick';
import type { Project } from '../src/types';
import { fileName } from '../../src/lib/importText';
import type { Asset as MediaAsset } from '../../src/lib/types';
import {
  CAPTION_EDIT,
  GRAPHIC_EDIT,
  TEXT_EDIT,
  coverBottom,
  openPanel,
  projectDuration,
  select,
  selected,
  useEditor,
  type Item,
} from '../src/editor/state';
import { goTo, goToEdge, stepPlayhead, tellStep } from '../src/editor/steps';
import { NOTHING_YET, Timeline } from '../src/editor/Timeline';
import { findLost, lostAssets, lostKind, useFinding } from '../src/editor/missing';
import { Tour } from '../src/editor/Tour';
import { LayerGestures } from '../src/editor/LayerGestures';
import { VoiceoverGuard } from '../src/editor/panels/Voiceover';
import { DOCK_TOOLS, ITEM_TOOLS, ItemToolbar } from '../src/editor/tools';
import { closeVoiceover } from '../src/editor/voiceover';
import { Preview, call, closeProject, message, openTimeline, redo, seek, undo, useEngine, resolveRecovery, type Step } from '../src/engine';
import { say, sayWhy } from '../src/Messages';
import { Glass } from '../src/Glass';
import { showActionSheet } from '../src/ActionSheet';
import { nothingIn, renameOpen } from '../src/library';
import { refreshModels } from '../src/models';
import { useKeyboardHeight } from '../src/phone';
import { useSpeechAfterDownload } from '../src/speech';
import { FIXED_TEXT, color, font, liquidGlass, time, timecode, type } from '../src/theme';
import { Button, GlassButton } from '../src/ui';
import { useBack } from '../src/useBack';

const DOCK = 62;
const DOCK_ROOM = 90;
const TIMELINE_ROOM = 160;
const PANEL_TIMELINE = 388;
const ABOVE_PANEL = 126;
/** What the preview's row under it needs beside a panel with the phone held sideways. */
const SIDE_MIDDLE = 340;
/** How long the line under the project's name says what Undo took back. */
const UNDONE_MS = 2500;

/** The playhead's time, which changes every frame, on its own so the editor around it does not redraw. */
function Timecode() {
  const tUs = useEngine((s) => s.transport.tUs);
  return <>{timecode(tUs)}</>;
}

export default function Editor() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const snapshot = useEngine((s) => s.snapshot);
  const playing = useEngine((s) => s.transport.playing);
  const saved = useEngine((s) => s.saved);
  const saveFailed = useEngine((s) => s.saveFailed);
  const exports = useExportCovers();
  const panel = useEditor((s) => s.panel);
  const covered = useEditor((s) => s.covered);
  const selection = useEditor((s) => s.selection);
  const picking = useEditor((s) => s.picked !== null);
  const full = DOCK_TOOLS.some((t) => t.id === panel && t.full);
  const [fullScreen, setFullScreen] = useState(false);
  const [undone, setUndone] = useState<string | null>(null);
  const undoneFor = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const [middle, setMiddle] = useState(0);
  const window = useWindowDimensions();
  const sideways = window.width > window.height;
  const roomOverAi = useRoomOverAi();
  const project = snapshot?.project ?? null;
  const lost = useMemo(() => (snapshot ? lostAssets(snapshot, true) : []), [snapshot]);
  const missing = lost[0] ?? null;
  const finding = useFinding((s) => s.assetId !== null);
  const [skipped, setSkipped] = useState<string | null>(null);
  const typing = useKeyboardHeight() > 0 && (panel === TEXT_EDIT || panel === CAPTION_EDIT || panel === GRAPHIC_EDIT);
  const faces = useFaces((s) => s.found !== null);
  const comparing = useComparing() && !fullScreen;
  const made = useMade((s) => s.open);
  const versions = useVersions((s) => s.looks);
  const lock = useLock();

  useEffect(() => {
    refreshModels().catch(() => {});
  }, [snapshot?.sessionEpoch]);

  // Also on the way back from a screen over the editor, which may have played another project or in another size.
  const epoch = snapshot?.sessionEpoch;
  useFocusEffect(
    useCallback(() => {
      if (epoch && box.width > 0 && !fullScreen && !versions) {
        const pixels = PixelRatio.get();
        call('view', { width: Math.round(box.width * pixels), height: Math.round(box.height * pixels) }).catch(() => {});
      }
    }, [epoch, box.width, box.height, fullScreen, versions]),
  );

  useMutedPreview();
  useSpeechAfterDownload();
  useLookIssues();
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

  const item = selected(project, selection);

  useBack(() => {
    if (versions) closeVersions();
    else if (fullScreen) setFullScreen(false);
    else if (missing && missing.path !== skipped) setSkipped(missing.path);
    else if (panel) openPanel(null);
    else if (selection || picking) select(null);
    else leave();
    return true;
  });

  if (!project || !snapshot) return <View style={styles.screen} />;

  const wide = project.canvas.width > project.canvas.height;
  const durationUs = projectDuration(project);
  const empty = durationUs === 0;
  const dockBottom = liquidGlass ? Math.max(insets.bottom - 8, 12) : 0;
  const video = fitted(box, project.canvas.width / project.canvas.height);

  const askExport = () => {
    if (lost.length === 0) return openExport();
    const kinds = [...new Set(lost.map(lostKind))];
    const title =
      lost.length === 1 ? `${lost[0].name} is missing` : `${lost.length} ${kinds.length === 1 ? kinds[0] : 'file'}s are missing`;
    const find = { text: `Find ${lostKind(lost[0])}`, isPreferred: true, onPress: () => findLost(lost[0]) };
    const it = lost.length === 1 ? 'it' : 'them';
    Alert.alert(title, `Nuzky needs ${it} to export the video. Find ${it} first.`, [{ text: 'Cancel', style: 'cancel' }, find]);
  };

  /** The project stays open with its work, as on the computer; only playback and a voiceover stop. One with nothing in
   * it is closed, so it goes instead of standing on Home. */
  async function leave() {
    await closeVoiceover();
    if (snapshot && nothingIn(snapshot)) await closeProject(true).catch(() => {});
    else call('pause').catch(() => {});
    router.back();
  }

  const timelines = snapshot.timelines;
  const openName = timelines.length > 1 ? timelines.find((t) => t.open)?.name : null;
  /** The project's timelines to go to. New ones are made on the computer, which the sheet says. */
  const pickTimeline = () =>
    showActionSheet(
      {
        title: 'Timelines',
        message: 'Videos from the same media in one project. Add, rename or delete them in Nuzky on the computer.',
        options: [...timelines.map((t) => `${t.open ? '✓ ' : ''}${t.name} · ${time(t.durationUs)}`), 'Rename project', 'Cancel'],
        cancelButtonIndex: timelines.length + 1,
      },
      (i) => {
        if (i === timelines.length) return renameOpen(project.name);
        const chosen = timelines[i];
        if (chosen && !chosen.open) void closeVoiceover().then(() => openTimeline(chosen.id)).catch((e) => sayWhy(message(e)));
      },
    );
  const metaText = `${openName ? `${openName} · ` : ''}${time(durationUs)} · ${format(project)}`;
  const saveState = saveFailed ? 'Not saved' : saved ? 'Saved' : 'Saving…';
  const meta = `${metaText} · ${saveState}`;
  const renaming = {
    accessibilityRole: 'button' as const,
    accessibilityLabel: `${project.name}, ${lock ? 'AI is editing' : meta}`,
    accessibilityHint: lock ?? (openName ? 'Opens another timeline or renames the project' : 'Renames the project'),
    accessibilityState: { disabled: !!lock },
    onPress: () => (lock ? sayWhy(lock) : openName ? pickTimeline() : renameOpen(project.name)),
  };
  const metaState = (
    <View style={styles.meta} accessible accessibilityLabel={meta}>
      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.metaText}>
        {metaText}
      </Text>
      <View style={[styles.saveDot, { backgroundColor: saveFailed ? color.danger : saved ? color.ok : color.subtle }]} />
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.metaText}>
        {saveState}
      </Text>
    </View>
  );
  const metaRow =
    undone && !lock ? (
      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.metaText}>
        {undone}
      </Text>
    ) : lock ? (
      <View style={styles.meta} accessible accessibilityLabel="AI is editing">
        <View style={styles.liveDot} />
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.metaLive}>
          AI is editing
        </Text>
      </View>
    ) : saveFailed ? (
      metaState
    ) : (
      <Preparing project={project}>{metaState}</Preparing>
    );
  const missingFrame = missing && missing.path === skipped && (
    <MissingFrame project={project} assets={lost.filter((a) => a.kind !== 'audio')} finding={finding} onFind={findLost} />
  );

  const back = (
    <GlassButton Icon={ChevronLeft} label="Back to projects" size={sideways ? 36 : 44} iconSize={sideways ? 20 : 22} onPress={leave} />
  );
  const exportOff = lock ?? (empty ? NOTHING_YET : null);
  const exportButton = (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel="Export"
      accessibilityHint={exportOff ?? undefined}
      accessibilityState={{ disabled: !!exportOff }}
      onPress={() => (exportOff ? sayWhy(exportOff) : askExport())}
      style={({ pressed }) => [styles.exportButton, sideways && styles.sideExport, exportOff ? styles.dimmed : pressed && styles.pressed]}>
      <View pointerEvents="none" style={[styles.exportEdge, sideways && styles.sideExportEdge]} />
      <ArrowUpFromLine size={sideways ? 14 : 17} color="#fff" />
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={[styles.exportLabel, sideways && styles.sideExportLabel]}>
        Export
      </Text>
    </Pressable>
  );
  const step = (verb: string, what: () => Promise<Step | null>) => () => {
    if (lock) return sayWhy(lock);
    what()
      .then((done) => {
        if (!done) return;
        const text = `${verb} ${done.ai ? 'AI run' : done.label}`;
        setUndone(text);
        if (done.elsewhere) say(done.elsewhere);
        AccessibilityInfo.announceForAccessibility(text);
        if (undoneFor.current) clearTimeout(undoneFor.current);
        undoneFor.current = setTimeout(() => setUndone(null), UNDONE_MS);
      })
      .catch(() => {});
  };
  const undoRedo = (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Undo"
        accessibilityHint={lock ?? undefined}
        accessibilityState={{ disabled: !snapshot.canUndo || !!lock }}
        disabled={!snapshot.canUndo && !lock}
        hitSlop={9}
        onLongPress={() => tellStep(false)}
        onPress={step('Undid', undo)}>
        <Undo2 size={18} color={snapshot.canUndo ? color.fg : color.subtle} />
      </Pressable>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Redo"
        accessibilityHint={lock ?? undefined}
        accessibilityState={{ disabled: !snapshot.canRedo || !!lock }}
        disabled={!snapshot.canRedo && !lock}
        hitSlop={9}
        onLongPress={() => tellStep(true)}
        onPress={step('Redid', redo)}>
        <Redo2 size={18} color={snapshot.canRedo ? color.fg : color.subtle} />
      </Pressable>
    </>
  );
  const playButton = (size: number) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={playing ? 'Pause' : 'Play'}
      accessibilityHint={empty ? NOTHING_YET : undefined}
      accessibilityState={{ disabled: empty }}
      onPress={() => (empty ? sayWhy(NOTHING_YET) : togglePlay())}
      style={[styles.play, { width: size, height: size, borderRadius: size / 2 }, empty && styles.dimmed]}>
      {playing ? (
        <Pause size={size * 0.42} color="#000" fill="#000" />
      ) : (
        <Play size={size * 0.42} color="#000" strokeWidth={2} style={styles.playGlyph} />
      )}
    </Pressable>
  );
  const frameButton = (dir: 1 | -1) => {
    const Icon = dir > 0 ? StepForward : StepBack;
    return (
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={dir > 0 ? 'Next frame' : 'Previous frame'}
        accessibilityActions={[{ name: 'activate' }, { name: 'longpress', label: dir > 0 ? 'Next cut' : 'Previous cut' }]}
        onAccessibilityAction={(e) => (e.nativeEvent.actionName === 'longpress' ? goToEdge(dir) : stepPlayhead(dir))}
        disabled={empty}
        onPress={() => stepPlayhead(dir)}
        onLongPress={() => goToEdge(dir)}
        style={[styles.frameStep, empty && styles.dimmed]}>
        <Icon size={18} color={color.fg} />
      </Pressable>
    );
  };
  const emptyFrame = empty && !missingFrame && (
    <View pointerEvents="box-none" style={styles.missing}>
      <Text style={styles.missingLabel}>Your video appears here</Text>
      <Button Icon={Plus} label="Add media" height={44} reason={lock} onPress={() => router.push('/add-media')} />
    </View>
  );
  const compactPreview = !!panel && !wide;
  const layers =
    comparing && video ? <Compare project={project} frame={video} /> : <LayerGestures project={project} item={item} box={box} />;
  const timeline = (
    <Timeline
      project={project}
      compact={sideways}
      missing={lost.map((a) => a.id)}
      onMissing={() => setSkipped(null)}
      bottomInset={!liquidGlass ? 0 : !sideways ? covered || dockBottom + DOCK : item || picking ? dockBottom + DOCK : 0}
      onScrubbing={(on) => {
        useEngine.setState({ scrubbing: on });
        if (on && playing) call('pause');
      }}
      onSeek={seek}
    />
  );
  const bottom = (
    <Bottom
      project={project}
      panel={sideways && panel === 'ai' ? null : panel}
      item={item}
      picking={picking}
      sideways={sideways}
      dockBottom={dockBottom}
      safeBottom={insets.bottom}
    />
  );

  /** Sideways, a panel or a clip's toolbar takes the timeline's room when it is tall, and the preview with Play stays above it. */
  const besides = sideways && !!panel && panel !== 'ai';
  const railWidth = 76 + insets.left;
  const sideWidth = besides ? Math.max(280, Math.min(320, window.width - railWidth - insets.right - SIDE_MIDDLE)) : 250;
  const sideHead = (
    <View style={styles.aiHeader}>
      <Pressable {...renaming} style={styles.aiTitleGroup}>
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.aiTitle, lock && styles.dimmed]}>
          {project.name}
        </Text>
        {metaRow}
      </Pressable>
      {exportButton}
    </View>
  );
  const lostNotice = !!missing && missing.path !== skipped && !exports && !fullScreen && !versions;
  const covering = fullScreen || !!versions || exports || !!made || lostNotice;
  return (
    <View style={styles.screen}>
      <View
        style={styles.under}
        accessibilityElementsHidden={covering}
        importantForAccessibility={covering ? 'no-hide-descendants' : 'auto'}>
        {sideways ? (
          // Without a key React reuses the upright preview's view here, and that keeps its height.
          <View key="sideways" style={styles.row}>
            <View
              style={[
                styles.rail,
                {
                  width: railWidth,
                  paddingLeft: insets.left + 14,
                  paddingTop: Math.max(insets.top, 10),
                  paddingBottom: Math.max(insets.bottom, 10),
                },
              ]}>
              <View style={styles.railBack}>{back}</View>
              <ScrollView showsVerticalScrollIndicator={false} contentContainerStyle={styles.railTools}>
                {DOCK_TOOLS.filter((t) => !t.hidden).map(({ id, label, Icon, open }) => {
                  const on = id === (besides ? panel : 'ai');
                  return (
                    <Pressable
                      key={id}
                      accessibilityRole="button"
                      accessibilityState={{ selected: on }}
                      onPress={() => {
                        if (open) return open();
                        const next = id === 'ai' || panel === id ? null : id;
                        // A selected clip's own tools would stand in the way of one for the whole video.
                        if (next) select(null);
                        openPanel(next);
                      }}
                      style={[styles.railTool, on && styles.railToolOn]}>
                      <Icon size={19} color={on ? color.accent : color.fg} />
                      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.railLabel, on && { color: color.accent }]}>
                        {label}
                      </Text>
                    </Pressable>
                  );
                })}
              </ScrollView>
              <VoiceoverGuard quiet />
            </View>
            <EditorWidth.Provider value={middle || null}>
              <View style={styles.middle} onLayout={(e) => setMiddle(e.nativeEvent.layout.width)}>
                <View style={[styles.sidePreview, { paddingTop: Math.max(insets.top, 10) }]}>
                  <View style={styles.sideVideo} onLayout={(e) => setBox(e.nativeEvent.layout)}>
                    <Preview style={StyleSheet.absoluteFill} />
                    {video && (
                      <View pointerEvents="none" style={[styles.over, video]}>
                        <SafeZone project={project} />
                      </View>
                    )}
                    {layers}
                    {missingFrame || emptyFrame}
                    {video && !empty && <PreviewButtons project={project} video={video} panel={false} />}
                  </View>
                  {snapshot.openRunLabel ? (
                    <RunPill label={snapshot.openRunLabel} />
                  ) : faces ? (
                    <FacesBar />
                  ) : (
                    <View style={styles.sidePlayback}>
                      <GoToEnds disabled={empty}>
                        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.sideTime}>
                          <Timecode /> / {time(durationUs)}
                        </Text>
                      </GoToEnds>
                      <View style={styles.sidePlay}>
                        {frameButton(-1)}
                        {playButton(36)}
                        {frameButton(1)}
                      </View>
                      <View style={styles.sideActions}>
                        {undoRedo}
                        <Pressable accessibilityRole="button" accessibilityLabel="Full screen" onPress={() => setFullScreen(true)}>
                          <Maximize2 size={16} color={color.muted} />
                        </Pressable>
                      </View>
                    </View>
                  )}
                </View>
                {timeline}
                <VoiceoverGuard />
                {(item || picking) && bottom}
              </View>
            </EditorWidth.Provider>
            <View
              style={[
                styles.aiColumn,
                { width: sideWidth + insets.right, paddingRight: insets.right, paddingTop: Math.max(insets.top, 14) },
              ]}>
              {besides ? (
                <>
                  <View>
                    {sideHead}
                    <VoiceoverGuard quiet />
                  </View>
                  <EditorWidth.Provider value={sideWidth}>
                    <View style={styles.sidePanel}>
                      <View style={(item || picking) && liquidGlass ? [styles.floatingPanel, { bottom: dockBottom }] : styles.sidePanel}>
                        <OpenTool project={project} panel={panel} item={item} picking={picking} />
                      </View>
                    </View>
                  </EditorWidth.Provider>
                </>
              ) : (
                <AiPanel header={sideHead} />
              )}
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
                      ? roomOverAi
                      : typing && covered
                        ? window.height - covered
                        : panel && covered && !full
                          ? Math.max(260, Math.min(window.height - PANEL_TIMELINE, window.height - covered - ABOVE_PANEL))
                          : panel || wide
                            ? (full ? 350 : panel ? 300 : 340) + insets.top - 62
                            : window.height - (liquidGlass ? dockBottom : insets.bottom) - DOCK - TIMELINE_ROOM,
                },
              ]}>
              <Preview ambient style={StyleSheet.absoluteFill} />
              <View pointerEvents="none" style={styles.ambientFade} />
              <View style={{ height: insets.top }} />
              <View style={styles.topBar}>
                {back}
                <Pressable {...renaming} style={styles.titleGroup}>
                  <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.projectTitle, lock && styles.dimmed]}>
                    {project.name}
                  </Text>
                  {metaRow}
                </Pressable>
                {exportButton}
              </View>
              <View
                style={[
                  styles.videoWrap,
                  compactPreview && styles.videoWrapCompact,
                  wide && (!panel || panel === 'ai') && styles.videoWide,
                ]}
                onLayout={(e) => setBox(e.nativeEvent.layout)}>
                {video && (
                  <View
                    pointerEvents="none"
                    style={[styles.card, { top: video.top, left: video.left, width: video.width, height: video.height }]}>
                    <Preview style={StyleSheet.absoluteFill} />
                    <SafeZone project={project} />
                    <View style={styles.cardRim} />
                  </View>
                )}
                {layers}
                {missingFrame || emptyFrame}
                {video && !empty && (
                  <PreviewButtons
                    project={project}
                    video={video}
                    margin={wide ? styles.videoWide.marginHorizontal : 0}
                    panel={!!panel}
                    onFull={() => setFullScreen(true)}
                  />
                )}
              </View>
              {lock && panel !== 'ai' ? (
                <RunPill label={snapshot.openRunLabel ?? ''} />
              ) : faces && panel !== 'ai' ? (
                <FacesBar />
              ) : (
                <View style={[styles.playbackRow, compactPreview && styles.playbackRowCompact]}>
                  <GoToEnds disabled={empty}>
                    <Glass radius={18}>
                      <View style={styles.pill}>
                        <Text maxFontSizeMultiplier={FIXED_TEXT} style={type.timecode}>
                          <Timecode />
                        </Text>
                      </View>
                    </Glass>
                  </GoToEnds>
                  <View pointerEvents="box-none" style={styles.playSlot}>
                    {frameButton(-1)}
                    {playButton(48)}
                    {frameButton(1)}
                  </View>
                  <Glass radius={18} style={lock ? styles.dimmed : undefined}>
                    <View style={[styles.pill, styles.undoPill]}>{undoRedo}</View>
                  </Glass>
                </View>
              )}
            </View>
            {!full && !typing && timeline}
            {liquidGlass && <View style={[styles.underDock, { height: dockBottom }]} />}
            <VoiceoverGuard />
            {bottom}
          </>
        )}
      </View>
      {!covering && <Tour />}
      {fullScreen && <FullScreen project={project} durationUs={durationUs} onClose={() => setFullScreen(false)} />}
      {versions && <CompareVersions project={project} looks={versions} />}
      <Exports project={project} />
      {made && (
        <ExportDone
          key={made.path}
          result={made}
          title={madeTitle(made.path)}
          cover={null}
          back="Back to the editor"
          onBack={closeMade}
          onKeepEditing={closeMade}
        />
      )}
      {missing && lostNotice && (
        <Notice
          Icon={FileX}
          title={`A ${lostKind(missing)} is missing`}
          text={`${missing.name} was moved or deleted. Pick the same ${lostKind(missing)} again to put the clip back.`}
          action={finding ? 'Finding…' : `Find ${lostKind(missing)}`}
          onAction={() => findLost(missing)}
          onClose={() => setSkipped(missing.path)}
        />
      )}
    </View>
  );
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
        {lost.name} is missing
      </Text>
      <Pressable accessibilityRole="button" onPress={() => onFind(lost)} style={styles.missingButton}>
        <Text style={styles.missingButtonLabel}>{finding ? 'Finding…' : `Find ${lostKind(lost)}`}</Text>
      </Pressable>
    </View>
  );
}

/** The time under the playhead: a tap goes to the start of the video, and from there to its end. */
function GoToEnds({ disabled, children }: { disabled: boolean; children: ReactNode }) {
  const atStart = useEngine((s) => s.transport.tUs === 0);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={atStart ? 'Go to the end' : 'Go to the start'}
      hitSlop={4}
      disabled={disabled}
      onPress={() => goTo(atStart ? 'end' : 'start')}>
      {children}
    </Pressable>
  );
}

/** Where the video sits in the preview box, drawn to fit as the native preview draws it. */
function fitted(box: { width: number; height: number }, aspect: number) {
  if (!box.width || !box.height) return null;
  const width = Math.min(box.width, box.height * aspect);
  const height = width / aspect;
  const left = (box.width - width) / 2;
  return { top: (box.height - height) / 2, left, right: left, width, height };
}

/** The dock, an open tool's panel, or the toolbar of the selected item or the picked clips with its open tool's panel above it. */
/** The panel of the open tool: of the picked clips, the selected one or the whole video. */
function OpenTool({ project, panel, item, picking }: { project: Project; panel: string | null; item: Item | null; picking: boolean }) {
  if (picking) return <PickPanel project={project} id={panel} />;
  if (item) {
    const tool = ITEM_TOOLS.find((t) => t.id === panel);
    return tool?.Panel ? <tool.Panel project={project} item={item} /> : null;
  }
  const tool = DOCK_TOOLS.find((t) => t.id === panel);
  return tool?.Panel ? <tool.Panel project={project} /> : null;
}

function Bottom({
  project,
  panel,
  item,
  picking,
  sideways,
  dockBottom,
  safeBottom,
}: {
  project: Project;
  panel: string | null;
  item: Item | null;
  picking: boolean;
  /** A panel stands beside the preview then, not over the toolbar. */
  sideways: boolean;
  dockBottom: number;
  safeBottom: number;
}) {
  const locked = useEngine((s) => !!s.snapshot?.openRunLabel);
  const dockAt = useRef(0);
  if ((item || picking) && panel !== 'ai') {
    return (
      <View
        onLayout={coverBottom(liquidGlass ? dockBottom : 0)}
        style={liquidGlass ? [styles.floatingPanel, { bottom: dockBottom }] : { paddingBottom: safeBottom, backgroundColor: color.panel }}>
        {!sideways && <OpenTool project={project} panel={panel} item={item} picking={picking} />}
        <Bar floating={liquidGlass} tint={TOOLBAR_TINT}>
          {item ? <ItemToolbar item={item} project={project} active={panel} /> : <PickToolbar project={project} active={panel} />}
        </Bar>
      </View>
    );
  }
  if (DOCK_TOOLS.some((t) => t.id === panel && t.Panel)) return <OpenTool project={project} panel={panel} item={null} picking={false} />;
  return (
    <View
      onLayout={coverBottom(liquidGlass ? dockBottom : 0)}
      style={liquidGlass ? [styles.floatingPanel, { bottom: dockBottom }] : { paddingBottom: safeBottom, backgroundColor: color.panel }}>
      <Bar floating={liquidGlass}>
        <DockScroll at={dockAt}>
          {DOCK_TOOLS.filter((t) => !t.hidden).map(({ id, label, Icon, open, always }) => {
            const off = locked && !always;
            return (
              <Pressable
                key={id}
                accessibilityRole="button"
                accessibilityState={{ disabled: off }}
                accessibilityHint={off ? AI_EDITING : undefined}
                onPress={() => (off ? sayWhy(AI_EDITING) : open ? open() : openPanel(id))}
                style={[styles.tool, off && styles.locked]}>
                <Icon size={22} color={color.fg} />
                <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.toolLabel}>
                  {label}
                </Text>
              </Pressable>
            );
          })}
        </DockScroll>
      </Bar>
    </View>
  );
}

/** The dock's tools in a row, which is where it was left when it comes back after a clip's toolbar. */
function DockScroll({ at, children }: { at: RefObject<number>; children: ReactNode }) {
  const [from] = useState({ x: at.current, y: 0 });
  return (
    <ScrollView
      horizontal
      showsHorizontalScrollIndicator={false}
      contentOffset={from}
      scrollEventThrottle={16}
      onScroll={(e) => (at.current = e.nativeEvent.contentOffset.x)}
      contentContainerStyle={styles.dockItems}>
      {children}
    </ScrollView>
  );
}

/** The dock's surface: a floating glass capsule on iOS 26, a solid bar elsewhere. */
function Bar({ floating, tint = BAR_TINT, children }: { floating: boolean; tint?: string; children: React.ReactNode }) {
  if (!floating) return <View style={styles.solidDock}>{children}</View>;
  return (
    <Glass radius={31} tint={tint} shadow={BAR_SHADOW} fill style={{ width: '100%' }}>
      <View style={{ width: '100%' }}>{children}</View>
    </Glass>
  );
}

const BAR_TINT = '#1e1e22b3';
const BAR_SHADOW = '0px 10px 28px #000000a0';
const TOOLBAR_TINT = '#222226d9';

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  under: { flex: 1 },
  previewArea: { overflow: 'hidden' },
  ambientFade: { ...StyleSheet.absoluteFill, backgroundImage: `linear-gradient(to bottom, ${color.bg}00 55%, ${color.bg} 100%)` },
  topBar: { height: 44, marginTop: 2, flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: 16 },
  over: { position: 'absolute' },
  row: { flex: 1, flexDirection: 'row' },
  rail: {
    backgroundColor: color.panel,
    borderRightWidth: 1,
    borderRightColor: '#ffffff12',
    alignItems: 'center',
  },
  railBack: { marginBottom: 6 },
  railTools: { gap: 2 },
  railTool: { width: 62, borderRadius: 10, alignItems: 'center', gap: 3, paddingVertical: 7 },
  railToolOn: { backgroundColor: '#2997ff1f' },
  railLabel: { color: color.muted, fontFamily: font.medium, fontSize: 10 },
  middle: { flex: 1 },
  sidePreview: { flex: 1, backgroundColor: '#000', gap: 8 },
  sideVideo: { flex: 1 },
  sidePlayback: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: 14, paddingBottom: 8 },
  sideTime: { color: color.muted, fontFamily: font.mono, fontSize: 12 },
  sidePlay: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  sideActions: { flexDirection: 'row', alignItems: 'center', gap: 16 },
  aiColumn: { backgroundColor: color.panel, borderLeftWidth: 1, borderLeftColor: '#ffffff12' },
  sidePanel: { flex: 1 },
  aiHeader: { flexDirection: 'row', alignItems: 'center', gap: 8, paddingHorizontal: 14, paddingBottom: 10 },
  aiTitleGroup: { flex: 1, gap: 1 },
  aiTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  sideExport: { height: 32, borderRadius: 16, paddingHorizontal: 12, gap: 5 },
  sideExportEdge: { borderRadius: 16 },
  sideExportLabel: { fontSize: 13 },
  titleGroup: { flex: 1, height: 44, alignItems: 'center', justifyContent: 'center', gap: 1 },
  projectTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  meta: { flexDirection: 'row', alignItems: 'center', gap: 5 },
  metaText: { flexShrink: 1, color: color.muted, fontFamily: font.medium, fontSize: 12 },
  metaLive: { color: color.accent, fontFamily: font.semibold, fontSize: 12 },
  saveDot: { width: 5, height: 5, borderRadius: 2.5 },
  liveDot: { width: 6, height: 6, borderRadius: 3, backgroundColor: color.accent },
  exportButton: {
    height: 44,
    borderRadius: 22,
    paddingHorizontal: 16,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: color.accentStrong,
  },
  exportEdge: { ...StyleSheet.absoluteFill, borderRadius: 22, borderTopWidth: 1, borderColor: '#ffffff33' },
  exportLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 15 },
  dimmed: { opacity: 0.4 },
  pressed: { filter: [{ brightness: 0.9 }] },
  videoWrap: { flex: 1, marginTop: 10, marginBottom: 8 },
  videoWrapCompact: { marginTop: 4, marginBottom: 2 },
  card: { position: 'absolute', borderRadius: 10, overflow: 'hidden' },
  cardRim: { ...StyleSheet.absoluteFill, borderRadius: 10, borderWidth: 1, borderColor: '#ffffff1a' },
  videoWide: { marginHorizontal: 40 },
  playbackRow: {
    height: 48,
    marginBottom: 9,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingLeft: 16,
    paddingRight: 26,
  },
  playbackRowCompact: { marginBottom: 0 },
  pill: { height: 36, paddingHorizontal: 12, gap: 4, flexDirection: 'row', alignItems: 'center' },
  undoPill: { paddingHorizontal: 14, gap: 18 },
  playSlot: {
    position: 'absolute',
    left: 0,
    right: 0,
    top: 0,
    bottom: 0,
    flexDirection: 'row',
    gap: 2,
    alignItems: 'center',
    justifyContent: 'center',
  },
  frameStep: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  play: { backgroundColor: '#ffffff', alignItems: 'center', justifyContent: 'center', boxShadow: '0px 4px 14px #00000080' },
  playGlyph: { marginLeft: 2 },
  floatingPanel: { position: 'absolute', left: 12, right: 12, gap: 8 },
  solidDock: { backgroundColor: color.panel, borderTopWidth: 1, borderTopColor: color.hairline },
  dockItems: { height: 62, paddingHorizontal: 6, alignItems: 'center' },
  tool: { minWidth: 56, paddingHorizontal: 2, height: 50, alignItems: 'center', justifyContent: 'center', gap: 4 },
  toolLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  locked: { opacity: 0.35 },
  underDock: { position: 'absolute', left: 0, right: 0, bottom: 0, backgroundColor: color.well },
  missing: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center', gap: 10, padding: 24 },
  missingLabel: { color: color.fg, fontFamily: font.medium, fontSize: 14, textAlign: 'center' },
  missingButton: { height: 36, paddingHorizontal: 16, borderRadius: 18, backgroundColor: color.fg, justifyContent: 'center' },
  missingButtonLabel: { color: '#000', fontFamily: font.semibold, fontSize: 13 },
});
