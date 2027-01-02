import { CameraView, useCameraPermissions, useMicrophonePermissions } from 'expo-camera';
import { File } from 'expo-file-system';
import * as Haptics from 'expo-haptics';
import { useRouter } from 'expo-router';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ActivityIndicator, AppState, Linking, Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import Svg, { Path } from 'react-native-svg';

import { call, fail, leaveWork, useMic } from '../src/engine';
import { Glass } from '../src/Glass';
import { keep } from '../src/importMedia';
import { beginWith, seconds, skipPicking } from '../src/intro';
import { Dashed } from '../src/intro/GhostLayer';
import { Arrive } from '../src/intro/motion';
import { hasRail, useLayout, useRoom, useSides } from '../src/layout';
import { FIXED_TEXT, LARGE_TEXT, color, font, time } from '../src/theme';
import { Button } from '../src/ui';
import { useBack } from '../src/useBack';

const LONGEST_S = 60;
/** What the strip of the live voice shows, a bar every 100 ms. */
const STRIP = { height: 56, step: 4, everyMs: 100 };
/** Under this the person is silent, and a silence this long is a pause worth showing. */
const SILENT_DB = -38;
const PAUSE_BARS = 8;
/** Android gives the sound to the camera and the meter at once from version 10 on. iOS would take it from the camera. */
const METER = Platform.OS === 'android' && Number(Platform.Version) >= 29;

type Phase = 'ready' | 'recording' | 'saving';

