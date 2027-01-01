import { Check, CircleCheck } from 'lucide-react-native';
import { useEffect, useRef, useState } from 'react';
import { Animated, Image, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { NAMES, providerOf, providerReady, useAi } from '../ai';
import { KEY_OPTIONS, useAiChoice } from '../aiChoice';
import { useRoom } from '../layout';
import { useReducedMotion } from '../phone';
import { setSettings, useSettings, type AiProvider } from '../settings';
import { LARGE_TEXT, color, font } from '../theme';
import { Continue, GLIDE, Heading, Rise, Room } from './parts';

/** Who edits now, or null for the person alone. */
export function useEditor(): AiProvider | null {
  const status = useAi((s) => s.status);
  const keys = useAi((s) => s.keys);
  const provider = useSettings((s) => providerOf(s.aiModel));
  const justMe = useSettings((s) => s.justMe);
  return !justMe && providerReady(provider, { status, keys }) ? provider : null;
}

/** Which AI edits with the person. The chosen row is the one that is set up; the last one is as good as the others. */
export function AiQuestion({ onNext }: { onNext: () => void }) {
  const editor = useEditor();
  const keys = useAi((s) => s.keys);
  const { chatGptDetail, pickChatGpt, pickKey, signingIn } = useAiChoice();
  return (
    <>
      <Rise order={0}>
        <Heading>Who should cut with you?</Heading>
      </Rise>
      <View accessibilityRole="radiogroup" style={styles.choices}>
        <Rise order={1}>
          <Choice title={NAMES.chatgpt} detail={signingIn ? 'Signing in…' : chatGptDetail} on={editor === 'chatgpt'} onPress={pickChatGpt} />
        </Rise>
        {KEY_OPTIONS.map(({ provider, title, company }, i) => {
          const kept = keys?.[provider];
          return (
            <Rise key={provider} order={2 + i}>
              <Choice
                title={title}
                detail={kept?.key ? `API key ${kept.hint ?? ''}` : `Your own ${company}${provider === 'claude' ? ' API' : ''} key`}
                on={editor === provider}
                onPress={() => pickKey(provider)}
              />
            </Rise>
          );
        })}
        <Rise order={4}>
          <Choice title="Just me" detail="No AI. You can add one any time." on={editor === null} onPress={() => setSettings({ justMe: true })} />
        </Rise>
      </View>
      <Room style={styles.shown}>
        <Rise order={5}>
          <RoughCut alone={editor === null} />
        </Rise>
      </Room>
      <Rise order={6}>
        <Continue onPress={onNext} />
      </Rise>
    </>
  );
}

function Choice({ title, detail, on, onPress }: { title: string; detail: string; on: boolean; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="radio"
      accessibilityLabel={title}
      accessibilityHint={detail}
      accessibilityState={{ selected: on, checked: on }}
      onPress={onPress}
      style={({ pressed }) => [styles.choice, on && styles.on, pressed && !on && styles.pressed]}>
      <View style={styles.words}>
        <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.title}>
          {title}
        </Text>
        <Text numberOfLines={2} maxFontSizeMultiplier={LARGE_TEXT} style={styles.detail}>
          {detail}
        </Text>
      </View>
      {on && (
        <View style={styles.mark}>
          <Check size={15} color="#fff" strokeWidth={2.4} />
        </View>
      )}
    </Pressable>
  );
}

/** The clips of the small timeline in points of a card 350 wide, with their captions. */
const CLIPS = [
  { x: 0, w: 58, captions: [28, 28] },
  { x: 60, w: 40, captions: [40] },
  { x: 102, w: 54, captions: [26, 26] },
  { x: 158, w: 46, captions: [22, 22] },
  { x: 206, w: 58, captions: [28, 28] },
  { x: 266, w: 38, captions: [38] },
  { x: 306, w: 44, captions: [21, 21] },
];
/** How long the pauses before the clips are until they are cut. */
const PAUSES = [16, 24, 14, 28, 18, 22];
const PICTURE = 66;

