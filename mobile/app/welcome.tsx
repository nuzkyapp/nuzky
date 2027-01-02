import * as Haptics from 'expo-haptics';
import { useLocalSearchParams, useRouter } from 'expo-router';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  AccessibilityInfo,
  Animated,
  PanResponder,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type StyleProp,
  type ViewStyle,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { checkAccount, loadOptions } from '../src/account';
import { loadStatus } from '../src/ai';
import { greetLater } from '../src/greet';
import { startIntro } from '../src/intro';
import { Region, contentOf, hasRail, leftPageOf, useLayout, useRoom, useWhole } from '../src/layout';
import { useReducedMotion } from '../src/phone';
import { WELCOME_STEPS, setSettings, useSettings } from '../src/settings';
import { LARGE_TEXT, color, font } from '../src/theme';
import { Button } from '../src/ui';
import { useBack } from '../src/useBack';
import { AccountQuestion } from '../src/welcome/Account';
import { AiQuestion } from '../src/welcome/Ai';
import { End } from '../src/welcome/End';
import { FingersQuestion } from '../src/welcome/Fingers';
import { Film, type Stage } from '../src/welcome/film/film';
import { ImproveQuestion } from '../src/welcome/Improve';
import { Skip, holdSidesAround } from '../src/welcome/parts';
import { endWelcome } from '../src/welcome/steps';
import { Take } from '../src/welcome/Take';

const CUT = 0;
const END = WELCOME_STEPS.length - 1;
/** Where the board of the last rider starts, in the take's units, and the words' plate over it. */
const BOARD = 757;
const PLATE = 38;
/** The gap of each question in the design, on a screen 844 pt tall. */
const TOPS = [190, 190, 170, 190];
const BOTTOM = 64;
/** The least room a question needs; on a low screen the picture gives up its height first. */
const ROOM = 590;
/** How long after the picture parts a question comes in, and how long a cross-fade takes with less motion. */
const COMES_MS = 170;
const FADE_MS = 140;
/** How long what stood on screen takes to go, and how far up it moves. */
const LEAVES_MS = 120;
const LEAVES_PT = 8;
/** A question comes by then also on a phone that gives the picture no surface to draw on. */
const LATEST_MS = 4000;

const tick = () => Haptics.selectionAsync().catch(() => {});
const knock = (style = Haptics.ImpactFeedbackStyle.Light) => Haptics.impactAsync(style).catch(() => {});

function stageOf(width: number, height: number, top: number, bottom: number): Stage {
  const low = height - Math.max((BOTTOM / 844) * height, bottom + 30);
  const least = top + 8 + 44 + 14;
  return { width, height, top, gaps: TOPS.map((y) => [Math.max(least, Math.min((y / 844) * height, low - ROOM)), low]) };
}

/**
 * Setup on the phone: a snowboard take the person cuts with scissors, a question in every cut and the answers on the
 * clips at the end. It opens once by itself, remembers its step and can be left from every one; Settings opens it again
 * with `again`, which remembers nothing.
 */
export default function Welcome() {
  const whole = useWhole();
  const { layout, insets } = whole;
  const page = leftPageOf(whole);
  const content = contentOf(whole);
  const beside = { ...insets, left: page ? 0 : content.left, right: whole.width - content.left - content.width };
  // The take is as tall and wide as a phone, so on two pages it has the right one.
  const left = page ? page.left + page.width : 0;
  return (
    <Region
      frame={hasRail(layout) ? { left, top: 0, width: whole.width - left, height: whole.height } : null}
      insets={beside}
      style={styles.screen}>
      <Setup />
    </Region>
  );
}

