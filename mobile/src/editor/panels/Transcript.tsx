import {
  ChevronDown,
  ChevronUp,
  CircleCheck,
  Clapperboard,
  Ellipsis,
  Gauge,
  Highlighter,
  PenLine,
  RotateCcw,
  Scissors,
  TextSelect,
} from 'lucide-react-native';
import { router } from 'expo-router';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { ActivityIndicator, Pressable, Share, StyleSheet, Text, View } from 'react-native';

import { captionWordsIn, keyWordEdits } from '../../../../src/lib/keywords';
import { ELEVENLABS } from '../../../../src/lib/onlineWords';
import { isCaptionTrack } from '../../../../src/lib/project';
import { offersReels } from '../../../../src/lib/reelRules';
import { formatDuration, lastFrame, nearestFrame } from '../../../../src/lib/time';
import {
  CUT_KINDS,
  CUT_LEVEL_NAMES,
  MIN_CHAPTERS_VIDEO_US,
  PAUSE_SPEEDS,
  count,
  cutCount,
  cutsText,
  distinctCuts,
  languageName,
  missingClips,
  nameToSave,
  noPauses,
  removablePauses,
  sameShape,
  sentenceAt,
  speechBlocker,
  tokenCounts,
  tokenize,
  type Token,
  taggedLanguage,
} from '../../../../src/lib/transcript';
import type { TranscriptCutView, UnavailableKind, UnavailableTranscript } from '../../../../src/lib/types';
import { promptText, showActionSheet } from '../../ActionSheet';
import { useSpeechDownload } from '../../components/SpeechDownload';
import { OnlineOffer, OnlinePrice, SpeechFailure } from '../../components/OnlineSpeech';
import { SpeechProgress, WaitingForModel } from '../../components/SpeechRun';
import { call, result, edit, message, seek, sessionEpoch, useEngine } from '../../engine';
import { fileName, saveText } from '../../files';
import { say, sayWhy } from '../../Messages';
import { choiceLabel, chooseLanguage, noMemory, useModels } from '../../models';
import { loadNames, saveName, useNames } from '../../names';
import { useOnlineLook } from '../../onlineSpeech';
import { chooseOpen } from '../../reels';
import { setSettings, useSettings } from '../../settings';
import { askAgain, openModels, speechMessage, startSpeech, useSpeechFailure, useWaitingSpeech } from '../../speech';
import { color, font, time } from '../../theme';
import {
  chooseTake,
  correctWord,
  cutPauses,
  cutWords,
  removePauses,
  removeRetakes,
  setCutLevel,
  useCutLevel,
  useTranscript,
} from '../../transcript';
import type { Clip, Project, TranscriptView } from '../../types';
import { Button } from '../../ui';
import { Action, Actions, ChipRow, LockNote, Note, Option, PanelHead, PanelTabs } from '../parts';
import { findLost, lostKind } from '../missing';
import { editNext } from '../styles';
import { mainClips, projectDuration, useEditor, useLock, usePanelSlot, type TranscriptTab } from '../state';
import { BrollTab, hasRecordings } from './Broll';
import { ChaptersTab } from './Chapters';
import { SelectionBar } from './Edit';
import { Slider } from './Slider';
import { Words } from './Words';

const TABS: { id: TranscriptTab; label: string }[] = [
  { id: 'words', label: 'Words' },
  { id: 'chapters', label: 'Chapters' },
  { id: 'broll', label: 'B-roll' },
];

const LEVELS = CUT_LEVEL_NAMES.map((label, i) => ({ id: i + 1, label }));
const SPEEDS = [{ id: 0, label: 'Cut' }, ...PAUSE_SPEEDS.map((speed) => ({ id: speed, label: `${speed}x` }))];

const isImage = (project: Project, clip: Clip) => {
  const content = clip.content;
  return content.type === 'media' && project.assets.find((a) => a.id === content.assetId)?.kind === 'image';
};

