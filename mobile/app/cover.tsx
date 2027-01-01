import { useRouter } from 'expo-router';
import { ArrowUpFromLine, ChevronLeft, Film, ImagePlus, Redo2, Type, Undo2, UserRound, type LucideIcon } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { AccessibilityInfo, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { COVER_FORMATS, otherFormat, thumbnailOf } from '../../src/lib/coverParts';
import type { ThumbnailFormat } from '../../src/lib/types';
import { Dimmed } from '../src/editor/controls';
import { BehindTool } from '../src/editor/cover/Behind';
import { askExport, closeExport, stopExport, useExport } from '../src/editor/cover/exporting';
import { FrameTool, useStrip } from '../src/editor/cover/Frame';
import { ImageTool } from '../src/editor/cover/Images';
import { useCutOut, useDrawnCover } from '../src/editor/cover/picture';
import { CoverStage, StatusChip } from '../src/editor/cover/Stage';
import { openCover, openTool, showFormat, useCover, useShownCover, type Tool } from '../src/editor/cover/state';
import { TextTool, keepTyped } from '../src/editor/cover/Text';
import { ExportDone } from '../src/editor/ExportDone';
import { RunPill } from '../src/editor/panels/Ai';
import { PanelTabs } from '../src/editor/parts';
import { projectDuration, useLock } from '../src/editor/state';
import { call, latestJob, message, redo, sessionEpoch, undo, useEngine, type Step } from '../src/engine';
import { Glass } from '../src/Glass';
import { hasRail, leftPageOf, rightPage, useRoom, useWhole } from '../src/layout';
import { say } from '../src/Messages';
import { RailCapsule, ToolFace } from '../src/Rail';
import { EdgeButtons, Screen } from '../src/Screen';
import { FIXED_TEXT, color, font } from '../src/theme';
import type { Job, Project } from '../src/types';
import { GlassButton, megabytes } from '../src/ui';

const TOOLS: { id: Tool; label: string; Icon: LucideIcon }[] = [
  { id: 'frame', label: 'Frame', Icon: Film },
  { id: 'text', label: 'Text', Icon: Type },
  { id: 'image', label: 'Image', Icon: ImagePlus },
  { id: 'behind', label: 'Background', Icon: UserRound },
];

/** The cover editor: every change goes into the project at once, in either format. */
export default function Cover() {
  const router = useRouter();
  const project = useEngine((s) => s.snapshot?.project ?? null);
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const [opened] = useState(() => {
    openCover();
    return sessionEpoch();
  });
  const gone = !project || epoch !== opened || projectDuration(project) === 0;
  useEffect(() => {
    call('pause').catch(() => {});
    return closeExport;
  }, []);
  useEffect(() => {
    if (gone) router.back();
  }, [gone, router]);
  return gone ? <View style={styles.screen} /> : <Editor project={project} onBack={() => router.back()} />;
}

function Editor({ project, onBack }: { project: Project; onBack: () => void }) {
  const tool = useCover((s) => s.tool);
  const { cover } = useShownCover(project);
  const done = useExport((s) => s.done);
  return (
    <View style={styles.screen}>
      <View style={styles.screen} accessibilityElementsHidden={!!done} importantForAccessibility={done ? 'no-hide-descendants' : 'auto'}>
        <Screen
          uses="pages"
          low={
            <RailCapsule>
              <View accessibilityRole="tablist">
                {TOOLS.map(({ id, label, Icon }) => (
                  <ToolFace key={id} role="tab" Icon={Icon} label={label} open={id === tool} onPress={() => openTool(id, cover)} />
                ))}
              </View>
            </RailCapsule>
          }>
          <Parts project={project} onBack={onBack} />
        </Screen>
      </View>
      {done && (
        <ExportDone
          key={done.path}
          result={done}
          title={project.name}
          cover={null}
          back="Back to the cover"
          onBack={closeExport}
          onKeepEditing={closeExport}
        />
      )}
    </View>
  );
}

/** The width of the tools beside the cover on one page lying down. */
const SIDE = 340;

function Parts({ project, onBack }: { project: Project; onBack: () => void }) {
  const insets = useSafeAreaInsets();
  const room = useRoom();
  const whole = useWhole();
  const { layout } = whole;
  const page = leftPageOf(whole);
  const lock = useLock();
  const run = useEngine((s) => s.snapshot?.openRunLabel);
  const format = useCover((s) => s.format);
  const tool = useCover((s) => s.tool);
  const { cover, made } = useShownCover(project);
  const [cuts, setCuts] = useState(0);
  const { drawn, error, key } = useDrawnCover(cover, cuts);
  const cutting = useCutOut(drawn, () => setCuts((n) => n + 1));
  const thumbs = useStrip(project);
  const beside = page ?? (layout === 'sideways' ? { left: 0, top: 0, width: room.width - SIDE, height: room.height } : null);
  return (
    <View
      style={[
        styles.screen,
        page && rightPage(whole),
        beside && !page && { paddingLeft: beside.width },
      ]}>
      <View style={[styles.top, { paddingTop: insets.top }, hasRail(layout) && styles.topAlone, page && styles.topBeside]}>
        <EdgeButtons>
          <GlassButton Icon={ChevronLeft} label="Back to the editor" onPress={onBack} />
        </EdgeButtons>
        <PanelTabs
          tabs={COVER_FORMATS.map((f) => ({ id: f.id, label: f.id === 'cover_9x16' ? f.short : 'YouTube' }))}
          value={format}
          onChange={showFormat}
          label="Cover format"
          style={styles.formats}
        />
        <History lock={lock} />
        <EdgeButtons order={1}>
          <GlassButton
            Icon={ArrowUpFromLine}
            iconSize={20}
            label={format === 'cover_9x16' ? 'Export the cover' : 'Export the YouTube thumbnail'}
            reason={lock}
            onPress={() => keepTyped().then(askExport)}
          />
        </EdgeButtons>
      </View>
      <View style={[styles.middle, beside && [styles.middleBeside, beside], layout === 'stacked' && styles.middleOver]}>
        <CoverStage cover={cover} drawn={drawn} current={key} error={error} />
        <View pointerEvents="box-none" style={styles.status}>
          <Status cutting={cutting} />
        </View>
      </View>
      {run && <RunPill label={run} />}
      <View
        style={[
          styles.panel,
          hasRail(layout) && { paddingBottom: Math.max(insets.bottom, 8) },
          beside && styles.panelBeside,
          page && styles.panelPage,
          layout === 'stacked' && { height: whole.height / 2 - 20 - 54 - Math.max(insets.bottom, 8) },
        ]}>
        <Dimmed why={lock}>
          {tool === 'frame' && <FrameTool project={project} cover={cover} made={made} thumbs={thumbs} />}
          {tool === 'text' && <TextTool project={project} cover={cover} hidden={drawn?.format === format ? drawn.hidden : []} />}
          {tool === 'image' && <ImageTool project={project} cover={cover} />}
          {tool === 'behind' && <BehindTool cover={cover} />}
        </Dimmed>
      </View>
      {!hasRail(layout) && (
        <View accessibilityRole="tablist" style={[styles.toolbar, { paddingBottom: Math.max(insets.bottom, 8) }]}>
          {TOOLS.map(({ id, label, Icon }) => {
            const on = id === tool;
            return (
              <Pressable
                key={id}
                accessibilityRole="tab"
                accessibilityState={{ selected: on }}
                onPress={() => openTool(id, cover)}
                style={styles.tool}>
                <Icon size={22} color={on ? color.accent : color.fg} />
                <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.toolLabel, on && styles.toolLabelOn]}>
                  {label}
                </Text>
              </Pressable>
            );
          })}
        </View>
      )}
    </View>
  );
}

