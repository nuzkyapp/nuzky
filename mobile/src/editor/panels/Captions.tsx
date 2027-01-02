import { Captions, Ellipsis, Eye, EyeOff, Languages as TranslateIcon, Paintbrush, Plus, Type, type LucideIcon } from 'lucide-react-native';
import { useEffect, useState, type ReactNode } from 'react';
import { Alert, Pressable, StyleSheet, Text, View } from 'react-native';

import { CAPTION_STYLES } from '../../../../src/lib/presets';
import { findClip } from '../../../../src/lib/project';
import { ELEVENLABS } from '../../../../src/lib/onlineWords';
import { count, languageName, speechBlocker, taggedLanguage } from '../../../../src/lib/transcript';
import { showActionSheet } from '../../ActionSheet';
import { loadStatus } from '../../ai';
import { saveCaptions } from '../../captionFiles';
import { useSpeechDownload } from '../../components/SpeechDownload';
import { OnlineOffer, OnlinePrice, SpeechFailure } from '../../components/OnlineSpeech';
import { SpeechProgress, WaitingForModel } from '../../components/SpeechRun';
import { edit, fail, latestJob, result, useEngine } from '../../engine';
import { sayWhy } from '../../Messages';
import { choiceLabel, chooseLanguage, noMemory, useModels } from '../../models';
import { useOnlineLook } from '../../onlineSpeech';
import { useOnline, useSettings } from '../../settings';
import { askAgain, openModels, speechMessage, startSpeech, useWaitingSpeech, type CaptionRequest } from '../../speech';
import { FIXED_TEXT, color, font } from '../../theme';
import type { Clip, Project, Track } from '../../types';
import { Button } from '../../ui';
import {
  captionClips,
  captionTracks,
  captionsOver,
  chooseTranslation,
  deleteCaptions,
  editedCaptions,
  hasSpeech,
  sharedLook,
  translateCaptions,
  useAiWhy,
  useCaptionFacts,
  useCaptionUi,
  wordCount,
  wordsPer,
} from '../captions';
import { facesBlocker } from '../faces';
import { Chip, ChipRow, LockNote, Note, Option, PanelFrame, PanelHead, PanelTabs, SideRow } from '../parts';
import { CAPTION_EDIT, useLock, usePanelSlot, usePanelState, type Item } from '../state';
import { canvasUnit, scaleStyle } from '../styles';
import type { ItemTool } from '../tools';
import { CaptionLookTabs, KeyWords, StyleTiles, lookOf } from './CaptionLook';
import { FaceCheckRow } from './Faces';
import { WordsField } from './TextEdit';

/** Words per caption as the desktop's Generate offers them; 0 is whole phrases. */
const PER_CAPTION = [
  { id: null, label: 'Auto' },
  { id: 1, label: '1' },
  { id: 2, label: '2' },
  { id: 3, label: '3' },
  { id: 0, label: 'Phrases' },
];

const LINES = [
  { id: null, label: 'Auto' },
  { id: 1, label: '1' },
  { id: 2, label: '2' },
  { id: 3, label: '3' },
];

/** A selected caption's words, changed as one undo step, and which of them are key words. */
function CaptionEditPanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  return (
    <WordsField key={item.clip.id} clip={item.clip} lock={lock}>
      <View pointerEvents={lock ? 'none' : 'auto'} style={lock && styles.off}>
        {!item.track.translation && <KeyWords clip={item.clip} />}
      </View>
    </WordsField>
  );
}

const SCOPES = [
  { id: 'all', label: 'All captions' },
  { id: 'this', label: 'This one' },
] as const;

/** The look of a selected caption: of every caption of its track, or of this one alone. */
function CaptionStylePanel({ project, item }: { project: Project; item: Item }) {
  const all = useCaptionUi((s) => s.all);
  return (
    <PanelFrame above>
      <PanelHead
        title="Style"
        right={
          <PanelTabs
            label="Apply style to"
            tabs={[...SCOPES]}
            value={all ? 'all' : 'this'}
            onChange={(id) => useCaptionUi.setState({ all: id === 'all' })}
            style={styles.scope}
          />
        }
      />
      <CaptionLookTabs project={project} track={item.track} selected={item.clip} alone={!all} />
    </PanelFrame>
  );
}

