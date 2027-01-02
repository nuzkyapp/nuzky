import { Inter_400Regular } from '@expo-google-fonts/inter/400Regular';
import { Inter_500Medium } from '@expo-google-fonts/inter/500Medium';
import { Inter_600SemiBold } from '@expo-google-fonts/inter/600SemiBold';
import { Inter_700Bold } from '@expo-google-fonts/inter/700Bold';
import { GeistMono_400Regular } from '@expo-google-fonts/geist-mono/400Regular';
import { GeistMono_500Medium } from '@expo-google-fonts/geist-mono/500Medium';
import { GeistMono_600SemiBold } from '@expo-google-fonts/geist-mono/600SemiBold';
import { useFonts } from 'expo-font';
import { DarkTheme, Stack, ThemeProvider, useSegments, type ErrorBoundaryProps, type NativeStackNavigationOptions } from 'expo-router';
import { StatusBar } from 'expo-status-bar';
import { useEffect, useRef } from 'react';
import { AppState, Platform, Text, View } from 'react-native';

import { ActionSheetHost } from '../src/ActionSheet';
import { ColorPickerHost } from '../src/ColorPicker';
import { call, message, startEngine, useEngine } from '../src/engine';
import { ModelQuestionHost } from '../src/editor/ai/Questions';
import { greet } from '../src/greet';
import { useIntro } from '../src/intro';
import { OwnWindow, followHinge, useLayout } from '../src/layout';
import { Screen } from '../src/Screen';
import { loadTeams, useShownTeam } from '../src/teams';
import { MenuHost } from '../src/Menu';
import { MessageHost, screensOpen } from '../src/Messages';
import { useWelcome } from '../src/welcome/steps';
import { noteError, watchErrors } from '../src/telemetry';
import { color, font, liquidGlass } from '../src/theme';
import { Button } from '../src/ui';

/** The colours of the navigation itself: its background shows behind the corners of a screen that moves. */
const THEME = { ...DarkTheme, colors: { ...DarkTheme.colors, background: color.bg } };

/** In place of a screen that broke. */
export function ErrorBoundary({ error, retry }: ErrorBoundaryProps) {
  const saveFailed = useEngine((s) => s.saveFailed);
  useEffect(() => noteError(error), [error]);
  return (
    <View style={{ flex: 1, backgroundColor: color.bg, justifyContent: 'center', gap: 16, padding: 32 }}>
      <Text accessibilityRole="header" style={{ color: color.fg, fontFamily: font.bold, fontSize: 22 }}>
        This screen stopped working
      </Text>
      <Text style={{ color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 }}>
        {saveFailed ? '' : 'Your projects are saved. '}
        {message(error)}
      </Text>
      <Button label="Open it again" onPress={() => retry()} />
    </View>
  );
}