function Setup() {
  const router = useRouter();
  const again = useLocalSearchParams<{ again?: string }>().again === '1';
  const insets = useSafeAreaInsets();
  const { width, height } = useRoom();
  const calm = useReducedMotion();
  const reads = useScreenReader();
  const [first] = useState(() => {
    const kept = useSettings.getState().welcome;
    return again || kept === 'over' ? CUT : WELCOME_STEPS.indexOf(kept);
  });
  /** The step whose content is on screen; null while the picture moves. */
  const [shown, setShown] = useState<number | null>(null);
  /** The step whose content is on its way out. */
  const [leaving, setLeaving] = useState<number | null>(null);
  const [going, setGoing] = useState(first);
  const [cutting, setCutting] = useState(false);
  const [shut, setShut] = useState(first === END ? 5 : 0);
  const [turned, setTurned] = useState(first === END);
  const [veil] = useState(() => new Animated.Value(1));
  const left = useRef(false);
  const coming = useRef<ReturnType<typeof setTimeout> | null>(null);
  const gone = useRef<ReturnType<typeof setTimeout> | null>(null);

  const come = (step: number, ms: number) => {
    if (coming.current) clearTimeout(coming.current);
    coming.current = setTimeout(() => setShown(step), ms);
  };
  /** Once the picture is `ms` further, however long its frames take. */
  const follow = (step: number, ms: number) => {
    if (coming.current) clearTimeout(coming.current);
    film.clock.after(ms, () => setShown(step));
  };
  const events = useRef({ come, follow, step: first });
  events.current = { ...events.current, come, follow };
  const [film] = useState(
    () =>
      new Film({
        snip: tick,
        parted: () => {
          knock();
          events.current.follow(events.current.step, COMES_MS);
        },
        shut: (clip) => {
          knock();
          setShut(clip + 1);
        },
        landed: () => knock(Haptics.ImpactFeedbackStyle.Medium),
        turned: () => setTurned(true),
      }),
  );
  const stage = useMemo(() => stageOf(width, height, insets.top, insets.bottom), [width, height, insets.top, insets.bottom]);
  film.calm = calm;
  film.place(stage);
  useEffect(() => {
    events.current.come(first, LATEST_MS);
    loadOptions();
    checkAccount().catch(() => {});
    loadStatus().catch(() => {});
    return () => {
      for (const timer of [coming, gone]) if (timer.current) clearTimeout(timer.current);
    };
  }, [first]);

  const ready = () => {
    if (first !== CUT || calm) {
      film.show(first);
      come(first, 0);
    } else {
      film.open();
      follow(CUT, 2250);
    }
  };

  const cutAt = going === CUT ? film.y(222) : null;
  useEffect(() => (cutAt === null ? undefined : holdSidesAround(cutAt)), [cutAt]);

  const fade = (toValue: number) => Animated.timing(veil, { toValue, duration: FADE_MS, useNativeDriver: true });
  const remember = (step: number) => {
    if (!again) setSettings({ welcome: WELCOME_STEPS[step] });
  };

  /** What is on screen goes, and nothing stands there until the next step comes. */
  const leave = (step: number | null) => {
    setShown(null);
    setLeaving(step);
    if (gone.current) clearTimeout(gone.current);
    gone.current = setTimeout(() => setLeaving(null), LEAVES_MS + 20);
  };

  const go = (step: number) => {
    if (left.current) return;
    if (coming.current) clearTimeout(coming.current);
    remember(step);
    setGoing(step);
    setCutting(false);
    if (calm) {
      fade(0).start(() => {
        events.current.step = step;
        film.show(step);
        setShown(step);
        setShut(step === END ? 5 : 0);
        fade(1).start();
      });
      return;
    }
    film.settle();
    events.current.step = step;
    if (coming.current) clearTimeout(coming.current);
    leave(shown);
    if (step === END) {
      setShut(0);
      setTurned(false);
    }
    film.go(step);
    if (step === END || step === CUT) come(step, step === END ? 0 : 300);
    else come(step, LATEST_MS);
  };
  /** A tap while the picture moves goes to the end of the motion. */
  const hurry = () => {
    film.settle();
    if (coming.current) clearTimeout(coming.current);
    setLeaving(null);
    setShown(going);
  };

  const end = () => {
    left.current = true;
    greetLater();
    endWelcome();
  };
  const skip = () => {
    if (left.current) return;
    end();
    if (router.canGoBack()) router.back();
    else router.replace('/');
  };
  const pick = () => {
    if (left.current) return;
    end();
    if (!calm) film.leave();
    Animated.timing(veil, { toValue: 0, duration: 200, delay: calm ? 0 : 230, useNativeDriver: true }).start(() => startIntro(router));
  };

  useBack(() => {
    if (going === CUT) {
      if (again) skip();
      return again;
    }
    go(going - 1);
    return true;
  });

  const cut = useRef({ hurry, leave, going, shown, calm });
  cut.current = { hurry, leave, going, shown, calm };
  const fingers = useRef(
    (() => {
      let side: 1 | -1 | 0 = 0;
      const end = () => {
        if (!side) return;
        side = 0;
        const { going, calm } = cut.current;
        if (going !== CUT) return;
        if (film.release()) {
          events.current.step = 1;
          if (calm) film.settle();
          setGoing(1);
          cut.current.leave(CUT);
          setCutting(false);
          if (!calm) events.current.come(1, LATEST_MS);
          remember(1);
        } else setCutting(false);
      };
      return PanResponder.create({
        onStartShouldSetPanResponder: () => true,
        onPanResponderGrant: () => {
          side = 0;
          if (cut.current.shown === null) cut.current.hurry();
        },
        onPanResponderMove: (_, g) => {
          if (cut.current.going !== CUT) return;
          if (!side && Math.abs(g.dx) > 3) {
            side = g.dx > 0 ? 1 : -1;
            film.grab(side);
            tick();
            setCutting(true);
          }
          if (side) film.drag(g.dx * side);
        },
        onPanResponderRelease: end,
        onPanResponderTerminate: end,
      });
    })(),
  ).current;

  /** What stands on screen, coming or on its way out. */
  const stands = [shown, leaving].filter((step) => step !== null);
  const plated = useLayout() !== 'phone';
  const wordsTop = Math.min(plated ? film.y(BOARD) - PLATE : film.y(782), height - insets.bottom - 26);
  const question = stands.find((step) => step > CUT && step < END);
  const next = () => go((shown ?? CUT) + 1);
  return (
    <View style={styles.screen}>
      <Animated.View style={[StyleSheet.absoluteFill, { opacity: veil }]}>
        <Take film={film} onReady={ready} />
        {going === CUT && <View style={StyleSheet.absoluteFill} {...fingers.panHandlers} />}
        {stands.includes(CUT) && (
          <Leaves gone={shown !== CUT} style={[styles.instruction, { left: 16 + insets.left, right: 16 + insets.right, top: wordsTop }]}>
            <Appear>
              {reads ? (
                <Button label="Make the first cut" onPress={() => go(1)} style={styles.cut} />
              ) : (
                <Text
                  accessibilityRole="button"
                  accessibilityLabel="Make the first cut"
                  accessibilityActions={[{ name: 'activate' }]}
                  onAccessibilityAction={() => go(1)}
                  maxFontSizeMultiplier={LARGE_TEXT}
                  numberOfLines={plated ? 2 : 1}
                  adjustsFontSizeToFit
                  pointerEvents="none"
                  style={[styles.swipe, plated && styles.plate]}>
                  {cutting || shown !== CUT ? 'Keep going, to the edge' : 'Swipe across to make your first cut'}
                </Text>
              )}
            </Appear>
          </Leaves>
        )}
        {going !== CUT && shown === null && <Pressable accessible={false} onPress={hurry} style={StyleSheet.absoluteFill} />}
        {question && (
          <Leaves key={question} gone={shown !== question} style={[styles.gap, { left: insets.left, right: insets.right }, gapOf(stage.gaps[question - 1])]}>
            <ScrollView alwaysBounceVertical={false} showsVerticalScrollIndicator={false} contentContainerStyle={styles.question}>
              {question === 1 && <AccountQuestion onNext={next} />}
              {question === 2 && <AiQuestion onNext={next} />}
              {question === 3 && <FingersQuestion onNext={next} />}
              {question === 4 && <ImproveQuestion onNext={next} />}
            </ScrollView>
          </Leaves>
        )}
        {stands.includes(END) && (
          <Leaves gone={shown !== END} style={StyleSheet.absoluteFill}>
            <End y={(unit) => film.y(unit)} shut={shut} turned={turned} onBack={go} onLater={skip} onPick={pick} />
          </Leaves>
        )}
        {going !== END && <Skip top={insets.top + 8} right={insets.right} onPress={skip} />}
      </Animated.View>
    </View>
  );
}