/** Why nothing can be cut while the words of a file do not show. */
const UNAVAILABLE: Record<UnavailableKind, string> = {
  missing: 'Find the missing file first.',
  unreadable: "A file's words can't be read, see why above.",
  changed: 'Transcribe the remaining clips first.',
};

const COUNTING = 'Wait until the cuts are counted.';

/** Cutting by words: the timeline's speech as text, its chapters, and recordings to show over what is said. In a slot the
 * strip of the video stands elsewhere. */
export function TranscriptTool({ project }: { project: Project }) {
  const tab = useEditor((s) => s.transcriptTab);
  const offered: Record<TranscriptTab, boolean> = {
    words: true,
    chapters: projectDuration(project) >= MIN_CHAPTERS_VIDEO_US || !!project.chapters?.length,
    broll: hasRecordings(project),
  };
  const tabs = TABS.filter(({ id }) => offered[id]);
  const shown = offered[tab] ? tab : 'words';
  const { view, error, stale } = useTranscript();
  const words = view?.words.length ?? 0;
  const slot = usePanelSlot();
  return (
    <View style={slot ? styles.slot : styles.screen}>
      {!slot && <Strip project={project} />}
      <View style={styles.sheet}>
        <PanelHead
          title="Transcript"
          detail={count(words, 'word') ?? undefined}
          right={
            <>
              {offersReels(project) && (
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel="Reels from this video"
                  hitSlop={7}
                  onPress={openReels}
                  style={styles.reels}>
                  <Clapperboard size={14} color={color.accent} />
                  <Text style={styles.reelsLabel}>Reels</Text>
                </Pressable>
              )}
              {words > 0 && <More project={project} />}
            </>
          }
        />
        {tabs.length > 1 && (
          <PanelTabs tabs={tabs} value={shown} onChange={(id) => useEditor.setState({ transcriptTab: id })} label="Transcript" />
        )}
        {shown === 'chapters' && <ChaptersTab project={project} />}
        {shown === 'broll' && <BrollTab project={project} />}
        {shown === 'words' && <WordsTab project={project} view={view} error={error} stale={stale} />}
      </View>
    </View>
  );
}

/** Finds reels in the open video, or comes back to those found in it. */
function openReels() {
  call('pause').catch(() => {});
  chooseOpen();
  router.push({ pathname: '/reels-from-video', params: { from: 'editor' } });
}

/** The main track as a thin strip with the playhead, which a finger moves, on its own so a played frame redraws nothing
 * else. */
export function Strip({ project, bare }: { project: Project; /** On whatever lies under it, as wide as its place. */ bare?: boolean }) {
  const durationUs = projectDuration(project);
  const { fps } = project.canvas;
  const second = useEngine((s) => Math.round(s.transport.tUs / 1e6));
  const share = useEngine((s) => Math.round((Math.min(s.transport.tUs, durationUs) / Math.max(1, durationUs)) * 1000) / 10);
  const go = (to: number) => {
    const { playing } = useEngine.getState().transport;
    if (playing) call('pause').catch(() => {});
    seek(Math.max(0, Math.min(nearestFrame(to * durationUs, fps), lastFrame(durationUs, fps))));
  };
  return (
    <View style={[styles.strip, bare && styles.stripBare]}>
      <Text style={styles.stripTime}>{time(second * 1e6)}</Text>
      <View style={styles.film}>
        {mainClips(project).map((clip) => (
          <View key={clip.id} style={{ flex: clip.durationUs, backgroundColor: isImage(project, clip) ? color.image : color.video }} />
        ))}
        <View style={[styles.stripHead, { left: `${share}%` }]} />
        <View style={StyleSheet.absoluteFill}>
          <Slider
            bare
            label="Playhead"
            knob={20}
            value={share / 100}
            text={time(second * 1e6)}
            onChange={(to) => {
              useEngine.setState({ scrubbing: true });
              go(to);
            }}
            onDone={(to) => {
              go(to);
              useEngine.setState({ scrubbing: false });
            }}
          />
        </View>
      </View>
      <Text style={styles.stripTime}>{time(durationUs)}</Text>
    </View>
  );
}

