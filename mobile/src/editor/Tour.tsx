import { useRouter } from 'expo-router';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { aiReady, useAi } from '../ai';
import { closeProject, message, redo, useEngine } from '../engine';
import { Glass } from '../Glass';
import { SAMPLE_REQUEST, TOUR_STEPS, addSong, endTour, nextStep, sendRequest, useTour, type TourStep } from '../tour';
import { color, font } from '../theme';
import { Button } from '../ui';

const CARD: Record<TourStep, { title: string; text: string }> = {
  ask: { title: 'Ask the AI to edit', text: 'Tell the AI what you want in your own words. Try this one:' },
  watch: { title: 'Watch it edit', text: 'The steps show here as they happen. Stop gives the project back to you.' },
  undo: { title: 'One Undo takes it all back', text: 'Undo, under the video, takes back the whole edit in one step.' },
  play: { title: 'Play the result', text: 'What you see here is exactly what you export.' },
  transcript: { title: 'Fix anything by hand', text: 'Every word is here. Tap a word, then Cut, to take it out of the video.' },
  song: { title: 'Add a song', text: 'Audio has free songs and sound effects. Put this one under her voice.' },
  duck: { title: 'Keep the voice clear', text: 'Turn on Quieter while someone speaks: the song dips whenever she talks.' },
  export: { title: "Export when it's ready", text: 'Export, at the top, makes a video you can post anywhere.' },
};

/** The tour's card over the editor: over the video while a panel is open under it, and over the dock and the timeline
 * where the step is about the video or what is beside it. */
export function Tour() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const { step, stopped, undone, adding } = useTour();
  const ready = useAi(aiReady);
  if (!step) return null;
  const low = step === 'play' || step === 'undo' || step === 'export';
  const text =
    step === 'watch' && stopped
      ? 'You stopped it. Undo takes back what it changed.'
      : step === 'undo' && undone
        ? 'Undone. The video is back as it was. Redo brings the edit back.'
        : CARD[step].text;

  const own = async () => {
    endTour();
    await closeProject().catch(() => {});
    router.back();
    router.push('/new');
  };
  const next = <Button label="Next" height={44} onPress={nextStep} style={styles.action} />;
  const actions: Record<TourStep, React.ReactNode> = {
    ask: <Button label="Send" height={44} onPress={sendRequest} style={styles.action} />,
    watch: stopped ? next : null,
    undo: (
      <>
        {undone && (
          <Button
            kind="raised"
            label="Redo"
            height={44}
            onPress={() => redo().catch((e) => useEngine.setState({ error: message(e) }))}
            style={styles.action}
          />
        )}
        {next}
      </>
    ),
    play: next,
    transcript: next,
    song: <Button label={adding ? 'Adding…' : 'Add the song'} height={44} disabled={adding} onPress={addSong} style={styles.action} />,
    duck: next,
    export: (
      <>
        {ready ? (
          <Button kind="raised" label="Done" height={44} onPress={endTour} style={styles.action} />
        ) : (
          <Button
            kind="raised"
            label="Set up AI"
            height={44}
            onPress={() => {
              endTour();
              router.push('/ai-picker');
            }}
            style={styles.action}
          />
        )}
        <Button label="Use my own video" height={44} onPress={own} style={styles.action} />
      </>
    ),
  };

  return (
    <View pointerEvents="box-none" style={[styles.wrap, low ? { bottom: Math.max(insets.bottom, 12) } : { top: insets.top + 58 }]}>
      <Glass radius={20} fill style={styles.glass}>
        <View style={styles.card}>
          <Text accessibilityRole="header" accessibilityLiveRegion="polite" style={styles.title}>
            {CARD[step].title}
          </Text>
          <Text style={styles.text}>{text}</Text>
          {step === 'ask' && <Text style={styles.request}>“{SAMPLE_REQUEST}”</Text>}
          <View style={styles.foot}>
            {(step !== 'export' || !ready) && (
              <Pressable accessibilityRole="button" onPress={endTour} style={styles.skip}>
                <Text style={styles.skipLabel}>{step === 'export' ? 'Close' : 'Skip tour'}</Text>
              </Pressable>
            )}
            <Text style={styles.count}>
              {TOUR_STEPS.indexOf(step) + 1} of {TOUR_STEPS.length}
            </Text>
            <View style={styles.space} />
            {step !== 'export' && actions[step]}
          </View>
          {step === 'export' && <View style={styles.wide}>{actions.export}</View>}
        </View>
      </Glass>
    </View>
  );
}

const styles = StyleSheet.create({
  wrap: { position: 'absolute', left: 12, right: 12, alignItems: 'center' },
  glass: { width: '100%', maxWidth: 440 },
  card: { padding: 16, paddingBottom: 12, gap: 6, borderRadius: 20, backgroundColor: '#18181bf0' },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  request: { color: color.fg, fontFamily: font.medium, fontSize: 15, lineHeight: 21 },
  foot: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 12 },
  skip: { height: 44, justifyContent: 'center' },
  skipLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  count: { color: color.subtle, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  space: { flex: 1 },
  action: { minWidth: 96 },
  wide: { flexDirection: 'row', gap: 10 },
});