export default function Root() {
  const [fonts] = useFonts({
    Inter_400Regular,
    Inter_500Medium,
    Inter_600SemiBold,
    Inter_700Bold,
    GeistMono_400Regular,
    GeistMono_500Medium,
    GeistMono_600SemiBold,
  });
  const ready = useEngine((s) => s.ready);
  const error = useEngine((s) => s.error);
  const decided = useWelcome((s) => s.due !== null);
  const teamShown = !!useShownTeam();
  const layout = useLayout();
  const turns = layout !== 'phone';
  const [top] = useSegments();
  const kept = useRef(new Map<string, 'default' | 'portrait'>()).current;
  /** Android turns the phone for a screen whose orientation changes also while another covers it, so that one keeps its own
   * until it shows again. */
  const orientationOf = (key: string | undefined, shows: boolean) => {
    const now = turns ? 'default' : 'portrait';
    if (Platform.OS !== 'android' || !key) return now;
    if (shows || !kept.has(key)) kept.set(key, now);
    return kept.get(key);
  };
  const sheet = (height: number) => sheetOf(layout === 'page' ? Math.min(height, UNDER_STATUS) : layout === 'sideways' ? LYING : height);

  useEffect(() => {
    watchErrors();
    startEngine()
      .then(() => {
        void loadTeams();
        return greet();
      })
      .catch((e) => useEngine.setState({ error: message(e) }));
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'background' && useEngine.getState().ready) call('flush').catch(() => {});
    });
    const unfollow = followHinge();
    return () => {
      sub.remove();
      unfollow();
    };
  }, []);

  if (!fonts || !ready || !decided) {
    return (
      <View style={{ flex: 1, backgroundColor: color.bg, justifyContent: 'center', padding: 32 }}>
        {fonts && error && <Text style={{ color: color.fg, fontFamily: font.regular, fontSize: 15 }}>{error}</Text>}
      </View>
    );
  }
  return (
    <ThemeProvider value={THEME}>
      <StatusBar style="light" />
      <Stack
        screenOptions={({ route }) => ({ headerShown: false, orientation: orientationOf(route.key, !top || route.name === top), contentStyle: { backgroundColor: color.bg } })}
        screenLayout={({ route, options, children }) => {
          if (LAID_OUT.includes(route.name) || options.presentation === 'formSheet') return children;
          const screen = <Screen uses={USES[route.name]}>{children}</Screen>;
          return options.presentation === 'fullScreenModal' ? <OwnWindow>{screen}</OwnWindow> : screen;
        }}
        screenListeners={{ state: ({ data }) => screensOpen(data.state.routes.length) }}>
        <Stack.Screen name="(tabs)" />
        <Stack.Screen
          name="editor"
          options={() => ({ gestureEnabled: false, orientation: 'default', animation: useIntro.getState().opening ? 'none' : 'default' })}
        />
        <Stack.Screen name="cover" options={{ gestureEnabled: false }} />
        <Stack.Screen name="new" options={{ presentation: 'fullScreenModal' }} />
        <Stack.Screen name="welcome" options={{ gestureEnabled: false, animation: 'fade' }} />
        <Stack.Screen name="sign-in" options={{ gestureEnabled: false }} />
        <Stack.Screen name="intro" options={{ gestureEnabled: false, animation: 'fade' }} />
        <Stack.Screen name="intro-record" options={{ gestureEnabled: false }} />
        <Stack.Screen name="scan" options={{ presentation: 'fullScreenModal' }} />
        <Stack.Screen name="link" options={fitted} />
        <Stack.Screen name="add-media" options={sheet(0.72)} />
        <Stack.Screen name="sounds" options={sheet(SOUNDS_HEIGHT)} />
        <Stack.Screen name="versions" options={sheet(0.72)} />
        <Stack.Screen name="timelines" options={fitted} />
        <Stack.Screen name="save-template" options={sheet(0.92)} />
        <Stack.Screen name="report-example" options={fitted} />
        <Stack.Screen name="improve" options={fitted} />
        <Stack.Screen name="sound-sources" options={fitted} />
        <Stack.Screen name="make-sound" options={fitted} />
        <Stack.Screen
          name="report-answer"
          options={({ route }) => ((route.params as { over?: string })?.over === 'sheet' ? { presentation: 'fullScreenModal' } : {})}
        />
        <Stack.Screen name="reels-review" options={{ gestureEnabled: false }} />
        <Stack.Screen name="ai-picker" options={fitted} />
        <Stack.Screen name="ai-agents" options={fitted} />
        <Stack.Screen name="ai-key" options={fitted} />
        <Stack.Screen name="elevenlabs" options={fitted} />
        <Stack.Screen name="dub" options={fitted} />
        <Stack.Screen name="online-speech" options={fitted} />
        <Stack.Screen name="languages" options={sheet(0.92)} />
        <Stack.Screen name="read-aloud" options={sheet(0.92)} />
        <Stack.Screen name="voice-terms" options={fitted} />
        <Stack.Screen name="ai-consent" options={fitted} />
        <Stack.Screen name="style-rule" options={fitted} />
        <Stack.Screen name="team-switch" options={fitted} />
        <Stack.Screen name="team-item" options={fitted} />
        <Stack.Screen name="team-new" options={{ presentation: 'fullScreenModal' }} />
        <Stack.Screen name="team-add" options={{ presentation: 'fullScreenModal' }} />
        <Stack.Screen name="fill-shots" options={{ presentation: 'fullScreenModal' }} />
      </Stack>
      <MenuHost />
      <ActionSheetHost />
      <ColorPickerHost />
      <ModelQuestionHost />
      <MessageHost teamShown={teamShown} />
    </ThemeProvider>
  );
}

/** The screens that lay themselves out on every window. */
const LAID_OUT = ['(tabs)', 'editor', 'cover'];
/** Those that take both pages of two, and those that show something under the controls. */
const USES: Record<string, 'pages' | 'window' | undefined> = {
  new: 'pages',
  'fill-shots': 'pages',
  'reel-trim': 'pages',
  welcome: 'window',
  scan: 'window',
  'intro-record': 'window',
};

const SHEET_RADIUS = 34;
const SOUNDS_HEIGHT = Platform.OS === 'ios' ? 0.96 : 740 / 844;

const sheetSurface: NativeStackNavigationOptions = {
  presentation: 'formSheet',
  sheetGrabberVisible: true,
  sheetCornerRadius: liquidGlass ? undefined : SHEET_RADIUS,
  contentStyle: liquidGlass
    ? { backgroundColor: 'transparent' }
    : {
        backgroundColor: color.panel,
        borderColor: color.rim,
        borderTopWidth: 1,
        borderLeftWidth: 1,
        borderRightWidth: 1,
        borderTopLeftRadius: SHEET_RADIUS,
        borderTopRightRadius: SHEET_RADIUS,
      },
};

const fitted: NativeStackNavigationOptions = { ...sheetSurface, sheetAllowedDetents: 'fitToContents' };

/** The tallest sheet that starts under a status bar at the side, and the one of a window lying down, which has little room. */
const UNDER_STATUS = 0.72;
const LYING = 0.96;

const sheetOf = (height: number): NativeStackNavigationOptions => ({ ...sheetSurface, sheetAllowedDetents: [height] });