/** Taking the words out of Nuzky, and recognising them again. */
function More({ project }: { project: Project }) {
  const running = useEngine((s) => !!speechJob(s));
  const text = (timed: boolean) => result<string>('transcriptText', { timed, epoch: sessionEpoch() });
  const save = async (timed: boolean) => {
    const words = await text(timed);
    if (await saveText(`${fileName(project.name)} transcript.txt`, words)) say('Saved the transcript');
  };
  const actions: [string, () => Promise<unknown> | void][] = [
    ['Share text', async () => Share.share({ message: await text(false) })],
    ['Save as text', () => save(false)],
    ['Save with times', () => save(true)],
    ['Transcribe again', () => (running ? sayWhy('Wait for speech recognition to finish.') : askAgain({}, 'Transcript'))],
  ];
  const open = () =>
    showActionSheet(
      { options: [...actions.map(([label]) => label), 'Cancel'], cancelButtonIndex: actions.length, userInterfaceStyle: 'dark' },
      (i) => {
        const done = actions[i]?.[1]();
        if (done) done.catch((e) => useEngine.setState({ error: message(e) }));
      },
    );
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel="Share, save or transcribe again"
      hitSlop={7}
      onPress={open}
      style={styles.more}>
      <Ellipsis size={18} color={color.fg} />
    </Pressable>
  );
}

/** The recognition that runs now, for the words or for captions: they share one slot. */
const speechJob = (s: ReturnType<typeof useEngine.getState>) =>
  Object.values(s.jobs).find((job) => (job.kind === 'transcribe' || job.kind === 'captions') && !job.done);

function WordsTab({
  project,
  view,
  error,
  stale,
}: {
  project: Project;
  view: TranscriptView | null;
  error: string | null;
  stale: boolean;
}) {
  const running = useEngine(speechJob);
  const failure = useSpeechFailure('transcribe');
  const download = useSpeechDownload();
  const waiting = useWaitingSpeech((s) => !!s.request && !s.request.captions);
  if (download.running && waiting) return <WaitingForModel what="Transcribing starts" onChange={() => openModels('Transcript')} />;
  if (error) return <Note text={error} />;
  const words = !!view?.words.length;
  if (!view) return <ActivityIndicator color={color.muted} style={styles.loading} />;
  const recognition = running ? <SpeechProgress job={running} /> : (
    <>
      {failure && <SpeechFailure kind="transcribe" />}
      {words && <OnlineWords />}
    </>
  );
  if (view.words.length === 0 && view.cuts.length === 0)
    return (
      <Start project={project} view={view} running={!!running}>
        {recognition}
      </Start>
    );
  return (
    <WordsEditor project={project} view={view} stale={stale} running={!!running}>
      {recognition}
    </WordsEditor>
  );
}

/** Beside the words: what ElevenLabs charges for clips not transcribed yet, or an offer of it where this phone got many wrong. */
function OnlineWords() {
  const online = useOnlineLook();
  const again = () => transcribe(true);
  return (
    <>
      <OnlineOffer look={online} again={again} />
      {!!online && online.again.durationUs > 0 && <OnlinePrice look={online} again={again} />}
    </>
  );
}

const transcribe = (refresh = false) => startSpeech({ refresh }).catch((e) => useEngine.setState({ error: speechMessage(e) }));

/** The files whose words do not show and the clips not transcribed yet, each with what brings its words; `first` before
 * there are any words, when Transcribe itself stands under it. */