const percent = (job: Job) => (job.progress ? ` ${Math.round(job.progress * 100)}%` : '…');

/** What the cover waits for: its export, the person being cut out of it, or their models. */
function Status({ cutting }: { cutting: ReturnType<typeof useCutOut> }) {
  const exporting = useExport((s) => s.busy);
  const exportJob = useEngine(latestJob('cover-export'));
  const maskJob = useEngine(latestJob('cover-mask'));
  const download = useEngine(latestJob('vision-models'));
  if (exporting) {
    const job = exportJob && !exportJob.done ? exportJob : null;
    return <StatusChip text={`${job?.phase || 'Exporting'}${job ? percent(job) : '…'}`} action="Stop" onAction={stopExport} />;
  }
  if (!cutting.missing) return null;
  const job = [maskJob, download].find((j) => j && !j.done);
  if (job)
    return (
      <StatusChip
        text={`${job.phase || 'Finding the person'}${percent(job)}`}
        action="Stop"
        onAction={() => call('cancel', { id: job.id }).catch(() => {})}
      />
    );
  if (cutting.failed) return <StatusChip failed text={cutting.failed} action="Try again" onAction={cutting.cutOut} />;
  if (cutting.lacks > 0)
    return (
      <StatusChip
        text="Cutting out the person needs the person model"
        action={`Download ${megabytes(cutting.lacks)}`}
        onAction={cutting.cutOut}
      />
    );
  return <StatusChip text="The person is not cut out yet" action="Cut out" onAction={cutting.cutOut} />;
}