export const CAPTION_TOOLS: ItemTool[] = [
  { id: CAPTION_EDIT, label: 'Edit', Icon: Type, kinds: ['caption'], Panel: CaptionEditPanel },
  { id: 'captionStyle', label: 'Style', Icon: Paintbrush, kinds: ['caption'], Panel: CaptionStylePanel },
  {
    id: 'captionClip',
    label: 'Captions',
    Icon: Captions,
    kinds: ['video', 'overlay', 'audio'],
    when: ({ clip }, project) => hasSpeech(project, clip),
    run: async ({ clip }) => captionClips([clip.id]),
  },
];

const makeCaptions = (captions: CaptionRequest) => startSpeech({ captions }).catch((e) => useEngine.setState({ error: speechMessage(e) }));

/** What the timeline's words were recognised with, which the model chosen since may not be. */
function useRecognised() {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const heard = useEngine((s) => s.heard);
  const [found, setFound] = useState<{ model: string; language: string } | null>(null);
  useEffect(() => {
    let live = true;
    result<typeof found>('recognised').then(
      (record) => live && setFound(record),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [epoch, heard]);
  return found;
}

export function CaptionsTool({ project }: { project: Project }) {
  const translation = useCaptionUi((s) => s.translation);
  const captionsJob = useEngine(latestJob('captions'));
  const download = useSpeechDownload();
  const waiting = useWaitingSpeech((s) => s.request?.captions ?? null);
  const track = editedCaptions(project, translation);
  const running = captionsJob && !captionsJob.done ? captionsJob : null;
  useEffect(() => {
    loadStatus().catch(() => {});
  }, []);

  if (download.running && waiting !== null) {
    return (
      <PanelFrame>
        <PanelHead title="Captions" detail="Getting the model" />
        <WaitingForModel what="Captions start" onChange={() => openModels('Captions')} />
      </PanelFrame>
    );
  }
  const work = (
    <>
      {running && <SpeechProgress job={running} />}
      {!running && <SpeechFailure kind="captions" />}
    </>
  );
  return track ? (
    <Made project={project} track={track} busy={!!running}>
      {work}
    </Made>
  ) : (
    <Start project={project} busy={!!running}>
      {work}
    </Start>
  );
}

/** The clips captions are made over, those of the ones chosen that are still there; null is the whole video. */
function useChosenClips(project: Project) {
  const ids = useCaptionUi((s) => s.clips);
  const whole = useCaptionUi((s) => s.whole);
  const here = ids?.filter((id) => findClip(project, id)) ?? [];
  return { chosen: here, clipIds: here.length > 0 && !whole ? here : null };
}

/** Whether new captions go over the whole video or the chosen clips, once some were chosen. */
function ForRow({ chosen, clipIds }: { chosen: string[]; clipIds: string[] | null }) {
  if (chosen.length === 0) return null;
  return (
    <PanelTabs
      label="Make captions for"
      tabs={[
        { id: 'clips', label: chosen.length === 1 ? 'This clip' : `${chosen.length} clips` },
        { id: 'whole', label: 'Whole video' },
      ]}
      value={clipIds ? 'clips' : 'whole'}
      onChange={(id) => useCaptionUi.setState({ whole: id === 'whole' })}
    />
  );
}

/** Before there are captions of the speech: their style, language, model and words, then Generate captions. */
function Start({ project, busy, children }: { project: Project; busy: boolean; children: ReactNode }) {
  const settings = useSettings();
  const lock = useLock();
  const { chosen, clipIds } = useChosenClips(project);
  const [style, setStyle] = usePanelState('captions.style', { name: FIRST_STYLE.name, look: lookOf(FIRST_STYLE) });
  const [perCaption, setPerCaption] = usePanelState<number | null>('captions.perCaption', null);
  const [lines, setLines] = usePanelState<number | null>('captions.lines', null);
  const online = useOnlineLook(clipIds);
  const latest = useEngine(latestJob('captions'));
  const whole = useOnlineLook();
  const timed = useModels((s) => settings.exactTiming && !!s.speech?.wordTiming);
  const model = online?.on ? choiceLabel(ELEVENLABS) : `${choiceLabel(settings.speechModel)}${timed ? ' · word timing' : ''}`;
  const lacks = useModels((s) => noMemory(s.speech));
  const cannot = online?.on ? null : lacks;
  const make = () => {
    const { name, look } = style;
    const scaled = { ...look, style: scaleStyle(look.style, canvasUnit(project.canvas)) };
    makeCaptions({ preset: FIRST_STYLE.name, look: { name, ...scaled, style: { ...scaled.style, maxLines: lines } }, maxWords: perCaption, clipIds });
  };
  return (
    <PanelFrame>
      <PanelHead title="Captions" />
      <LockNote reason={lock} />
      <View pointerEvents={lock || busy ? 'none' : 'auto'} style={[styles.body, lock && styles.off]}>
        <StyleTiles
          project={project}
          clips={NO_CLIPS}
          translation={false}
          current={style.name}
          look={style.look}
          onPick={(look, name) => setStyle({ look, name })}
        />
        <Option label="Spoken language" value={taggedLanguage(settings.speechLanguage)} onPress={() => chooseLanguage()} />
        <Option label="Recognition" value={model} onPress={() => openModels('Captions')} />
        {!busy && !speechBlocker(project) && <OnlineOffer look={whole} again={() => startSpeech({ refresh: true }).catch(fail)} />}
        <ChipRow label="Words" items={PER_CAPTION} current={perCaption} onPick={setPerCaption} />
        <ChipRow label="Lines" items={LINES} current={lines} onPick={setLines} />
        <ForRow chosen={chosen} clipIds={clipIds} />
      </View>
      <OnlinePrice look={online} job={busy ? latest : null} />
      {!busy && (
        <>
          <Button label={clipIds ? `Generate captions for ${count(clipIds.length, 'clip')}` : 'Generate captions'} reason={lock ?? cannot} onPress={make} />
          {!facesBlocker(project) && <FaceCheckRow why={lock} />}
        </>
      )}
      {children}
    </PanelFrame>
  );
}

const NO_CLIPS: Clip[] = [];
/** How tall a slot has to be for the row of languages over the tabs. */
const LANGUAGE_ROOM = 330;
/** How wide one has to be for the count of words beside three buttons in the head. */
const DETAIL_ROOM = 330;
/** The style new captions start in, the computer's too. */
const FIRST_STYLE = CAPTION_STYLES[0];

/** Captions that are there: their languages, how they look, and making those of the speech again. */
function Made({ project, track, busy, children }: { project: Project; track: Track; busy: boolean; children: ReactNode }) {
  const lock = useLock();
  const { chosen, clipIds } = useChosenClips(project);
  const { language, uncaptioned, reworded } = useCaptionFacts(project);
  const left = useOnlineLook(uncaptioned.length > 0 ? uncaptioned : null);
  const recognised = useRecognised();
  const [picked, setPicked] = usePanelState<number | null | undefined>(`captions.picked.${track.id}`, undefined);
  const [pickedLines, setPickedLines] = usePanelState<number | null | undefined>(`captions.pickedLines.${track.id}`, undefined);
  const model = recognised && choiceLabel(recognised.model);
  const online = useOnlineLook(clipIds);
  const latest = useEngine(latestJob('captions'));
  const words = track.clips.reduce((n, c) => n + wordCount(c), 0);
  const spoken = captionTracks(project).speech?.clips ?? [];
  const made = wordsPer(spoken);
  const maxWords = picked === undefined ? made : picked;
  const madeLines = sharedLook(spoken)?.style.maxLines ?? null;
  const maxLines = pickedLines === undefined ? madeLines : pickedLines;
  const same = maxWords === made && maxLines === madeLines;
  const madeWith = reworded ? 'differ from the transcript' : recognised?.model === ELEVENLABS ? model : model && `${model} model`;
  const slot = usePanelSlot();
  /** A low slot has no room for a row with the only language. */
  const alone = !!slot && slot.height < LANGUAGE_ROOM && captionTracks(project).translations.length === 0;
  const facts = track.translation ? [count(track.clips.length, 'caption')] : [count(words, 'word'), madeWith];

  /** Captions made again in the look most of them share. */
  const request = (over: string[] | null): CaptionRequest => {
    const look = sharedLook(captionTracks(project).speech?.clips ?? []);
    return { preset: FIRST_STYLE.name, look: look ? { name: 'Custom', ...look, style: { ...look.style, maxLines } } : undefined, maxWords, clipIds: over };
  };
  const again = () => {
    const replaced = clipIds ? captionsOver(project, clipIds) : track.clips.length;
    if (replaced === 0) return makeCaptions(request(clipIds));
    const which = clipIds ? `Replaces ${count(replaced, 'caption')} over ${chosen.length === 1 ? 'the clip' : 'the clips'}. ` : '';
    Alert.alert('Regenerate the captions?', `${which}Captions you changed by hand go back to what was said.`, [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Regenerate', onPress: () => makeCaptions(request(clipIds)) },
    ]);
  };
  const afresh = () => startSpeech({ captions: request(clipIds), refresh: true }).catch(fail);
  const wordRows = (
    <>
      <ForRow chosen={chosen} clipIds={clipIds} />
      <ChipRow label="Words" items={PER_CAPTION} current={maxWords} onPick={setPicked} />
      <ChipRow label="Lines" items={LINES} current={maxLines} onPick={setPickedLines} />
      <Option
        label="Recognition"
        value={[model, recognised && languageName(recognised.language)].filter(Boolean).join(' · ')}
        onPress={() => askAgain({ captions: request(null) }, 'Captions')}
      />
      <OnlinePrice look={online} job={busy ? latest : null} again={() => askAgain({ captions: request(clipIds) }, 'Captions')} />
      {!busy && (
        <Button
          kind={same ? 'raised' : 'prominent'}
          height={44}
          label={
            clipIds && captionsOver(project, clipIds) === 0
              ? `Generate captions for ${count(clipIds.length, 'clip')}`
              : same || !maxWords || maxWords === made
                ? maxWords === 0 && maxWords !== made
                  ? 'Regenerate in phrases'
                  : 'Regenerate captions'
                : `Regenerate with ${count(maxWords, 'word')} each`
          }
          reason={lock}
          onPress={again}
        />
      )}
    </>
  );
  return (
    <PanelFrame>
      <PanelHead
        title="Captions"
        detail={alone && slot.width < DETAIL_ROOM ? undefined : facts.filter(Boolean).join(' · ')}
        right={slot && <LanguageButtons project={project} track={track} language={language} translates={alone} />}
      />
      {!alone && <Languages project={project} track={track} language={language} buttons={!slot} />}
      {!busy && !track.translation && !lock && <OnlineOffer look={online} again={afresh} remakes clipIds={clipIds} />}
      {uncaptioned.length > 0 && !busy && !track.translation && (
        <Note
          text={`${count(uncaptioned.length, 'clip')} ${uncaptioned.length === 1 ? 'has' : 'have'} no captions`}
          action={lock ? undefined : 'Make them'}
          onAction={() => makeCaptions(request(uncaptioned))}
        />
      )}
      {uncaptioned.length > 0 && !busy && !track.translation && !!left?.missing.durationUs && <OnlinePrice look={left} />}
      <CaptionLookTabs
        project={project}
        track={track}
        opened={chosen.length > 0 ? 'words' : 'style'}
        off={busy}
        wordRows={wordRows}
        placeRows={<FaceCheckRow why={facesBlocker(project)} />}
      />
      {children}
    </PanelFrame>
  );
}

type Shown = { project: Project; track: Track; language: string | null };

/** How a captions track is called: by its language, or as the speech's until that is known. */
const nameOf = (t: Track, language: string | null) => (t.translation ? languageName(t.translation) : language ? languageName(language) : 'Speech');

/** Runs `run` when an AI can translate, and says why not otherwise. */
function useTranslate() {
  const { online } = useOnline();
  const aiWhy = useAiWhy(online);
  return { aiWhy, translate: (run: () => void) => (aiWhy ? sayWhy(aiWhy) : run()) };
}

/** What is done with the chosen captions: hiding, saving and deleting them, and with `translates` a new translation. */
function LanguageButtons({ project, track, language, translates }: Shown & { translates?: boolean }) {
  const lock = useLock();
  const { aiWhy, translate } = useTranslate();
  const name = nameOf(track, language);
  const more = () => {
    const actions: [string, () => void][] = [
      ['Save as .srt', () => saveCaptions(project.name)],
      ...(track.translation
        ? [['Translate again with AI', () => translate(() => askToTranslate(track.translation!, name))] as [string, () => void]]
        : []),
      [`Delete the ${name} captions`, () => (lock ? sayWhy(lock) : deleteCaptions(track, name))],
    ];
    showActionSheet(
      {
        options: [...actions.map(([label]) => label), 'Cancel'],
        destructiveButtonIndex: actions.length - 1,
        cancelButtonIndex: actions.length,
        userInterfaceStyle: 'dark',
      },
      (i) => actions[i]?.[1](),
    );
  };
  const hide = () => {
    if (lock) return sayWhy(lock);
    edit([{ type: 'updateTrack', trackId: track.id, hidden: !track.hidden }]).catch(fail);
  };
  return (
    <>
      {translates && <Round Icon={TranslateIcon} label="Translate" why={aiWhy} onPress={() => translate(() => chooseTranslation(project, language))} />}
      <Round
        Icon={track.hidden ? EyeOff : Eye}
        label={`${track.hidden ? 'Show' : 'Hide'} the ${name} captions`}
        why={lock}
        onPress={hide}
      />
      <Round Icon={Ellipsis} label={`More for the ${name} captions`} onPress={more} />
    </>
  );
}

/** The captions of the speech and their translations: the chosen one is what the panel styles, hides or deletes. */
function Languages({ project, track, language, buttons }: Shown & { buttons: boolean }) {
  const { aiWhy, translate } = useTranslate();
  const { speech, translations } = captionTracks(project);
  if (!speech) return null;
  return (
    <View style={styles.languages}>
      <View style={styles.names}>
        <SideRow inset={0}>
          {(reveal) => (
            <>
              {[speech, ...translations].map((t) => (
                <Chip
                  key={t.id}
                  label={nameOf(t, language)}
                  on={t.id === track.id}
                  onPress={() => useCaptionUi.setState({ translation: t.translation ? t.id : null })}
                  onLayout={t.id === track.id ? reveal : undefined}
                />
              ))}
              <Pressable
                accessibilityRole="button"
                accessibilityHint={aiWhy ?? undefined}
                accessibilityState={{ disabled: !!aiWhy }}
                hitSlop={{ top: 4, bottom: 4 }}
                onPress={() => translate(() => chooseTranslation(project, language))}
                style={[styles.translate, !!aiWhy && styles.off]}>
                <Plus size={14} color={color.muted} />
                <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.translateLabel}>
                  Translate
                </Text>
              </Pressable>
            </>
          )}
        </SideRow>
      </View>
      {buttons && <LanguageButtons project={project} track={track} language={language} />}
    </View>
  );
}

const askToTranslate = (language: string, name: string) =>
  Alert.alert(`Translate into ${name} again?`, `Replaces your edits of the ${name} captions. Undo brings them back.`, [
    { text: 'Cancel', style: 'cancel' },
    { text: 'Translate again', onPress: () => translateCaptions(language) },
  ]);

function Round({ Icon, label, why, onPress }: { Icon: LucideIcon; label: string; why?: string | null; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={why ?? undefined}
      accessibilityState={{ disabled: !!why }}
      hitSlop={4}
      onPress={onPress}
      style={[styles.round, !!why && styles.off]}>
      <Icon size={17} color={color.fg} />
    </Pressable>
  );
}

const styles = StyleSheet.create({
  body: { gap: 10 },
  off: { opacity: 0.4 },
  scope: { width: 196, flexShrink: 1 },
  languages: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  names: { flex: 1 },
  translate: {
    minHeight: 36,
    paddingHorizontal: 12,
    borderRadius: 18,
    borderWidth: 1,
    borderStyle: 'dashed',
    borderColor: '#ffffff2a',
    flexDirection: 'row',
    alignItems: 'center',
    gap: 5,
  },
  translateLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  round: { width: 36, height: 36, borderRadius: 18, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
});