function Missing({ project, view, running, first }: { project: Project; view: TranscriptView; running: boolean; first?: boolean }) {
  const note = (u: UnavailableTranscript) => {
    const asset = project.assets.find((a) => a.id === u.assetId);
    const lost = u.kind === 'missing' ? asset : undefined;
    const again = u.kind === 'changed' && !running && !first;
    return (
      <Note
        key={u.assetId}
        text={speechMessage(u.reason)}
        action={lost ? `Find ${lostKind(lost)}` : again ? 'Transcribe' : undefined}
        onAction={() => (lost ? findLost(lost) : transcribe())}
      />
    );
  };
  const clips = untranscribed(project, view);
  return (
    <>
      {view.unavailable.map(note)}
      {clips > 0 && !first && (
        <Note text={`${count(clips, 'clip')} not transcribed`} action={running ? undefined : 'Transcribe'} onAction={() => transcribe()} />
      )}
    </>
  );
}

/** Clips that can be transcribed and are not yet. */
const untranscribed = (project: Project, view: TranscriptView) =>
  missingClips(
    project,
    view.untranscribed.filter((id) => !view.unavailable.some((u) => u.assetId === id)),
  );

/** Without words yet: the language, the model and Transcribe. */
function Start({ project, view, running, children }: { project: Project; view: TranscriptView; running: boolean; children: ReactNode }) {
  const { speechModel, speechLanguage } = useSettings();
  const online = useOnlineLook();
  const job = useEngine(speechJob);
  const lost = view.unavailable.filter((u) => u.kind !== 'changed');
  const stuck = view.untranscribed.length > 0 && view.untranscribed.every((id) => lost.some((u) => u.assetId === id));
  const blocker = speechBlocker(project);
  const silent = !blocker && view.untranscribed.length === 0;
  const lacks = useModels((s) => noMemory(s.speech));
  const cannot = online?.on ? null : lacks;
  return (
    <View style={styles.start}>
      <Option label="Spoken language" value={taggedLanguage(speechLanguage)} onPress={() => chooseLanguage()} />
      <Option label="Recognition" value={choiceLabel(online?.on ? ELEVENLABS : speechModel)} onPress={() => openModels('Transcript')} />
      {!running && !blocker && <OnlineOffer look={online} again={() => transcribe(true)} />}
      <Missing project={project} view={view} running={running} first />
      {children}
      {silent && !running && <Note text="No words were recognised." />}
      {!blocker && <OnlinePrice look={online} job={job} again={silent ? () => transcribe(true) : undefined} />}
      {!running && (
        <Button
          label={silent ? 'Transcribe again' : 'Transcribe'}
          reason={blocker ? `${blocker}.` : stuck ? UNAVAILABLE[lost[0].kind] : cannot}
          onPress={() => transcribe(silent)}
        />
      )}
    </View>
  );
}

type Selection = { anchor: number; focus: number };

