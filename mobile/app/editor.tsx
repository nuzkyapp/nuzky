import { Stack, useFocusEffect, useRouter } from 'expo-router';
import {
  ArrowUpFromLine,
  ChevronDown,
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
  X,
  type LucideIcon,
} from 'lucide-react-native';
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import {
  AccessibilityInfo,
  Alert,
  Animated,
  PixelRatio,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type ScrollViewInstance,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { AI_EDITING, AROUND_PANEL, EditorWidth, useEditorWidth, useLock } from '../src/editor/state';
import { ElsewhereNotice } from '../src/components/Nearby';
import { Notice } from '../src/components/Notice';
import { ExportDone } from '../src/editor/ExportDone';
import { format } from '../src/editor/ExportSheet';
import { Exports } from '../src/editor/export/Exports';
import { openExport, useExportCovers } from '../src/editor/export/exporting';
import { CompareVersions } from '../src/editor/ai/CompareVersions';
import { closeMade, madeTitle, useMade } from '../src/editor/ai/made';
import { closeVersions, useVersions } from '../src/editor/ai/versions';
import { captionTracks } from '../src/editor/captions';
import { useFaces } from '../src/editor/faces';
import { Compare, useComparing } from '../src/editor/Compare';
import { FullScreen } from '../src/editor/FullScreen';
import { useLookIssues } from '../src/editor/looks';
import { Preparing } from '../src/editor/Preparing';
import { togglePlay, useLoopedPreview, useMutedPreview } from '../src/editor/playback';
import { PreviewButtons, SafeZone } from '../src/editor/PreviewButtons';
import { AiPanel, RunPill, useRoomOverAi } from '../src/editor/panels/Ai';
import { FacesBar } from '../src/editor/panels/Faces';
import { PickToolbar } from '../src/editor/panels/Pick';
import { OpenTool, opensPanel } from '../src/editor/OpenTool';
import { PagedEditor } from '../src/editor/PagedEditor';
import { isWide, placesOf } from '../src/editor/places';
import { MORE_TOOLS } from '../src/editor/SideTools';
import { Timecode } from '../src/editor/parts';
import type { Project } from '../src/types';
import { fileName } from '../../src/lib/importText';
import type { Asset as MediaAsset } from '../../src/lib/types';
import {
  CAPTION_EDIT,
  GRAPHIC_EDIT,
  TEXT_EDIT,
  coverBottom,
  itemsOf,
  mainClips,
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
import { LayerGestures } from '../src/editor/LayerGestures';
import { useMarking } from '../src/editor/marking';
import { VoiceoverGuard } from '../src/editor/panels/Voiceover';
import { DOCK_TOOLS, ItemToolbar, type DockTool } from '../src/editor/tools';
import { RECORDING, closeVoiceover, useVoiceover } from '../src/editor/voiceover';
import { Preview, call, closeProject, message, pauseToMove, redo, seek, undo, useEngine, resolveRecovery, type Step } from '../src/engine';
import { say, sayWhy } from '../src/Messages';
import { Glass } from '../src/Glass';
import { CaptionGhosts, PauseGhosts } from '../src/intro/GhostLayer';
import { IntroBottom } from '../src/intro/Bottom';
import { BUTTON, CAPTION_ROOM, DOCK as INTRO_DOCK, lanesOf, stageOf } from '../src/intro/layout';
import { VoiceLines } from '../src/intro/Lines';
import { AFTER_MOVE_MS, Arrive, Counted, Fade, Reveal, Shift, Slide, Veil, useCalm } from '../src/intro/motion';
import { Poster } from '../src/intro/Poster';
import { CaptionOnVideo, ComingRow, NextMove, SkippedToast, Steps, others } from '../src/intro/Parts';
import { comingText, readable, useWaiting, waitForWifi } from '../src/intro/words';
import { IntroWork } from '../src/intro/Work';
import { canAsk, cutPauses, hearWords, inWords, leaveIntro, leftOf, resultText, seconds, skipIntro, useDrawsNext, useIntro, useIntroHere, useStep } from '../src/intro';
import { editsWithAi, loadStatus, providerName, useAi } from '../src/ai';
import { useSpeechDownload } from '../src/components/SpeechDownload';
import { useOnline, useSettings } from '../src/settings';
import { MORE, More, useMore } from '../src/WholeRow';
import { nothingIn, renameOpen } from '../src/library';
import { refreshModels } from '../src/models';
import { useKeyboardHeight } from '../src/phone';
import { emptyShots, shotAt } from '../../src/lib/shots';
import { remindSong, useMissingSongs, useSilentSong } from '../src/editor/songs';
import { ShotToFill, SilentSong, VideoMark, VideoSwitcher } from '../src/editor/TeamBar';
import { useHasTeams } from '../src/teams';
import { useSpeechAfterDownload } from '../src/speech';
import { FIXED_TEXT, color, font, liquidGlass, time, type } from '../src/theme';
import { Button, GlassButton, megabytes } from '../src/ui';
import { useBack } from '../src/useBack';
import { Region, pageOf, useHalfFolded, useRoom, useSides, useWhole } from '../src/layout';
import { RailButton } from '../src/Rail';

const DOCK = 62;
/** The least room over the top bar, which a window beside another app gets no safe area for. */
const LEAST_TOP = 10;
const DOCK_ROOM = 90;
const TIMELINE_ROOM = 160;
const PANEL_TIMELINE = 388;
const ABOVE_PANEL = 126;
/** What the preview with Play keeps over a panel, where the panel leaves that much. */
const HEAD = 260;
/** The least the top bar, the video and the row with Play need under the status bar. With less, the row is away. */
const LEAST_HEAD = 200;
/** What the preview's row under it needs beside a panel with the phone held sideways. */
const SIDE_MIDDLE = 340;
/** How long the line under the project's name says what Undo took back. */
const UNDONE_MS = 2500;
/** The line that says what came of the intro, under Play. */
const RESULT = 26;
/** The room Intro skipped takes over the dock. */
const TOAST = 76;
const NO_KEYS: string[] = [];
/** The place of a picture that does not move. */
const NOWHERE = { left: 0, top: 0, width: 0, height: 0 };

/** Where captions will be before their words are known: one over each clip. */
const blanks = (project: Project) => mainClips(project).map((c) => ({ startUs: c.startUs, endUs: c.startUs + c.durationUs, text: '' }));

/** The editor in the window's layout. The intro is drawn for a phone, so elsewhere it has a page of its own. */
export default function EditorScreen() {
  const whole = useWhole();
  const step = useStep();
  const teaches = step !== null && step !== 'whole';
  const exports = useExportCovers();
  const made = useMade((s) => !!s.open);
  const versions = useVersions((s) => !!s.looks);
  /** What covers the editor lays itself out in the whole window. */
  const page = teaches && !exports && !made && !versions ? pageOf(whole) : null;
  return (
    <Region frame={page?.frame ?? null} insets={page?.insets}>
      <Editor paged={whole.layout !== 'phone' && !teaches} />
    </Region>
  );
}

function Editor({ paged }: { paged: boolean }) {
  const safe = useSafeAreaInsets();
  const insets = { ...safe, top: Math.max(safe.top, LEAST_TOP) };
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
  const window = useRoom();
  const whole = useWhole();
  /** The intro fits such a window also turned. */
  const roomy = whole.layout === 'pages' || whole.layout === 'stacked';
  const halfFolded = useHalfFolded();
  const sides = useSides();
  const sideways = !paged && window.width > window.height;
  const roomOverAi = useRoomOverAi();
  const project = snapshot?.project ?? null;
  const gone = snapshot?.missing;
  const lost = useMemo(() => (project && gone ? lostAssets({ project, missing: gone }, true) : []), [project, gone]);
  const lostIds = useMemo(() => lost.map((a) => a.id), [lost]);
  const missing = lost[0] ?? null;
  const finding = useFinding((s) => s.assetId !== null);
  const [skipped, setSkipped] = useState<string | null>(null);
  const keyboardHeight = useKeyboardHeight();
  const keyboard = keyboardHeight > 0;
  const reading = useVoiceover((s) => s.phase === 'recording' || s.phase === 'stopping' || s.phase === 'countdown');
  const typing = keyboard && (panel === TEXT_EDIT || panel === CAPTION_EDIT || panel === GRAPHIC_EDIT);
  const faces = useFaces((s) => s.found !== null);
  const comparing = useComparing() && !fullScreen;
  const made = useMade((s) => s.open);
  const versions = useVersions((s) => s.looks);
  const lock = useLock();
  const hasTeams = useHasTeams();
  const songs = useMissingSongs();
  const hollow = useEngine((s) => (s.snapshot && !s.transport.playing ? (shotAt(s.snapshot.project, s.transport.tUs)?.clip ?? null) : null));

  const step = useStep();
  const intro = useIntroHere();
  const { view, words, handed, held, byHand, closing, settling, opening } = useIntro();
  const aiModel = useSettings((s) => s.aiModel);
  const marks = useSettings((s) => s.intro?.kept) ?? NO_KEYS;
  const drawNext = useDrawsNext();
  const { online } = useOnline();
  const connected = useAi(editsWithAi);
  const byAi = canAsk(online, connected, byHand);
  const waiting = useWaiting();
  const modelBytes = useSpeechDownload().total;
  const running = step !== null;
  /** What takes long to build comes once the picture the video was picked by has travelled most of its way. */
  const [start] = useState(() => opening?.rect);
  const travels = !!start;
  const calm = useCalm(travels);
  const [landed, setLanded] = useState(!travels);
  useEffect(() => {
    if (landed || !calm) return;
    const land = setTimeout(() => setLanded(true), AFTER_MOVE_MS);
    return () => clearTimeout(land);
  }, [landed, calm]);

  useEffect(() => {
    refreshModels().catch(() => {});
  }, [snapshot?.sessionEpoch]);
  useEffect(() => {
    if (running) loadStatus().catch(() => {});
  }, [running]);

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
  useLoopedPreview();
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

  const marking = useMarking();
  const item = selected(project, selection);
  /** A card over the toolbar says why the selected song is silent. */
  const silentSong = useSilentSong(item?.clip);
  const saysSilent = !!silentSong && !panel && !picking;
  useEffect(() => {
    if (!paged && panel === MORE_TOOLS) openPanel(null);
  }, [paged, panel]);

  useBack(() => {
    if (versions) closeVersions();
    else if (fullScreen) setFullScreen(false);
    else if (missing && missing.path !== skipped) setSkipped(missing.path);
    else if (marking) marking.leave();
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
  const aspect = project.canvas.width / project.canvas.height;
  const coming = readable(waiting) || held === 'captions' ? 'words' : 'coming';
  /** Where the intro puts everything, null in the editor as it always is. */
  const stage =
    step && step !== 'whole' && !panel && !sideways && !paged
      ? stageOf(step, coming, byAi, { width: window.width, height: window.height, top: insets.top, bottom: insets.bottom }, aspect)
      : null;
  const result = !stage && !panel && !sideways && intro ? resultText(project, view) : '';
  const left = closing ?? leftOf(view, marks);
  const toast = !!intro?.skipped && !panel && !item && !picking && !sideways;
  const plainHead = wide
    ? 340 + insets.top - 62
    : window.height - (liquidGlass ? dockBottom : insets.bottom) - DOCK - TIMELINE_ROOM - (toast ? TOAST : 0);
  const plainLanes = window.height - plainHead - (liquidGlass ? 0 : insets.bottom + DOCK);
  /** The intro is on screen: it lays everything out as the whole editor does, and its steps only slide it (`Slide`). */
  const inIntro = step !== null && !panel && !sideways && !paged;
  const switches = hasTeams && !step && !sideways;
  const placed = inIntro
    ? { width: window.width - (wide ? 80 : 0), height: plainHead - insets.top - 46 - 18 - 57 - RESULT }
    : null;
  /** What is open beside the video or under it. On two pages the project's steps stand there while nothing is. */
  const opened = panel && (panel === MORE_TOOLS || opensPanel({ panel, item: panel === 'ai' ? null : item, picking: picking && panel !== 'ai' })) ? panel : null;
  const stands = !opened && !saysSilent && whole.layout === 'pages' && (!isWide(aspect) || halfFolded) ? 'project' : null;
  const places = paged
    ? placesOf({
        whole,
        aspect,
        open: opened === 'transcript' ? 'words' : opened || stands || saysSilent ? 'panel' : 'nothing',
        keyboard: keyboardHeight,
        words: typing,
        reading,
      })
    : null;
  const shownBox = placed ?? places?.video ?? box;
  const video = fitted(shownBox, aspect);
  const home = placed && video ? { left: video.left + (wide ? 40 : 0), top: video.top + insets.top + 56, width: video.width, height: video.height } : NOWHERE;
  const playTop = plainHead - 57 - RESULT;

  const askExport = () => {
    const [shot, ...others] = emptyShots(project);
    if (shot) {
      const count = others.length + 1;
      const fill = () => router.push({ pathname: '/fill-shots', params: { clip: shot.clip.id } });
      return Alert.alert(count === 1 ? 'One shot is still empty' : `${count} shots are still empty`, count === 1 ? 'Fill it first, or delete it.' : 'Fill them first, or delete the ones you leave out.', [
        { text: 'Cancel', style: 'cancel' },
        { text: count === 1 ? 'Fill it' : 'Fill them', isPreferred: true, onPress: fill },
      ]);
    }
    if (lost.length === 0) return remindSong(project, songs, router, openExport);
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
    leaveIntro(step);
    await closeVoiceover();
    if (snapshot && nothingIn(snapshot)) await closeProject(true).catch(() => {});
    else call('pause').catch(() => {});
    call('nearbyClosed').catch(() => {});
    router.back();
  }

  const timelines = snapshot.timelines;
  const openName = timelines.length > 1 ? timelines.find((t) => t.open)?.name : null;
  const skipButton = (
    <Glass radius={22}>
      <Pressable accessibilityRole="button" accessibilityLabel="Skip intro" onPress={skipIntro} style={styles.skip}>
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.skipLabel}>
          Skip intro
        </Text>
      </Pressable>
    </Glass>
  );
  const metaText = `${openName ? `${openName} · ` : ''}${time(durationUs)} · ${format(project)}`;
  const saveState = saveFailed ? 'Not saved' : saved ? 'Saved' : 'Saving…';
  const meta = `${metaText} · ${saveState}`;
  const renaming = {
    accessibilityRole: 'button' as const,
    accessibilityLabel: `${project.name}, ${lock ?? meta}`,
    accessibilityHint: lock ?? (openName ? 'Lists the timelines of the project' : 'Renames the project'),
    accessibilityState: { disabled: !!lock },
    onPress: () => (lock ? sayWhy(lock) : openName ? router.push('/timelines') : renameOpen(project.name)),
  };
  const lockedBy = snapshot.openRunLabel ? `${providerName(aiModel)} is editing` : `On ${snapshot.elsewhere}`;
  const metaState = (
    <View style={styles.meta} accessible accessibilityLabel={meta}>
      {step ? (
        <Counted value={durationUs} text={(us) => time(us, true)} style={styles.metaText} />
      ) : (
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.metaText}>
          {metaText}
        </Text>
      )}
      <View style={[styles.saveDot, { backgroundColor: saveFailed ? color.danger : saved ? color.ok : color.subtle }]} />
      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.metaText, styles.saveState]}>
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
      <View style={styles.meta} accessible accessibilityLabel={lockedBy}>
        <View style={styles.liveDot} />
        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.metaLive}>
          {lockedBy}
        </Text>
      </View>
    ) : saveFailed || stage ? (
      metaState
    ) : (
      <Preparing project={project}>{metaState}</Preparing>
    );
  const shotToFill = !step && hollow && !panel && !saysSilent && <ShotToFill project={project} clip={hollow} />;
  const missingFrame = missing && missing.path === skipped && (
    <MissingFrame project={project} assets={lost.filter((a) => a.kind !== 'audio')} finding={finding} onFind={findLost} />
  );

  const back = (
    <GlassButton Icon={ChevronLeft} label="Back to projects" size={sideways ? 36 : 44} iconSize={sideways ? 20 : 22} onPress={leave} />
  );
  const exportOff = lock ?? (empty ? NOTHING_YET : paged && reading ? RECORDING : null);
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
  const history = (verb: string, what: () => Promise<Step | null>) => () => {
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
  const stepButton = (label: 'Undo' | 'Redo', can: boolean, Icon: LucideIcon, onPress: () => void) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={lock ?? undefined}
      accessibilityState={{ disabled: !can || !!lock }}
      disabled={!can && !lock}
      hitSlop={9}
      onLongPress={() => !marking && tellStep(label === 'Redo')}
      onPress={onPress}>
      <Icon size={18} color={can ? color.fg : color.subtle} />
    </Pressable>
  );
  const undoRedo = (
    <>
      {marking
        ? stepButton('Undo', !!marking.undo, Undo2, () => marking.undo?.())
        : stepButton('Undo', snapshot.canUndo, Undo2, history('Undid', undo))}
      {stepButton('Redo', snapshot.canRedo && !marking, Redo2, history('Redid', redo))}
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
        <Play size={size * 0.42} color="#000" fill="#000" style={styles.playGlyph} />
      )}
    </Pressable>
  );
  /** Beside a panel the row under the preview has room for the time without the video's length. */
  const tight = sideways && middle > 0 && middle < TIGHT;
  const narrow = !!places?.transport && places.transport.width < PLAY_ROW;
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
        style={[styles.frameStep, tight && styles.frameStepTight, narrow && styles.frameStepNarrow, empty && styles.dimmed]}>
        <Icon size={18} color={color.fg} />
      </Pressable>
    );
  };
  const playback = (size: number) => (
    <>
      <GoToEnds disabled={empty}>
        <Glass radius={18}>
          <View style={[styles.pill, narrow && styles.pillNarrow]}>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={type.timecode}>
              <Timecode />
            </Text>
          </View>
        </Glass>
      </GoToEnds>
      <View pointerEvents="box-none" style={styles.playSlot}>
        {frameButton(-1)}
        {playButton(size)}
        {frameButton(1)}
      </View>
      <Glass radius={18} style={lock ? styles.dimmed : undefined}>
        <View style={[styles.pill, styles.undoPill, narrow && styles.undoPillNarrow]}>{undoRedo}</View>
      </Glass>
    </>
  );
  const emptyFrame = empty && !missingFrame && (
    <View pointerEvents="box-none" style={styles.missing}>
      <Text style={styles.missingLabel}>Your video appears here</Text>
      <Button Icon={Plus} label="Add media" height={44} reason={lock} onPress={() => router.push('/add-media')} />
    </View>
  );
  const overPanel = window.height - covered;
  const cramped = panel === 'ai' ? keyboard : !!panel && !full && covered > 0 && overPanel - insets.top < LEAST_HEAD;
  const headHeight = inIntro
    ? plainHead
    : panel === 'ai'
      ? roomOverAi
      : typing && covered
        ? overPanel
        : (panel || saysSilent) && covered && !full
          ? Math.min(overPanel, Math.max(HEAD, Math.min(window.height - PANEL_TIMELINE, overPanel - ABOVE_PANEL)))
          : panel || wide
            ? (full ? 350 : panel ? 300 : 340) + insets.top - 62
            : plainHead;
  const compactPreview = !!panel && !wide;
  const several = left.length === 1 ? 'the last one' : `the other ${inWords(left.length)}`;
  const keptHere = view?.ghosts.filter((ghost) => marks.includes(ghost.key)).length ?? 0;
  const headline =
    step === 'split'
      ? { title: 'Cut where you stop talking', why: 'The dashed part is silence.' }
      : step === 'none'
        ? { title: 'No long pauses. Nice.', why: 'Drag to a spot you like and split there.' }
        : step === 'delete'
          ? { title: 'Drop the silence', why: 'Delete it, and the gap closes by itself.' }
          : step === 'rest' && byAi
            ? { title: `Ask for ${several}`, why: 'Same cuts, in one go.' }
            : step === 'rest'
              ? keptHere === 0
                ? { title: others(left.length, 'Cut'), why: 'Each line ends where you stop talking. Tap a pause to keep it.' }
                : {
                    title: left.length === 0 ? `Keep ${keptHere === 1 ? 'it' : 'them all'}` : `Cut ${inWords(left.length)}, keep ${inWords(keptHere)}`,
                    why: `The kept ${keptHere === 1 ? 'pause stays' : 'pauses stay'} in the video. Tap ${keptHere === 1 ? 'it' : 'one'} again to cut it.`,
                  }
              : step === 'captions'
                ? coming === 'words'
                  ? { title: waiting.kind === 'making' || held === 'captions' ? 'Your words become captions' : 'Tap a style to keep the captions' }
                  : comingText(waiting, modelBytes)
                : { title: 'Listening for silence', why: 'You can start as soon as the first pause is found.' };
  /** The title waits for what moves under it, and comes sooner where nothing does. */
  const titleAfter = step === 'delete' || waiting.kind === 'making' || held === 'captions' ? 60 : AFTER_MOVE_MS + 60;
  const comingRow =
    waiting.kind === 'download'
      ? {
          label: `${Math.ceil(waiting.done / 1e6)} of ${megabytes(waiting.total)}`,
          value: waiting.total ? waiting.done / waiting.total : 0,
          action: waiting.cellular ? { label: 'Wait for Wi-Fi', run: waitForWifi } : undefined,
        }
      : waiting.kind === 'writing'
        ? { label: waiting.progress < 0.01 ? 'Listening to your voice' : `${Math.round(waiting.progress * 100)}\u00a0%`, value: waiting.progress }
        : waiting.kind === 'refused' || waiting.kind === 'failed'
          ? { label: waiting.kind === 'failed' ? 'Stopped' : megabytes(modelBytes), value: null, action: { label: waiting.kind === 'failed' ? 'Try again' : 'Download', run: () => hearWords(online) } }
          : null;
  const layers =
    comparing && video ? <Compare project={project} frame={video} /> : <LayerGestures project={project} item={item} box={shownBox} />;
  const above = stage && step === 'captions' ? CAPTION_ROOM : 0;
  const tall = stage && !stage.listed ? stage.main : undefined;
  const nextMove = !step && !panel && drawNext && !item && !lock && !captionTracks(project).speech ? left : null;
  const timelineIn = (bottomInset: number, strip?: number) => (
    <Timeline
      tall={tall}
      above={above}
      over={
        step === 'captions' && stage
          ? (place) => <CaptionGhosts words={coming === 'words' && words?.length ? words : blanks(project)} real={held === 'captions'} place={place} />
          : stage
            ? (place) => (
                <PauseGhosts
                  ghosts={step === 'none' || settling ? [] : left}
                  chosen={step === 'delete' ? left[0]?.key : undefined}
                  listening={step === 'listening'}
                  heardUntilUs={view?.done ? undefined : (view?.heardUntilUs ?? 0)}
                  endUs={durationUs}
                  place={place}
                />
              )
            : nextMove?.length
              ? (place) => (
                  <PauseGhosts
                    ghosts={nextMove}
                    endUs={durationUs}
                    place={place}
                    onPress={(ghost) =>
                      say(`${seconds(ghost.endUs - ghost.startUs)} of silence.`, { label: 'Cut it', run: () => cutPauses([ghost]) })
                    }
                  />
                )
              : undefined
      }
      project={project}
      compact={sideways}
      strip={strip}
      missing={lostIds}
      onMissing={() => setSkipped(null)}
      bottomInset={bottomInset}
      onScrubbing={(on) => {
        useEngine.setState({ scrubbing: on });
        if (on) pauseToMove();
      }}
      onSeek={seek}
    />
  );
  const timeline = timelineIn(!liquidGlass || stage ? 0 : !sideways ? covered || dockBottom + DOCK : item || picking ? dockBottom + DOCK : 0);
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
    <>
    <View style={styles.aiHeader}>
      <Pressable {...renaming} style={styles.aiTitleGroup}>
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.aiTitle, lock && styles.dimmed]}>
          {project.name}
        </Text>
        {metaRow}
      </Pressable>
      {exportButton}
    </View>
    {hasTeams && !step && (
      <View style={styles.sideSwitcher}>
        <VideoSwitcher project={project} />
      </View>
    )}
    </>
  );
  const pagedEditor = () => {
    if (!places) return null;
    const over = video && (
      <View pointerEvents="none" style={[styles.card, { top: video.top, left: video.left, width: video.width, height: video.height }]}>
        <Preview style={StyleSheet.absoluteFill} />
        <SafeZone project={project} />
        <View style={styles.cardRim} />
      </View>
    );
    return (
      <PagedEditor
        project={project}
        places={places}
        panel={opened ?? stands}
        marked={opened ?? stands}
        item={item}
        picking={picking}
        silent={saysSilent ? silentSong : null}
        onFull={() => setFullScreen(true)}
        video={
          <View style={styles.under} onLayout={(e) => setBox(e.nativeEvent.layout)}>
            {over}
            {layers}
            {missingFrame || emptyFrame || shotToFill}
            {video && !empty && places.buttons?.kind === 'beside' && (
              <PreviewButtons project={project} video={video} size={34} panel={!!opened || saysSilent} onFull={() => setFullScreen(true)} />
            )}
          </View>
        }
        title={
          <>
            <Pressable {...renaming} style={styles.pagedName}>
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.pagedTitle, lock && styles.dimmed]}>
                {project.name}
              </Text>
              {picking ? <PickedCount project={project} /> : result ? <Text style={styles.metaText}>{result}</Text> : metaRow}
            </Pressable>
            {hasTeams && !step && <VideoSwitcher project={project} />}
          </>
        }
        transport={
          lock && panel !== 'ai' ? (
            <RunPill label={snapshot.openRunLabel ?? ''} />
          ) : faces && panel !== 'ai' ? (
            <View style={styles.pagedFaces}>
              <FacesBar />
            </View>
          ) : (
            <View style={styles.pagedPlayback}>{playback(44)}</View>
          )
        }
        timeline={timelineIn}
        back={<RailButton Icon={ChevronLeft} label="Back to projects" onPress={leave} />}
        exportButton={<RailButton kind="main" Icon={ArrowUpFromLine} label="Export" reason={exportOff} onPress={askExport} />}
        bar={{ back, exportButton }}
      />
    );
  };
  const lostNotice = !!missing && missing.path !== skipped && !exports && !fullScreen && !versions;
  const covering = fullScreen || !!versions || exports || !!made || lostNotice;
  return (
    <View style={styles.screen}>
      <Stack.Screen options={{ orientation: running && step !== 'whole' && !roomy ? 'portrait' : 'default' }} />
      <IntroWork project={project} step={step} />
      <View
        style={styles.under}
        accessibilityElementsHidden={covering}
        importantForAccessibility={covering ? 'no-hide-descendants' : 'auto'}>
        {paged ? (
          pagedEditor()
        ) : sideways ? (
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
              <RailScroll tools={DOCK_TOOLS.filter((t) => !t.hidden)}>
                {({ id, label, Icon, open }, height) => {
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
                      style={[styles.railTool, { height }, on && styles.railToolOn]}>
                      <Icon size={19} color={on ? color.accent : color.fg} />
                      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.railLabel, on && { color: color.accent }]}>
                        {label}
                      </Text>
                    </Pressable>
                  );
                }}
              </RailScroll>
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
                    {missingFrame || emptyFrame || shotToFill}
                    {video && !empty && <PreviewButtons project={project} video={video} height={box.height + styles.sidePreview.gap} panel={false} />}
                  </View>
                  {snapshot.openRunLabel ? (
                    <RunPill label={snapshot.openRunLabel} />
                  ) : faces ? (
                    <FacesBar />
                  ) : (
                    <View style={styles.sidePlayback}>
                      <GoToEnds disabled={empty}>
                        <Text numberOfLines={1} adjustsFontSizeToFit maxFontSizeMultiplier={FIXED_TEXT} style={styles.sideTime}>
                          <Timecode />
                          {!tight && ` / ${time(durationUs)}`}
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
            <View pointerEvents="none" style={[styles.ambient, { height: headHeight }]}>
              {landed && (
                <Fade on={travels} style={StyleSheet.absoluteFill}>
                  <Preview ambient style={StyleSheet.absoluteFill} />
                </Fade>
              )}
              <View style={styles.ambientFade} />
            </View>
            <View pointerEvents="box-none" style={[inIntro && styles.overLanes, { height: headHeight }]}>
              <View style={{ height: insets.top }} />
              <View style={styles.topBar}>
                {back}
                <Pressable {...renaming} style={styles.titleGroup}>
                  <View style={styles.titleRow}>
                    {switches && compactPreview && <VideoMark project={project} />}
                    <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.projectTitle, lock && styles.dimmed]}>
                      {project.name}
                    </Text>
                  </View>
                  {metaRow}
                </Pressable>
                {stage ? skipButton : step ? <Arrive>{exportButton}</Arrive> : exportButton}
              </View>
              {switches && !compactPreview && (
                <View style={styles.switcher}>
                  <VideoSwitcher project={project} />
                </View>
              )}
              {opening && inIntro && <Veil lifts={calm} style={[styles.veil, { height: window.height }]} />}
              <Slide
                base={home}
                rect={calm ? stage?.video : start}
                radius={10}
                style={[styles.videoWrap, compactPreview && styles.videoWrapCompact, wide && (!panel || panel === 'ai') && styles.videoWide]}
                onLayout={(e) => setBox(e.nativeEvent.layout)}>
                {(radius) => (
                  <>
                    {video && (
                      <Animated.View
                        pointerEvents="none"
                        style={[
                          styles.card,
                          { top: video.top, left: video.left, width: video.width, height: video.height, borderRadius: radius },
                        ]}>
                        <Preview style={StyleSheet.absoluteFill} />
                        {opening && <Poster picture={opening.picture} landed={landed} />}
                        <SafeZone project={project} />
                        <Animated.View style={[styles.cardRim, { borderRadius: radius }]} />
                      </Animated.View>
                    )}
                    {!stage && layers}
                    {stage && step === 'captions' && video && (
                      <View pointerEvents="none" style={[styles.over, video]}>
                        <CaptionOnVideo project={project} video={video} coming={coming === 'coming'} />
                      </View>
                    )}
                    {missingFrame || emptyFrame || shotToFill}
                    {video && !empty && !stage && (
                      <Buttons after={step ? AFTER_MOVE_MS : null}>
                        <PreviewButtons
                          project={project}
                          video={video}
                          margin={wide ? styles.videoWide.marginHorizontal : 0}
                          panel={!!panel}
                          onFull={() => setFullScreen(true)}
                        />
                      </Buttons>
                    )}
                  </>
                )}
              </Slide>
              {stage?.side && (
                <View style={[styles.beside, { top: stage.video.top, left: stage.video.left + stage.video.width + 16 }]}>
                  <NextMove side {...headline} after={titleAfter} />
                  <Arrive after={AFTER_MOVE_MS} style={styles.besidePlay}>
                    {playButton(48)}
                    <GlassButton
                      Icon={Undo2}
                      label="Undo"
                      iconSize={20}
                      disabled={!snapshot.canUndo}
                      reason={lock}
                      onPress={history('Undid', undo)}
                    />
                  </Arrive>
                </View>
              )}
              {lock && panel !== 'ai' && !stage ? (
                <RunPill label={snapshot.openRunLabel ?? ''} />
              ) : faces && panel !== 'ai' ? (
                <FacesBar />
              ) : cramped ? null : (
                <Shift pointerEvents="box-none" by={stage && !stage.side ? stage.play - playTop : 0}>
                  <Reveal
                    shown={calm && !stage?.side}
                    style={[styles.playbackRow, compactPreview && styles.playbackRowCompact]}>
                    {playback(48)}
                  </Reveal>
                </Shift>
              )}
              {stage && landed && !stage.side && (
                <View style={[styles.words, { top: stage.play + 48 }]}>
                  {step === 'working' && handed ? <Steps handed={handed} left={left.map((g) => g.key)} /> : <NextMove {...headline} after={titleAfter} />}
                </View>
              )}
              {stage?.side && step === 'captions' && comingRow && (
                <View style={[styles.coming, { top: stage.head - 76 }]}>
                  <ComingRow {...comingRow} />
                </View>
              )}
              {(result !== '' || inIntro) && (
                <Arrive key={result === '' ? 'room' : 'result'} after={step ? AFTER_MOVE_MS * 1.5 : 0} pointerEvents="none" style={styles.result}>
                  <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.resultText}>
                    {result}
                  </Text>
                </Arrive>
              )}
            </View>
            {!full && !typing && (
              // Without a key React Native keeps the height the intro gave it once the timeline fills what is left.
              <Shift key={inIntro ? 'intro' : 'editor'} by={stage ? stage.head - plainHead : 0} style={inIntro ? { height: plainLanes } : styles.under}>
                {inIntro && <View pointerEvents="none" style={[styles.ground, { height: window.height }]} />}
                {inIntro && <View pointerEvents="none" style={styles.groundFade} />}
                {stage?.listed ? (
                  <View style={[styles.lines, { height: window.height - stage.head, paddingBottom: stage.foot + INTRO_DOCK + 16 + BUTTON }]}>
                    <VoiceLines project={project} ghosts={view?.ghosts ?? []} kept={marks} width={window.width - 32} cutting={held === 'rest'} />
                  </View>
                ) : (
                  <Fade key={landed ? 'lanes' : 'empty'} on={inIntro} style={inIntro ? { height: stage ? lanesOf(stage.main) : plainLanes } : styles.under}>
                    {landed && timeline}
                  </Fade>
                )}
              </Shift>
            )}
            {liquidGlass && <View style={[styles.underDock, { height: dockBottom }]} />}
            <VoiceoverGuard />
            {stage && step ? (
              landed && <IntroBottom project={project} step={step} stage={stage} width={window.width} byAi={byAi} waiting={waiting} />
            ) : (
              bottom
            )}
            {toast && !paged && (
              <SkippedToast kept={(view?.shorterUs ?? 0) > 0} bottom={(liquidGlass ? dockBottom : insets.bottom) + DOCK + 12} />
            )}
          </>
        )}
        {paged && toast && (
          <View pointerEvents="box-none" style={[styles.pagedToast, sides]}>
            <SkippedToast kept={(view?.shorterUs ?? 0) > 0} bottom={places?.dock ? window.height - places.dock.top + 12 : insets.bottom + 8} />
          </View>
        )}
      </View>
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
      <ElsewhereNotice onLeave={leave} />
      {missing && lostNotice && !snapshot.elsewhere && (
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

/** The preview's buttons, which come after the video when the intro ends and are just there otherwise. */
function Buttons({ after, children }: { after: number | null; children: ReactNode }) {
  if (after === null) return children;
  return (
    <Arrive after={after} pointerEvents="box-none" style={StyleSheet.absoluteFill}>
      {children}
    </Arrive>
  );
}

/** How many clips are picked and how long they are, in place of the project's length, with the way out. */
function PickedCount({ project }: { project: Project }) {
  const picked = useEditor((s) => s.picked);
  const items = itemsOf(project, picked ?? []);
  const length = items.reduce((sum, { clip }) => sum + clip.durationUs, 0);
  return (
    <>
      <Text accessibilityLiveRegion="polite" numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.metaText}>
        {items.length === 0 ? 'Tap clips to select them' : `${items.length} ${items.length === 1 ? 'clip' : 'clips'} · ${time(length)}`}
      </Text>
      <Pressable accessibilityRole="button" accessibilityLabel="Stop selecting clips" hitSlop={12} onPress={() => select(null)}>
        <X size={15} color={color.muted} />
      </Pressable>
    </>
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
      onPress={() => goTo(atStart ? 'end' : 'start')}
      style={styles.goTo}>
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
  const silent = useSilentSong(item?.clip);
  if ((item || picking) && panel !== 'ai') {
    return (
      <View
        onLayout={coverBottom(liquidGlass ? dockBottom : 0)}
        style={liquidGlass ? [styles.floatingPanel, { bottom: dockBottom }] : { paddingBottom: safeBottom, backgroundColor: color.panel }}>
        {!sideways && <OpenTool project={project} panel={panel} item={item} picking={picking} />}
        {silent && !panel && !picking && <SilentSong song={silent} />}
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
        <DockScroll at={dockAt} tools={DOCK_TOOLS.filter((t) => !t.hidden)}>
          {({ id, label, Icon, open, always }, width) => {
            const off = locked && !always;
            return (
              <Pressable
                key={id}
                accessibilityRole="button"
                accessibilityState={{ disabled: off }}
                accessibilityHint={off ? AI_EDITING : undefined}
                onPress={() => (off ? sayWhy(AI_EDITING) : open ? open() : openPanel(id))}
                style={[styles.tool, { width }, off && styles.locked]}>
                <Icon size={22} color={color.fg} />
                <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.toolLabel}>
                  {label}
                </Text>
              </Pressable>
            );
          }}
        </DockScroll>
      </Bar>
    </View>
  );
}

/** The dock's tools in a row that always rests on whole ones and says when more follow. It is where it was left when it
 * comes back after a clip's toolbar. */
function DockScroll({
  at,
  tools,
  children,
}: {
  at: RefObject<number>;
  tools: DockTool[];
  children: (tool: DockTool, width: number) => ReactNode;
}) {
  const [from] = useState(at.current);
  const scroll = useRef<ScrollViewInstance>(null);
  const touched = useRef(false);
  const { fontScale } = useRoom();
  const all = useEditorWidth() - (liquidGlass ? 24 : 0) - 2 * DOCK_EDGE;
  const least = DOCK_TOOL * Math.min(Math.max(fontScale, 1), FIXED_TEXT);
  const fit = tools.length * least <= all;
  const room = fit ? all : all - MORE;
  const width = room / (fit ? tools.length : Math.floor(room / least));
  /** The system drops a place the row is given before both it and its tools are laid out. */
  const restore = () => {
    if (from > 0) requestAnimationFrame(() => !touched.current && scroll.current?.scrollTo({ x: from, animated: false }));
  };
  const more = useMore(from + room < tools.length * width - 4);
  return (
    <View style={styles.dock}>
      <ScrollView
        ref={scroll}
        horizontal
        showsHorizontalScrollIndicator={false}
        contentOffset={{ x: from, y: 0 }}
        onLayout={restore}
        onContentSizeChange={restore}
        onScrollBeginDrag={() => (touched.current = true)}
        scrollEventThrottle={16}
        snapToInterval={width}
        decelerationRate="fast"
        onScroll={(e) => {
          if (touched.current) at.current = e.nativeEvent.contentOffset.x;
          more.onScroll(e);
        }}
        contentContainerStyle={styles.dockItems}>
        {tools.map((tool) => children(tool, width))}
      </ScrollView>
      <More shown={!fit} on={more.on} />
    </View>
  );
}

/** The dock's tools in a column with the phone held sideways, which rests on whole ones and says when more follow. */
function RailScroll({ tools, children }: { tools: DockTool[]; children: (tool: DockTool, height: number) => ReactNode }) {
  const { fontScale } = useRoom();
  const [all, setAll] = useState(0);
  const [more, setMore] = useState(true);
  const least = RAIL_TOOL * Math.min(Math.max(fontScale, 1), FIXED_TEXT);
  const fit = tools.length * least <= all;
  const room = fit ? all : all - MORE;
  const height = fit ? least : room / Math.max(1, Math.floor(room / least));
  return (
    <View style={styles.railScroll} onLayout={(e) => setAll(e.nativeEvent.layout.height)}>
      {all > 0 && (
        <ScrollView
          showsVerticalScrollIndicator={false}
          scrollEventThrottle={64}
          snapToInterval={height}
          decelerationRate="fast"
          onScroll={({ nativeEvent: { contentOffset, contentSize, layoutMeasurement } }) =>
            setMore(contentOffset.y + layoutMeasurement.height < contentSize.height - 4)
          }>
          {tools.map((tool) => children(tool, height))}
        </ScrollView>
      )}
      {!fit && (
        <View pointerEvents="none" style={styles.railMore}>
          {more && <ChevronDown size={14} color={color.muted} />}
        </View>
      )}
    </View>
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

/** The narrowest preview held sideways whose row has room for the video's length too. */
const TIGHT = 410;
/** The narrowest row with Play, the time and Undo in their full size. */
const PLAY_ROW = 310;
const DOCK_EDGE = 6;
/** The least width of a dock's tool, whose longest label then fits whole. */
const DOCK_TOOL = 56;
/** The least height of a tool with the phone held sideways. */
const RAIL_TOOL = 50;

const BAR_TINT = '#1e1e22b3';
const BAR_SHADOW = '0px 10px 28px #000000a0';
const TOOLBAR_TINT = '#222226d9';

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  under: { flex: 1 },
  skip: { height: 44, paddingHorizontal: 14, justifyContent: 'center' },
  skipLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  words: { position: 'absolute', left: 16, right: 16 },
  beside: { position: 'absolute', right: 16, height: 192, justifyContent: 'space-between' },
  besidePlay: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  coming: { position: 'absolute', left: 16, right: 16 },
  lines: { position: 'absolute', top: 0, left: 0, right: 0 },
  ground: {
    position: 'absolute',
    top: 0,
    left: 0,
    right: 0,
    backgroundColor: color.well,
    borderTopWidth: 1,
    borderTopColor: color.hairline,
  },
  groundFade: {
    position: 'absolute',
    top: -160,
    left: 0,
    right: 0,
    height: 160,
    backgroundImage: `linear-gradient(to bottom, ${color.bg}00 0%, ${color.bg} 100%)`,
  },
  result: { height: 26 },
  resultText: { lineHeight: 18, textAlign: 'center', color: color.muted, fontFamily: font.medium, fontSize: 14, fontVariant: ['tabular-nums'] },
  overLanes: { zIndex: 1 },
  ambient: { position: 'absolute', top: 0, left: 0, right: 0, overflow: 'hidden' },
  veil: { position: 'absolute', top: 0, left: 0, right: 0, backgroundColor: color.bg },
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
  railScroll: { flex: 1 },
  railTool: { width: 62, borderRadius: 10, alignItems: 'center', justifyContent: 'center', gap: 3 },
  railMore: { height: MORE, alignItems: 'center', justifyContent: 'center' },
  railToolOn: { backgroundColor: color.accentTint },
  railLabel: { color: color.muted, fontFamily: font.medium, fontSize: 10 },
  middle: { flex: 1 },
  sidePreview: { flex: 1, backgroundColor: '#000', gap: 8 },
  sideVideo: { flex: 1 },
  sidePlayback: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: 14, paddingBottom: 8 },
  goTo: { flexShrink: 1 },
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
  titleRow: { maxWidth: '100%', flexDirection: 'row', alignItems: 'center', gap: 6 },
  switcher: { height: 32, alignItems: 'center', justifyContent: 'flex-end' },
  sideSwitcher: { alignItems: 'flex-start', paddingHorizontal: 14, paddingBottom: 10 },
  projectTitle: { flexShrink: 1, color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  meta: { flexDirection: 'row', alignItems: 'center', gap: 5 },
  metaText: { flexShrink: 1, color: color.muted, fontFamily: font.medium, fontSize: 12 },
  metaLive: { color: color.accent, fontFamily: font.semibold, fontSize: 12 },
  saveState: { flexShrink: 0 },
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
  pagedName: { flexShrink: 1, height: 30, flexDirection: 'row', alignItems: 'center', gap: 8 },
  pagedTitle: { flexShrink: 1, color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  pagedPlayback: { height: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  pagedFaces: { marginHorizontal: -AROUND_PANEL / 2 },
  pagedToast: { position: 'absolute', top: 0, bottom: 0 },
  pill: { height: 36, paddingHorizontal: 12, gap: 4, flexDirection: 'row', alignItems: 'center' },
  pillNarrow: { paddingHorizontal: 8 },
  undoPill: { paddingHorizontal: 14, gap: 18 },
  undoPillNarrow: { paddingHorizontal: 11, gap: 14 },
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
  frameStepTight: { width: 36 },
  frameStepNarrow: { width: 30 },
  play: { backgroundColor: '#ffffff', alignItems: 'center', justifyContent: 'center', boxShadow: '0px 4px 14px #00000080' },
  playGlyph: { marginLeft: 2 },
  floatingPanel: { position: 'absolute', left: 12, right: 12, gap: 8 },
  solidDock: { backgroundColor: color.panel, borderTopWidth: 1, borderTopColor: color.hairline },
  dock: { height: 62, paddingHorizontal: DOCK_EDGE, flexDirection: 'row', alignItems: 'center' },
  dockItems: { alignItems: 'center' },
  tool: { height: 50, alignItems: 'center', justifyContent: 'center', gap: 4 },
  toolLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  locked: { opacity: 0.35 },
  underDock: { position: 'absolute', left: 0, right: 0, bottom: 0, backgroundColor: color.well },
  missing: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center', gap: 10, padding: 24 },
  missingLabel: { color: color.fg, fontFamily: font.medium, fontSize: 14, textAlign: 'center' },
  missingButton: { height: 36, paddingHorizontal: 16, borderRadius: 18, backgroundColor: color.accentStrong, justifyContent: 'center' },
  missingButtonLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 13 },
});