const gapOf = ([top, bottom]: [number, number]) => ({ top, height: bottom - top });

/** Holds what is on screen for a step, and once it is `gone` lets it fade a little way up. */
function Leaves({ gone, style, children }: { gone: boolean; style: StyleProp<ViewStyle>; children: ReactNode }) {
  const [away] = useState(() => new Animated.Value(0));
  useEffect(() => {
    if (gone) Animated.timing(away, { toValue: 1, duration: LEAVES_MS, useNativeDriver: true }).start();
  }, [gone, away]);
  const opacity = away.interpolate({ inputRange: [0, 1], outputRange: [1, 0] });
  return (
    <Animated.View
      pointerEvents={gone ? 'none' : 'box-none'}
      style={[style, { opacity, transform: [{ translateY: Animated.multiply(away, -LEAVES_PT) }] }]}>
      {children}
    </Animated.View>
  );
}

function Appear({ children }: { children: ReactNode }) {
  const [value] = useState(() => new Animated.Value(0));
  useEffect(() => {
    Animated.timing(value, { toValue: 1, duration: 320, useNativeDriver: true }).start();
  }, [value]);
  return <Animated.View style={{ opacity: value }}>{children}</Animated.View>;
}

function useScreenReader() {
  const [on, setOn] = useState(false);
  useEffect(() => {
    AccessibilityInfo.isScreenReaderEnabled()
      .then(setOn)
      .catch(() => {});
    const changed = AccessibilityInfo.addEventListener('screenReaderChanged', setOn);
    return () => changed.remove();
  }, []);
  return on;
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  instruction: { position: 'absolute', alignItems: 'center' },
  swipe: { color: '#0a1d45', fontFamily: font.bold, fontSize: 18, lineHeight: 22, letterSpacing: -0.5 },
  plate: { color: color.fg, backgroundColor: '#0b0b0dcc', borderRadius: 19, overflow: 'hidden', marginTop: -8, paddingVertical: 8, paddingHorizontal: 16 },
  cut: { minWidth: 240, marginTop: -14 },
  gap: { position: 'absolute' },
  question: { flexGrow: 1, paddingTop: 24, paddingHorizontal: 20, paddingBottom: 20 },
});
