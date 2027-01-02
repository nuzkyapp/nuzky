import { router } from 'expo-router';
import { Captions, Check, Clapperboard, ImagePlus, Music2, Scissors, WandSparkles, ZoomIn, type LucideIcon } from 'lucide-react-native';
import { useMemo } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import {
  captionsOf,
  counted,
  coversOf,
  musicClipOf,
  soundsOf,
  speechStatus,
  transcribed,
  zoomedClips,
} from '../../../../src/lib/projectStatus';
import { emptyShots } from '../../../../src/lib/shots';
import { fail } from '../../engine';
import { sayWhy } from '../../Messages';
import { setDrawNextMove, useDrawsNext } from '../../intro';
import { FIXED_TEXT, color, font, time } from '../../theme';
import { useTranscript } from '../../transcript';
import type { Project } from '../../types';
import { Toggle } from '../../ui';
import { PanelFrame, PanelHead } from '../parts';
import { changeSong, heardSongs, useMissingSongs } from '../songs';
import { openPanel, openTranscript, projectDuration, select, useEditor, useEditorWidth, useLock } from '../state';

type Action = { label: string; name: string; main?: boolean; why?: string | null; run: () => void };

const SPEECH = {
  open: { label: 'Open', name: 'Open Transcript' },
  transcribe: { label: 'Transcribe', name: 'Transcribe the timeline', main: true },
  cleanUp: { label: 'Clean up', name: 'Clean up speech', main: true },
};

/** Opens a panel of the whole video, also from beside a selected clip, whose own tools would stand in its way. */
function openTool(panel: string) {
  select(null);
  openPanel(panel);
}

/**
 * The steps of a finished video, each as the project is now, with one button that opens the place it is done in. They only
 * open a place, so they work while the AI edits.
 */