/** Films a few seconds of the person talking; what it asks them to say has a pause in it by itself. */
export default function RecordYourself() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const sides = useSides();
  const beside = { left: 16 + sides.left, right: 16 + sides.right };
  const layout = useLayout();
  const [camera, askCamera, checkCamera] = useCameraPermissions();
  const [microphone, askMicrophone, checkMicrophone] = useMicrophonePermissions();
  const [asking, setAsking] = useState(true);
  const [phase, setPhase] = useState<Phase>('ready');
  const [live, setLive] = useState(false);
  const [recordedMs, setRecorded] = useState(0);
  const [bars, setBars] = useState<number[]>([]);
  const view = useRef<CameraView>(null);
  const dropped = useRef(false);
  const allowed = !!camera?.granted && !!microphone?.granted;

  const ask = useCallback(async () => {
    setAsking(true);
    try {
      const { granted } = await askCamera();
      if (granted) await askMicrophone();
    } catch (e) {
      fail(e);
    } finally {
      setAsking(false);
    }
  }, [askCamera, askMicrophone]);
  useEffect(() => {
    ask();
  }, [ask]);
  useEffect(() => {
    const back = AppState.addEventListener('change', (state) => {
      if (state === 'active') Promise.all([checkCamera(), checkMicrophone()]).catch(() => {});
    });
    return () => back.remove();
  }, [checkCamera, checkMicrophone]);

  const recording = phase === 'recording';
  useEffect(() => {
    if (!recording) return;
    const began = Date.now();
    const tick = setInterval(() => {
      setRecorded(Date.now() - began);
      const { level } = useMic.getState();
      if (METER && level) setBars((all) => [...all, level.peakDb]);
    }, STRIP.everyMs);
    if (METER) call('voiceoverOpen').catch(() => {});
    return () => {
      clearInterval(tick);
      if (METER) call('voiceoverClose').catch(() => {});
      useMic.setState({ level: null });
    };
  }, [recording]);

  const start = async () => {
    if (!view.current || !live) return;
    dropped.current = false;
    setBars([]);
    setRecorded(0);
    setPhase('recording');
    Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Medium).catch(() => {});
    try {
      const film = await view.current.recordAsync({ maxDuration: LONGEST_S });
      if (!film) return setPhase('ready');
      const file = new File(film.uri);
      if (dropped.current) return file.exists ? file.delete() : undefined;
      setPhase('saving');
      await leaveWork();
      await beginWith(await keep(file, `Video of me${/\.\w+$/.exec(film.uri)?.[0] ?? '.mp4'}`));
      router.dismissTo('/');
      router.navigate('/editor');
    } catch (e) {
      if (!dropped.current && String(e) !== 'Error') fail(e);
      setPhase('ready');
    }
  };
  const stop = () => view.current?.stopRecording();
  const cancel = () => {
    dropped.current = true;
    if (recording) stop();
    router.back();
  };
  const skip = () => {
    dropped.current = true;
    if (recording) stop();
    skipPicking(router);
  };
  useBack(() => {
    if (phase !== 'saving') cancel();
    return true;
  });

  if (!allowed) {
    const missing = camera?.granted ? 'microphone' : microphone?.granted ? 'camera' : 'camera and the microphone';
    const again = camera?.granted ? microphone?.canAskAgain : camera?.canAskAgain;
    return (
      <View style={[styles.screen, styles.refused, { paddingLeft: 24 + sides.left, paddingRight: 24 + sides.right }]}>
        {asking ? (
          <ActivityIndicator color={color.muted} />
        ) : (
          <>
            <Text accessibilityRole="header" maxFontSizeMultiplier={LARGE_TEXT} style={styles.refusedTitle}>
              Nuzky needs the {missing} to film you
            </Text>
            <Text style={styles.refusedText}>
              {again
                ? 'The video stays on your own devices. Or start with a video you have.'
                : `Turn ${missing.includes('and') ? 'them' : 'it'} on in Settings under Nuzky, then come back here. Or start with a video you have.`}
            </Text>
            {again ? <Button label="Allow" onPress={ask} /> : <Button label="Open Settings" onPress={() => Linking.openSettings()} />}
            <Button kind="raised" label="Pick a video instead" onPress={() => router.back()} />
          </>
        )}
      </View>
    );
  }

  return (
    <View style={styles.screen}>
      <CameraView
        ref={view}
        style={StyleSheet.absoluteFill}
        mode="video"
        facing="front"
        videoQuality="1080p"
        onCameraReady={() => setLive(true)}
      />
      <View pointerEvents="none" style={styles.shadeTop} />
      <View pointerEvents="none" style={styles.shadeBottom} />
      <View style={[styles.top, beside, { top: insets.top + (hasRail(layout) ? 20 : 2) }]}>
        <View>
          {phase !== 'ready' && (
            <Glass radius={22}>
              <View accessible accessibilityLabel={`Recording, ${time(recordedMs * 1000)}`} style={styles.clock}>
                <View style={styles.dot} />
                <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.clockText}>
                  {time(recordedMs * 1000)}
                </Text>
              </View>
            </Glass>
          )}
        </View>
        <Glass radius={22}>
          <Pressable accessibilityRole="button" accessibilityLabel="Skip intro" onPress={skip} style={styles.pill}>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.skipLabel}>
              Skip intro
            </Text>
          </Pressable>
        </Glass>
      </View>
      <Arrive style={[styles.words, beside, { top: insets.top + (hasRail(layout) ? 76 : 58) }]}>
        <Text accessibilityRole="header" maxFontSizeMultiplier={FIXED_TEXT} style={styles.say}>
          Say your name.{'\n'}Wait two seconds.{'\n'}Then say what{'\n'}you ate today.
        </Text>
      </Arrive>
      {phase !== 'ready' && METER && (
        <Arrive style={[styles.strip, { left: beside.left, bottom: insets.bottom + 102 }]}>
          <LiveVoice bars={bars} />
        </Arrive>
      )}
      <View style={[styles.controls, beside, { bottom: insets.bottom + 4 }]}>
        <Glass radius={22}>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Cancel"
            disabled={phase === 'saving'}
            onPress={cancel}
            style={styles.pill}>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.cancelLabel}>
              Cancel
            </Text>
          </Pressable>
        </Glass>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={recording ? 'Stop recording' : 'Start recording'}
          accessibilityState={{ disabled: !live || phase === 'saving', busy: phase === 'saving' }}
          disabled={!live || phase === 'saving'}
          onPress={recording ? stop : start}
          style={({ pressed }) => [styles.shutter, pressed && styles.pressed, !live && styles.dimmed]}>
          {phase === 'saving' ? <ActivityIndicator color="#000" /> : <View style={recording ? styles.stopSquare : styles.recordDot} />}
        </Pressable>
        <View style={styles.balance} />
      </View>
    </View>
  );
}

