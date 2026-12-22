import { router } from 'expo-router';
import { Captions, Check, ImagePlus, Music2, Scissors, ZoomIn, type LucideIcon } from 'lucide-react-native';
import { useMemo } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { COVER_FORMATS, thumbnailOf } from '../../../../src/lib/coverParts';
import { captionsOf, counted, musicClipOf, soundsOf, speechStatus, transcribed, zoomedClips } from '../../../../src/lib/projectStatus';
import { formatLength } from '../../../../src/lib/time';
import { useEngine } from '../../engine';
import { FIXED_TEXT, color, font } from '../../theme';
import { useTranscript } from '../../transcript';
import type { Project } from '../../types';
import { PanelFrame, PanelHead } from '../parts';
import { openPanel, openTranscript, projectDuration, select } from '../state';

type Action = { label: string; name: string; main?: boolean; why?: string | null; run: () => void };

const SPEECH = {
  open: { label: 'Open', name: 'Open Transcript' },
  transcribe: { label: 'Transcribe', name: 'Transcribe the timeline', main: true },
  cleanUp: { label: 'Clean up', name: 'Clean up speech', main: true },
};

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
  const covers = COVER_FORMATS.filter((f) => thumbnailOf(project, f.id));
  const durationUs = projectDuration(project);
  return (
    <PanelFrame gap={6}>
      <PanelHead title="Project" detail={`${formatLength(durationUs)} · ${project.canvas.fps} fps`} />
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
            ? { label: 'Edit', name: 'Edit captions', run: () => openPanel('captions') }
            : { label: 'Add', name: 'Add captions', run: () => openPanel('captions') },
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
                  run: () => openPanel('zoom'),
                },
              ]
        }
      />
      <Step
        Icon={Music2}
        title="Music"
        done={sounds.length > 0}
        detail={sounds.length === 1 ? sounds[0] : sounds.length ? counted(sounds.length, 'sound') : 'None'}
        actions={[
          ...(music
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
        done={covers.length > 0}
        detail={covers.length ? covers.map((f) => f.short).join(' and ') : 'None'}
        actions={[
          {
            label: covers.length ? 'Edit' : 'Make',
            name: covers.length ? 'Edit the cover' : 'Make a cover',
            why: durationUs > 0 ? null : 'Add a video or photo first.',
            run: () => router.push('/cover'),
          },
        ]}
      />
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
        <Text numberOfLines={2} style={styles.detail}>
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
          onPress={() => (why ? useEngine.setState({ error: why }) : run())}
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