/** Undo and Redo of the project. A step that changed nothing on the cover on screen is named, as nothing there shows it. */
function History({ lock }: { lock: string | null }) {
  const canUndo = useEngine((s) => !!s.snapshot?.canUndo);
  const canRedo = useEngine((s) => !!s.snapshot?.canRedo);
  /** The project's cover of `format`, not the one only offered in its place, which follows the other one, and that other one. */
  const covers = (format: ThumbnailFormat) => {
    const project = useEngine.getState().snapshot?.project;
    return [format, otherFormat(format)].map((f) => JSON.stringify(thumbnailOf(project, f)));
  };
  const step = (verb: string, what: () => Promise<Step | null>) => async () => {
    if (lock) return useEngine.setState({ error: lock });
    try {
      await keepTyped();
      const { format } = useCover.getState();
      const [shown, hidden] = covers(format);
      const done = await what();
      if (!done) return;
      const [shownNow, hiddenNow] = covers(format);
      const unseen = shownNow === shown;
      const other = format === 'cover_9x16' ? 'the YouTube thumbnail' : 'the 9:16 cover';
      const text = `${verb} ${done.ai ? 'AI run' : unseen && hiddenNow !== hidden ? `a change to ${other}` : done.label}`;
      if (unseen) say(text);
      else AccessibilityInfo.announceForAccessibility(text);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    }
  };
  const button = (label: string, Icon: LucideIcon, can: boolean, onPress: () => void) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={lock ?? undefined}
      accessibilityState={{ disabled: !can || !!lock }}
      disabled={!can && !lock}
      hitSlop={{ top: 4, bottom: 4 }}
      onPress={onPress}
      style={styles.step}>
      <Icon size={18} color={can ? color.fg : color.subtle} />
    </Pressable>
  );
  return (
    <Glass radius={18} style={lock ? styles.off : undefined}>
      <View style={styles.history}>
        {button('Undo', Undo2, canUndo, step('Undid', undo))}
        {button('Redo', Redo2, canRedo, step('Redid', redo))}
      </View>
    </Glass>
  );
}

/** The height of most tools, so the cover above them seldom changes its size between them. */
const PANEL = 206;

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  top: { flexDirection: 'row', alignItems: 'center', gap: 8, paddingHorizontal: 16, paddingBottom: 8 },
  topAlone: { paddingTop: 8 },
  topBeside: { paddingHorizontal: 0 },
  middleBeside: { position: 'absolute', flex: 0 },
  middleOver: { marginBottom: 40 },
  panelBeside: { flex: 1, backgroundColor: 'transparent', borderTopWidth: 0 },
  panelPage: { paddingHorizontal: 0 },
  formats: { flex: 1 },
  history: { height: 36, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 2 },
  step: { width: 40, height: 36, alignItems: 'center', justifyContent: 'center' },
  off: { opacity: 0.4 },
  middle: { flex: 1 },
  status: { position: 'absolute', top: 8, left: 0, right: 0, alignItems: 'center' },
  panel: {
    minHeight: PANEL,
    backgroundColor: color.panel,
    borderTopWidth: 1,
    borderTopColor: color.rim,
    paddingTop: 12,
    paddingBottom: 8,
    paddingHorizontal: 16,
    gap: 10,
  },
  toolbar: { flexDirection: 'row', justifyContent: 'space-around', backgroundColor: color.panel, paddingTop: 4, paddingHorizontal: 8 },
  tool: { width: 80, minHeight: 50, alignItems: 'center', justifyContent: 'center', gap: 4 },
  toolLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  toolLabelOn: { color: color.accent, fontFamily: font.semibold },
});