export function StatusTool({ project }: { project: Project }) {
  const { view, error } = useTranscript();
  const { captions, zoomed, sounds, music } = useMemo(
    () => ({ captions: captionsOf(project), zoomed: zoomedClips(project), sounds: soundsOf(project), music: musicClipOf(project) }),
    [project],
  );
  const speech = speechStatus(project, view, error);
  const waiting = emptyShots(project);
  const lock = useLock();
  const songs = useMissingSongs();
  const [silent] = useMemo(() => heardSongs(project, songs), [project, songs]);
  const covers = coversOf(project);
  const drawNextMove = useDrawsNext();
  /** It also stands where a panel would be while none is open, and then there is nothing to close. */
  const stands = useEditor((s) => s.panel !== 'project');
  const durationUs = projectDuration(project);
  /** Beside the video with the phone held sideways a second button would leave a song's name no room. */
  const narrow = useEditorWidth() < 340;
  return (
    <PanelFrame gap={6}>
      <PanelHead done={!stands} title="Project" detail={`${time(durationUs)} · ${project.canvas.fps} fps`} />
      {waiting.length > 0 && (
        <Step
          Icon={Clapperboard}
          title="Shots"
          done={false}
          detail={counted(waiting.length, 'empty shot')}
          actions={[{ label: 'Fill', name: 'Fill the empty shots', main: true, why: lock, run: () => router.push('/fill-shots') }]}
        />
      )}
      <Step
        Icon={Scissors}
        title="Speech"
        done={speech.done}
        detail={speech.detail}
        actions={speech.next ? [{ ...SPEECH[speech.next], run: () => openTranscript('words') }] : []}
      />
      <Step
        Icon={Captions}
        title="Captions"
        done={captions.count > 0}
        detail={captions.count ? [counted(captions.count, 'caption'), captions.style].filter(Boolean).join(' · ') : 'None'}
        actions={[
          captions.count
            ? { label: 'Edit', name: 'Edit captions', run: () => openTool('captions') }
            : { label: 'Add', name: 'Add captions', run: () => openTool('captions') },
        ]}
      />
      <Step
        Icon={ZoomIn}
        title="Zooms"
        done={zoomed > 0}
        detail={zoomed ? counted(zoomed, 'zoomed clip') : transcribed(view) ? 'None' : 'Needs a transcript'}
        actions={
          zoomed
            ? []
            : [
                {
                  label: 'Suggest',
                  name: 'Suggest zooms',
                  why: transcribed(view) ? null : 'Transcribe the timeline first.',
                  run: () => openTool('zoom'),
                },
              ]
        }
      />
      <Step
        Icon={Music2}
        title="Music"
        done={sounds.length > 0 && !silent}
        detail={silent ? `${silent.title}, silent on the phone` : sounds.length === 1 ? sounds[0] : sounds.length ? counted(sounds.length, 'sound') : 'None'}
        actions={[
          ...(silent ? [{ label: 'Change', name: 'Choose other music', why: lock, run: () => void changeSong(router).catch(fail) }] : []),
          ...(music && !silent && !narrow
            ? [
                {
                  label: 'Cut to beat',
                  name: `Cut the video to the beat of ${music.name}`,
                  run: () => {
                    select({ trackId: music.trackId, clipId: music.clipId });
                    openPanel('beats');
                  },
                },
              ]
            : []),
          sounds.length
            ? { label: 'Edit', name: 'Edit music', run: () => router.push({ pathname: '/sounds', params: { tab: 'project' } }) }
            : { label: 'Add', name: 'Add music', run: () => router.push('/sounds') },
        ]}
      />
      <Step
        Icon={ImagePlus}
        title="Cover"
        done={covers.done}
        detail={covers.detail}
        actions={[
          {
            label: covers.formats.length ? 'Edit' : 'Make',
            name: covers.formats.length ? 'Edit the cover' : 'Make a cover',
            why: durationUs > 0 ? null : 'Add a video or photo first.',
            run: () => router.push('/cover'),
          },
        ]}
      />
      <View style={styles.step}>
        <WandSparkles size={18} color={color.muted} />
        <View style={styles.words}>
          <Text style={styles.title}>Draw the next move</Text>
          <Text numberOfLines={1} style={styles.detail}>
            Pauses to cut and a lane for a song
          </Text>
        </View>
        <Toggle value={drawNextMove} onChange={setDrawNextMove} label="Draw the next move" />
      </View>
    </PanelFrame>
  );
}

function Step({
  Icon,
  title,
  done,
  detail,
  actions,
}: {
  Icon: LucideIcon;
  title: string;
  done?: boolean;
  detail: string;
  actions: Action[];
}) {
  return (
    <View style={styles.step}>
      {done ? <Check size={18} color={color.ok} /> : <Icon size={18} color={color.muted} />}
      <View accessible accessibilityLabel={`${title}${done ? ', done' : ''}, ${detail}`} style={styles.words}>
        <Text style={styles.title}>{title}</Text>
        <Text numberOfLines={1} ellipsizeMode="middle" style={styles.detail}>
          {detail}
        </Text>
      </View>
      {actions.map(({ label, name, main, why, run }) => (
        <Pressable
          key={label}
          accessibilityRole="button"
          accessibilityLabel={name}
          accessibilityHint={why ?? undefined}
          accessibilityState={{ disabled: !!why }}
          hitSlop={{ top: 5, bottom: 5 }}
          onPress={() => (why ? sayWhy(why) : run())}
          style={[styles.button, main && styles.main, !!why && styles.off]}>
          <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.label}>
            {label}
          </Text>
        </Pressable>
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  step: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 10, paddingLeft: 2 },
  words: { flex: 1, gap: 1 },
  title: { color: color.fg, fontFamily: font.medium, fontSize: 14 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  button: {
    minWidth: 76,
    height: 34,
    borderRadius: 17,
    paddingHorizontal: 14,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  main: { backgroundColor: color.accentStrong },
  label: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  off: { opacity: 0.4 },
});