/** The voice as it is recorded, with the pause just made drawn as the intro will draw it. */
function LiveVoice({ bars }: { bars: number[] }) {
  const { left, right } = useSides();
  const width = useRoom().width - left - right - 32;
  const fits = Math.floor((width - 16) / STRIP.step);
  const from = Math.max(0, bars.length - fits);
  const shown = bars.slice(from);
  let path = '';
  shown.forEach((db, i) => {
    const tall = Math.max(1.5, Math.min(1, Math.max(0, (db + 50) / 50)) * (STRIP.height - 14));
    path += `M${4 + i * STRIP.step} ${(STRIP.height - tall) / 2}v${tall}`;
  });
  const pauses: { start: number; end: number }[] = [];
  let spoke = false;
  for (let i = 0, start = -1; i <= bars.length; i++) {
    const silent = i < bars.length && bars[i] < SILENT_DB;
    if (silent && start < 0) start = i;
    if (silent) continue;
    if (start >= 0 && spoke && i - start >= PAUSE_BARS && i > from) pauses.push({ start: Math.max(start, from), end: i });
    if (i < bars.length) spoke = true;
    start = -1;
  }
  const now = 4 + shown.length * STRIP.step;
  return (
    <View pointerEvents="none" style={[styles.voice, { width }]}>
      <Svg width={width} height={STRIP.height} style={StyleSheet.absoluteFill}>
        <Path d={path} stroke="#ffffffb0" strokeWidth={2} />
      </Svg>
      {pauses.map(({ start, end }) => {
        const wide = (end - start) * STRIP.step;
        return (
          <View key={end} style={[styles.pause, { left: 2 + (start - from) * STRIP.step, width: wide }]}>
            <Dashed width={wide} height={STRIP.height} radius={4} />
            {wide > 38 && <Text style={styles.pauseLabel}>{seconds((end - start) * STRIP.everyMs * 1000)}</Text>}
          </View>
        );
      })}
      <View style={[styles.now, { left: Math.min(now, width - 4) }]} />
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: '#000' },
  refused: { justifyContent: 'center', gap: 14, paddingHorizontal: 24, backgroundColor: color.bg },
  refusedTitle: { color: color.fg, fontFamily: font.bold, fontSize: 24, letterSpacing: -0.4 },
  refusedText: { color: color.muted, fontFamily: font.regular, fontSize: 16, lineHeight: 22, marginBottom: 8 },
  shadeTop: {
    position: 'absolute',
    top: 0,
    left: 0,
    right: 0,
    height: 300,
    backgroundImage: 'linear-gradient(180deg, #00000080 0%, #00000000 100%)',
  },
  shadeBottom: {
    position: 'absolute',
    bottom: 0,
    left: 0,
    right: 0,
    height: 260,
    backgroundImage: 'linear-gradient(0deg, #00000080 0%, #00000000 100%)',
  },
  top: { position: 'absolute', left: 16, right: 16, flexDirection: 'row', justifyContent: 'space-between' },
  clock: { height: 44, paddingHorizontal: 16, gap: 8, flexDirection: 'row', alignItems: 'center' },
  dot: { width: 10, height: 10, borderRadius: 5, backgroundColor: color.danger },
  clockText: { color: color.fg, fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'] },
  pill: { height: 44, paddingHorizontal: 16, justifyContent: 'center' },
  skipLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 14 },
  cancelLabel: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  words: { position: 'absolute', left: 16, right: 16 },
  say: {
    color: '#ffffff',
    fontFamily: font.bold,
    fontSize: 28,
    lineHeight: 33,
    letterSpacing: -0.5,
    textShadowColor: '#00000080',
    textShadowOffset: { width: 0, height: 1 },
    textShadowRadius: 6,
  },
  strip: { position: 'absolute', left: 16 },
  voice: { height: STRIP.height, borderRadius: 10, overflow: 'hidden', backgroundColor: '#101013e6' },
  pause: {
    position: 'absolute',
    top: 0,
    height: STRIP.height,
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: '#060607d9',
    borderRadius: 4,
  },
  pauseLabel: { color: '#ffffff', fontFamily: font.semibold, fontSize: 12, fontVariant: ['tabular-nums'] },
  now: { position: 'absolute', top: 0, width: 2, height: STRIP.height, backgroundColor: color.playhead },
  controls: { position: 'absolute', left: 16, right: 16, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  shutter: { width: 80, height: 80, borderRadius: 40, backgroundColor: '#ffffff', alignItems: 'center', justifyContent: 'center' },
  pressed: { opacity: 0.85 },
  dimmed: { opacity: 0.5 },
  recordDot: { width: 60, height: 60, borderRadius: 30, backgroundColor: color.danger },
  stopSquare: { width: 30, height: 30, borderRadius: 7, backgroundColor: color.danger },
  balance: { width: 84 },
});