/** What is said, ready to be cut, corrected and brought back. */
function WordsEditor({
  project,
  view,
  stale,
  running,
  children,
}: {
  project: Project;
  view: TranscriptView;
  /** The text is being read again, after an edit or another step of how tight cuts are. */
  stale: boolean;
  running: boolean;
  children: ReactNode;
}) {
  const lock = useLock();
  const showCuts = useSettings((s) => s.showCuts);
  const speed = useSettings((s) => s.pauseSpeed);
  const level = useCutLevel((s) => s.level) ?? view.level;
  const pacesAi = useCutLevel((s) => s.chosen);
  const preparing = useEngine((s) => Object.values(s.jobs).some((job) => job.kind === 'audio' && !job.done));
  const names = useNames((s) => s.names);
  const [picked, setPicked] = useState<Selection | null>(null);
  const [tight, setTight] = useState(false);
  const [busy, setBusy] = useState(false);
  /** A word corrected last that would make a name to save, or null. */
  const [name, setName] = useState<string | null>(null);
  const acting = useRef(false);

  const tokens = useMemo(() => tokenize(view, showCuts), [view, showCuts]);
  const shown = useRef(tokens);
  useEffect(() => {
    if (!sameShape(shown.current, tokens)) setPicked(null);
    shown.current = tokens;
  }, [tokens]);
  useEffect(() => {
    loadNames();
  }, []);

  const live = picked && Math.max(picked.anchor, picked.focus) < tokens.length ? picked : null;
  const selection = useMemo(() => live && { lo: Math.min(live.anchor, live.focus), hi: Math.max(live.anchor, live.focus) }, [live]);
  const chosen = selection ? tokens.slice(selection.lo, selection.hi + 1) : [];
  const struck = distinctCuts(chosen.filter((t) => t.kind === 'cut'));
  const uncut = chosen.filter((t) => t.kind !== 'cut');
  const kinds = new Set(struck.map((t) => t.cut.kind));
  const single = chosen.length === 1 && chosen[0].kind === 'word' ? chosen[0] : null;

  // The caption words said in each token, and the colour of those that are key words.
  const { tracks } = project;
  const captioned = tracks.some((t) => isCaptionTrack(t) && t.clips.length > 0);
  const shownIn = useMemo(() => {
    const nowhere = { startUs: 0, endUs: 0 };
    return captioned
      ? captionWordsIn(
          tracks,
          tokens.map((t) => (t.kind === 'word' ? t : nowhere)),
        )
      : [];
  }, [captioned, tracks, tokens]);
  const keys = useMemo(() => shownIn.map((refs) => refs.find((r) => r.key)?.color ?? null), [shownIn]);
  const under = selection ? shownIn.slice(selection.lo, selection.hi + 1).flat() : [];
  const allKey = under.length > 0 && under.every((r) => r.key);
  const said = chosen.some((t) => t.kind === 'word');

  const cutWhy = view.unavailable.length
    ? UNAVAILABLE[view.unavailable[0].kind]
    : untranscribed(project, view) > 0
      ? 'Transcribe the remaining clips first.'
      : stale
        ? COUNTING
        : null;
  const roughWhy = cutWhy ?? (preparing ? 'Wait until the sound is prepared.' : (view.roughCutError ?? null));
  const { count: pauses, us: pauseUs } = removablePauses(view);

  /** Runs one edit at a time and says what it did, unless another project opened meanwhile. */
  const act = async (work: () => Promise<string>) => {
    if (lock) return sayWhy(lock);
    if (acting.current) return;
    acting.current = true;
    setBusy(true);
    setName(null);
    const epoch = sessionEpoch();
    try {
      const done = await work();
      if (epoch === sessionEpoch()) say(done);
      setPicked(null);
    } catch (e) {
      if (epoch === sessionEpoch()) useEngine.setState({ error: message(e) });
    } finally {
      acting.current = false;
      setBusy(false);
    }
  };

  const press = (i: number) => {
    seek(tokens[i].startUs);
    setPicked((p) => {
      const one = p && p.anchor === p.focus ? p.anchor : null;
      if (one === i) return null;
      return one === null ? { anchor: i, focus: i } : { anchor: one, focus: i };
    });
  };
  const cut = () =>
    act(async () => {
      const words = uncut.filter((t) => t.kind === 'word');
      const of = (kind: Token['kind']) => uncut.filter((t) => t.kind === kind).map((t) => t.i);
      const done = words.length
        ? await cutWords(view, [words[0].i, words[words.length - 1].i], of('hesitation'))
        : await cutPauses(view, of('pause'), of('hesitation'), of('sped'));
      return `Removed ${tokenCounts(uncut)} (${formatDuration(done.removedUs)})`;
    });
  const restore = (cuts: TranscriptCutView[]) => {
    if (stale) return sayWhy(COUNTING);
    const of = new Set(cuts.map((c) => c.kind));
    return act(async () => {
      await edit([{ type: 'restoreSpeechCuts', ids: cuts.map((c) => c.id) }]);
      return `Restored ${cutsText(cuts, of.size === 1 ? cuts[0].kind : null)}`;
    });
  };
  const correct = (i: number) => {
    const token = tokens[i];
    if (token?.kind !== 'word' || acting.current) return;
    if (lock) return sayWhy(lock);
    promptText('Correct the word', 'It changes in the captions that show it too.', token.text, 'Correct', (typed) => {
      const text = typed.replace(/\s+/g, ' ');
      if (!text || text === token.text) return;
      act(async () => {
        const done = await correctWord(view, token.i, text);
        setName(nameToSave(text, token.text, names ?? []));
        return done;
      });
    });
  };
  const keepName = async (word: string) => {
    setName(null);
    const saved = await saveName(word);
    if (saved) say(`Saved “${saved}”. Transcripts made from now on are likelier to spell it this way.`);
  };
  const chooseCuts = () => {
    const kinds = CUT_KINDS.map((kind) => view.cuts.filter((c) => c.kind === kind)).filter((of) => of.length > 0);
    const rows: [string, () => void][] = kinds.map((of) => [`Restore ${cutsText(of, of[0].kind)}`, () => restore(of)]);
    if (kinds.length > 1) rows.push([`Restore all ${cutsText(view.cuts, null)}`, () => restore(view.cuts)]);
    rows.push([showCuts ? 'Hide cut words' : 'Show cut words', () => setSettings({ showCuts: !showCuts })]);
    const options = [...rows.map(([label]) => label), 'Cancel'];
    showActionSheet({ options, cancelButtonIndex: rows.length, userInterfaceStyle: 'dark' }, (i) => rows[i]?.[1]());
  };

  return (
    <>
      <Missing project={project} view={view} running={running} />
      {children}
      <Actions>
        {name && <Action label={`Save “${name}” as a name`} Icon={PenLine} onPress={() => keepName(name)} />}
        {single && selection && (
          <>
            <Action label="Correct word" Icon={PenLine} why={lock} busy={busy} onPress={() => correct(selection.lo)} />
            <Action
              label="Select sentence"
              Icon={TextSelect}
              onPress={() => {
                const [anchor, focus] = sentenceAt(tokens, selection.lo);
                setPicked({ anchor, focus });
              }}
            />
          </>
        )}
        {captioned && said && (
          <Action
            label={allKey ? 'Make plain' : 'Key word'}
            Icon={Highlighter}
            why={lock ?? (under.length === 0 ? 'No caption shows these words. Regenerate the captions first.' : null)}
            onPress={() => editNext(() => keyWordEdits(under, !allKey)).catch((e) => useEngine.setState({ error: message(e) }))}
          />
        )}
        {view.cuts.length > 0 && (
          <Action
            label={`${cutCount(view.cuts.length, null)}${showCuts ? '' : ' hidden'}`}
            Icon={ChevronDown}
            trailing
            onPress={chooseCuts}
          />
        )}
        {view.roughCutUs > 0 || roughWhy ? (
          <Action
            main
            label={speed ? 'Remove retakes, speed up pauses' : 'Remove retakes and pauses'}
            detail={
              roughWhy
                ? undefined
                : [count(view.roughCuts, 'cut'), count(view.roughPauses, 'pause'), formatDuration(view.roughCutUs)]
                    .filter(Boolean)
                    .join(' · ')
            }
            Icon={Scissors}
            why={lock ?? roughWhy}
            busy={busy}
            onPress={() => act(() => removeRetakes(view))}
          />
        ) : (
          <View style={styles.nothing}>
            <CircleCheck size={14} color={color.ok} />
            <Text style={styles.nothingLabel}>Nothing left to cut</Text>
          </View>
        )}
        <Action
          label={CUT_LEVEL_NAMES[level - 1]}
          detail={tight ? `pauses over ${formatDuration(view.tightness.pauseUs)}, ${speed ? `${speed}x` : 'cut'}` : undefined}
          Icon={tight ? ChevronUp : ChevronDown}
          trailing
          expanded={tight}
          onPress={() => setTight(!tight)}
        />
      </Actions>
      {tight && (
        <View style={styles.tight}>
          <ChipRow label="Cuts" items={LEVELS} current={level} onPick={setCutLevel} />
          {pacesAi && <Text style={styles.aiToo}>AI cuts this way too</Text>}
          <ChipRow label="Pauses" items={SPEEDS} current={speed ?? 0} onPick={(x) => setSettings({ pauseSpeed: x || null })} />
          <View style={styles.pauses}>
            <Action
              label={`${speed ? 'Speed up' : 'Remove'} ${count(pauses, 'pause') ?? 'pauses'}${speed ? ` ${speed}x` : ''}`}
              detail={pauses > 0 ? formatDuration(speed ? pauseUs - pauseUs / speed : pauseUs) : undefined}
              Icon={speed ? Gauge : Scissors}
              why={lock ?? cutWhy ?? (pauses === 0 ? `${noPauses(view)}.` : null)}
              busy={busy}
              onPress={() => act(() => removePauses(view))}
            />
          </View>
        </View>
      )}
      <LockNote reason={lock} />
      <Words
        tokens={tokens}
        takes={view.takes}
        keys={keys}
        selection={selection}
        chooseWhy={lock ?? cutWhy}
        onPress={press}
        onHold={correct}
        onChoose={(group, take) => act(() => chooseTake(view, group, take))}
      />
      {selection && (
        <SelectionBar
          title={[
            uncut.length > 0 && tokenCounts(uncut),
            struck.length > 0 && cutCount(struck.length, kinds.size === 1 ? struck[0].cut.kind : null),
          ]
            .filter(Boolean)
            .join(', ')}
          detail={formatDuration(
            uncut.length > 0 ? uncut[uncut.length - 1].endUs - uncut[0].startUs : struck.reduce((sum, t) => sum + t.cut.durationUs, 0),
          )}
          before={
            struck.length > 0 && (
              <Pressable
                accessibilityRole="button"
                accessibilityHint={lock ?? undefined}
                accessibilityState={{ disabled: !!lock || busy }}
                hitSlop={{ top: 2, bottom: 2 }}
                onPress={() => restore(struck.map((t) => t.cut))}
                style={[styles.restore, !!lock && styles.off]}>
                <RotateCcw size={16} color={color.fg} />
                <Text style={styles.restoreLabel}>Restore</Text>
              </Pressable>
            )
          }
          action={uncut.length > 0 ? 'Cut' : undefined}
          why={cutWhy}
          Icon={Scissors}
          onAction={cut}
        />
      )}
    </>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.panel },
  slot: { flex: 1 },
  strip: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingVertical: 10, paddingHorizontal: 16, backgroundColor: color.bg },
  stripBare: { paddingVertical: 3, paddingHorizontal: 0, backgroundColor: 'transparent' },
  stripTime: { color: color.muted, fontFamily: font.regular, fontSize: 11, fontVariant: ['tabular-nums'] },
  film: { flex: 1, height: 24, borderRadius: 5, overflow: 'hidden', flexDirection: 'row', gap: 2 },
  stripHead: { position: 'absolute', top: 0, bottom: 0, width: 2, marginLeft: -1, backgroundColor: color.playhead },
  sheet: { flex: 1, paddingTop: 14, paddingHorizontal: 20, gap: 12 },
  reels: {
    height: 30,
    borderRadius: 15,
    paddingHorizontal: 12,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: color.raised,
  },
  reelsLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  more: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  loading: { marginTop: 24 },
  start: { gap: 12 },
  nothing: { height: 32, flexDirection: 'row', alignItems: 'center', gap: 6, paddingRight: 4 },
  nothingLabel: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  tight: { gap: 8 },
  aiToo: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  pauses: { flexDirection: 'row', justifyContent: 'flex-end' },
  restore: {
    height: 40,
    borderRadius: 20,
    paddingHorizontal: 14,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 6,
    backgroundColor: color.raised,
  },
  restoreLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  off: { opacity: 0.4 },
});
