import { usePathname } from 'expo-router';
import { CircleAlert, Info, X } from 'lucide-react-native';
import { useEffect, type ReactNode } from 'react';
import { Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { FullWindowOverlay } from 'react-native-screens';

import { useEngine, type Offer } from './engine';
import { OwnWindow, useSides, useWhole } from './layout';
import { useKeyboardHeight } from './phone';
import { color, font } from './theme';
import type { Snapshot } from './types';

const SHOWN_MS = 5000;
/** With something to press, long enough to read it and decide. */
const OFFERED_MS = 10_000;
/** How far messages stay from the screen's sides, and the widest one. */
const SIDE = 16;
const WIDEST = 440;
/** Over what stands at the bottom: the edge or the keyboard, and the tab bar or a screen's buttons. */
const GAP = 16;
const BAR = 74;

/** Tells the user what happened or why something cannot happen now, over any screen or sheet, with what can be done
 * about it, such as Undo. */
export const say = (text: string, offer: Offer | null = null) => useEngine.setState({ info: text, offer, infoStays: false });

const forget = () => useEngine.setState({ info: null, offer: null, infoStays: false });

let screens = 1;

/** Told how many screens lie over one another. An Undo goes as another screen opens over the one it was offered on, where
 * it would lie over that screen's own controls. */
export function screensOpen(count: number) {
  if (count > screens && useEngine.getState().offer?.label === 'Undo') forget();
  screens = count;
}

type Snapshots = { snapshot: Snapshot | null };

/** Lets the message `text` go once `over` says so. */
function forgetOnce(text: string, over: (now: Snapshots, before: Snapshots) => boolean) {
  const stop = useEngine.subscribe((now, before) => {
    if (now.info !== text) return stop();
    if (over(now, before)) forget();
  });
}

/** Says why something cannot happen now, until the project changes, as it may be possible then. */
export function sayWhy(why: string) {
  say(why);
  forgetOnce(why, ({ snapshot }, before) => snapshot !== before.snapshot && !snapshot?.openRunLabel);
}

/** Says what an edit did, until the project is no longer as the edit left it (`done`): Undo or another edit may have made
 * it untrue. */
export function sayDone(text: string, done: Pick<Snapshot, 'revision' | 'sessionEpoch'>, offer: Offer | null = null) {
  say(text, offer);
  forgetOnce(text, ({ snapshot }) => snapshot?.sessionEpoch !== done.sessionEpoch || snapshot.revision > done.revision);
}

/** The sheets of a team, which leave the top of the screen free. */
const SHEETS = ['/team-item', '/team-switch', '/team-report'];

/**
 * How far from the bottom messages stand on a screen of a team, whose heading, switcher and ways to add are at the top;
 * null where they stand under the bar, as in the rest of the app.
 */
function useBottom(teamShown: boolean): number | null {
  const path = usePathname();
  const insets = useSafeAreaInsets();
  const keyboard = useKeyboardHeight();
  const tab = path === '/style' && teamShown;
  if (!tab && path !== '/templates' && (!path.startsWith('/team-') || SHEETS.includes(path))) return null;
  if (keyboard > 0) return keyboard + GAP;
  const bar = tab || path === '/team-new' || path === '/team-add';
  return Math.max(insets.bottom, GAP) + (bar ? BAR : 0);
}

/** The app's messages, over every screen and sheet: they go by themselves unless they tell of a state that lasts. */
export function MessageHost({ teamShown = false }: { /** Home shows a team, whose screen then stands in the place of Style. */ teamShown?: boolean }) {
  const error = useEngine((s) => s.error);
  const info = useEngine((s) => s.info);
  const offer = useEngine((s) => s.offer);
  const stays = useEngine((s) => s.infoStays);
  const lasting = useEngine((s) => s.saveFailed || (!!s.error && s.error === s.previewError));
  useEffect(() => {
    if (!error || lasting) return;
    const timer = setTimeout(() => useEngine.setState((s) => (s.error === error ? { error: null } : {})), SHOWN_MS);
    return () => clearTimeout(timer);
  }, [error, lasting]);
  useEffect(() => {
    if (!info || stays) return;
    const timer = setTimeout(forget, offer ? OFFERED_MS : SHOWN_MS);
    return () => clearTimeout(timer);
  }, [info, offer, stays]);
  if (!error && !info) return null;
  const messages = (
    <Messages teamShown={teamShown}>
      {(maxWidth) => (
        <>
          {error && <Message key={error} text={error} maxWidth={maxWidth} failed onClose={() => useEngine.setState({ error: null })} />}
          {info && <Message key={info} text={info} maxWidth={maxWidth} offer={offer} onClose={forget} />}
        </>
      )}
    </Messages>
  );
  if (Platform.OS !== 'ios') return messages;
  return (
    <FullWindowOverlay unstable_accessibilityContainerViewIsModal={false}>
      <OwnWindow>{messages}</OwnWindow>
    </FullWindowOverlay>
  );
}

/** Where messages stand in the window, and how wide one may be. */
function Messages({ teamShown, children }: { teamShown: boolean; children: (maxWidth: number) => ReactNode }) {
  const insets = useSafeAreaInsets();
  const { width } = useWhole();
  const sides = useSides();
  const left = Math.max(insets.left, sides.left) + SIDE;
  const right = Math.max(insets.right, sides.right) + SIDE;
  const bottom = useBottom(teamShown);
  // Yoga measures a centred row by its own limit alone, so the limit is the room there is.
  const maxWidth = Math.min(WIDEST, width - left - right);
  return (
    <View pointerEvents="box-none" style={[styles.host, { ...(bottom === null ? { top: insets.top + 50 } : { bottom }), left, right }]}>
      {children(maxWidth)}
    </View>
  );
}

function Message({
  text,
  maxWidth,
  failed,
  offer,
  onClose,
}: {
  text: string;
  maxWidth: number;
  failed?: boolean;
  offer?: Offer | null;
  onClose: () => void;
}) {
  const Icon = failed ? CircleAlert : Info;
  return (
    <View style={[styles.message, failed && styles.failed, { maxWidth }]}>
      <Pressable
        accessibilityRole="alert"
        accessibilityLiveRegion="polite"
        accessibilityHint="Dismisses the message"
        onPress={onClose}
        style={styles.body}>
        <Icon size={18} color={failed ? color.danger : color.muted} />
        <Text style={styles.text}>{text}</Text>
        {!offer && <X size={16} color={color.muted} />}
      </Pressable>
      {offer && (
        <Pressable
          accessibilityRole="button"
          onPress={() => {
            onClose();
            offer.run();
          }}
          style={styles.offer}>
          <Text style={styles.offerLabel}>{offer.label}</Text>
        </Pressable>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  host: { position: 'absolute', alignItems: 'center', gap: 8 },
  message: {
    flexDirection: 'row',
    alignItems: 'center',
    borderRadius: 14,
    borderWidth: 1,
    borderColor: color.rim,
    backgroundColor: color.raised,
  },
  failed: { borderColor: '#ff453a8c' },
  body: { flexShrink: 1, flexDirection: 'row', alignItems: 'center', gap: 10, padding: 12 },
  text: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 13, lineHeight: 18 },
  offer: { minHeight: 44, justifyContent: 'center', paddingHorizontal: 14 },
  offerLabel: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
});