/** A small timeline that really loses its pauses and gets its captions, and gets them back with Undo. */
function RoughCut({ alone }: { alone: boolean }) {
  const insets = useSafeAreaInsets();
  const width = useRoom().width - insets.left - insets.right;
  const calm = useReducedMotion();
  const unit = (width - 40) / 350;
  const [pauses] = useState(() => PAUSES.map(() => new Animated.Value(1)));
  const [captions] = useState(() => CLIPS.flatMap((clip) => clip.captions).map(() => new Animated.Value(0)));
  const [cut, setCut] = useState(false);
  const going = useRef<Animated.CompositeAnimation | null>(null);

  const play = (done: boolean, delay = 0) => {
    going.current?.stop();
    setCut(done);
    const ms = calm ? 0 : done ? 300 : 220;
    const to = (value: Animated.Value, toValue: number) => Animated.timing(value, { toValue, duration: ms, easing: GLIDE, useNativeDriver: true });
    const close = Animated.stagger(calm ? 0 : done ? 75 : 20, pauses.map((pause) => to(pause, done ? 0 : 1)));
    const write = Animated.stagger(calm ? 0 : done ? 42 : 10, captions.map((caption) => to(caption, done ? 1 : 0)));
    going.current = done
      ? Animated.sequence([Animated.delay(calm ? 0 : delay), Animated.stagger(calm ? 0 : 260, [close, write])])
      : Animated.parallel([close, write]);
    going.current.start();
  };
  const first = useRef(play);
  first.current = play;
  useEffect(() => {
    first.current(true, 620);
    return () => going.current?.stop();
  }, []);

  /** How far right the pauses before clip `i` push it. */
  const pushed = (i: number) =>
    pauses.slice(0, i).reduce<Animated.Value | Animated.AnimatedNode>(
      (sum, pause, k) => Animated.add(sum as Animated.Value, pause.interpolate({ inputRange: [0, 1], outputRange: [0, PAUSES[k] * unit] })),
      new Animated.Value(0),
    ) as Animated.AnimatedInterpolation<number>;
  const [moved] = useState(() => CLIPS.map((_, i) => pushed(i)));
  let caption = 0;
  return (
    <View style={styles.rough}>
      {!alone && (
        <View style={styles.message}>
          <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.said}>
            Cut the pauses and add captions
          </Text>
        </View>
      )}
      <View style={styles.result}>
        <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={styles.strip}>
          {CLIPS.map((clip, i) => (
            <Animated.View key={clip.x} style={[styles.group, { left: clip.x * unit, transform: [{ translateX: moved[i] }] }]}>
              {i > 0 && (
                <Animated.View
                  style={[
                    styles.pause,
                    { width: PAUSES[i - 1] * unit, left: (-2 - PAUSES[i - 1]) * unit, opacity: pauses[i - 1], transform: [{ scaleX: pauses[i - 1] }] },
                  ]}>
                  <View style={styles.silence} />
                </Animated.View>
              )}
              <View style={[styles.clip, { width: clip.w * unit }]}>
                <Image
                  source={require('../../assets/welcome/clips.jpg')}
                  style={{ position: 'absolute', height: 36, width: PICTURE * CLIPS.length, left: -i * PICTURE - (PICTURE - clip.w * unit) / 2 }}
                />
              </View>
              {clip.captions.map((w, k) => {
                const on = captions[caption++];
                return (
                  <Animated.View
                    key={k}
                    style={[
                      styles.caption,
                      { left: k * (w + 2) * unit, width: w * unit, opacity: on, transform: [{ translateY: on.interpolate({ inputRange: [0, 1], outputRange: [5, 0] }) }] },
                    ]}
                  />
                );
              })}
            </Animated.View>
          ))}
        </View>
        <View style={styles.row}>
          {alone && cut && <CircleCheck size={18} color={color.ok} />}
          <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.done}>
            {!cut ? '6 pauses, no captions' : alone ? 'Nuzky finds pauses and writes captions on this phone' : 'Removed 6 pauses, added 12 captions'}
          </Text>
          <Pressable accessibilityRole="button" hitSlop={{ top: 6, bottom: 6 }} onPress={() => play(!cut)} style={styles.undo}>
            <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.undoLabel}>
              {cut ? 'Undo' : 'Redo'}
            </Text>
          </Pressable>
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  choices: { gap: 4, marginTop: 14 },
  choice: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 12,
    minHeight: 66,
    paddingVertical: 10,
    paddingHorizontal: 16,
    borderRadius: 14,
    borderWidth: 1.5,
    borderColor: 'transparent',
  },
  on: { backgroundColor: color.accentTint, borderColor: color.accent },
  pressed: { backgroundColor: '#ffffff0d' },
  words: { flex: 1, gap: 3 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17, lineHeight: 21, letterSpacing: -0.3 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  mark: { width: 24, height: 24, borderRadius: 12, backgroundColor: color.accentStrong, alignItems: 'center', justifyContent: 'center' },
  shown: { paddingVertical: 12 },
  rough: { gap: 8 },
  message: {
    alignSelf: 'flex-end',
    paddingVertical: 10,
    paddingHorizontal: 14,
    backgroundColor: color.raised,
    borderRadius: 18,
    borderBottomRightRadius: 6,
  },
  said: { color: color.fg, fontFamily: font.regular, fontSize: 15, lineHeight: 18 },
  result: { borderRadius: 14, backgroundColor: '#ffffff0d', overflow: 'hidden' },
  strip: { height: 56 },
  group: { position: 'absolute', top: 0, bottom: 0 },
  clip: { position: 'absolute', top: 20, height: 36, borderRadius: 4, overflow: 'hidden', backgroundColor: '#003d92' },
  pause: { position: 'absolute', top: 20, height: 36, borderRadius: 4, backgroundColor: '#ffffff14', justifyContent: 'center' },
  silence: { height: 1, marginHorizontal: 3, backgroundColor: '#ffffff40' },
  caption: { position: 'absolute', top: 8, height: 9, borderRadius: 3, backgroundColor: color.captions },
  row: { minHeight: 44, flexDirection: 'row', alignItems: 'center', gap: 8, paddingLeft: 14, paddingRight: 8, paddingVertical: 4 },
  done: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 14, lineHeight: 18, letterSpacing: -0.1 },
  undo: { height: 32, borderRadius: 16, paddingHorizontal: 12, backgroundColor: '#ffffff1f', justifyContent: 'center' },
  undoLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
});
