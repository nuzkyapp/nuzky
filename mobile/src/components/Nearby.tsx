import { useRouter } from 'expo-router';
import { Laptop, Play, X } from 'lucide-react-native';
import { useState } from 'react';
import { Image, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import Svg, { Circle, Rect } from 'react-native-svg';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import type { NearbyClash, NearbyProject } from '../../../src/lib/types';
import { useAccount } from '../account';
import { useEngine } from '../engine';
import { amount } from '../errors';
import { Glass } from '../Glass';
import { useRoom, useSides } from '../layout';
import { bring, choose, computerOf, computers, editHere, keepAccount, setCopying, timeLeft, useNearby, useNearbyStatus } from '../nearby';
import { setSettings, useSettings } from '../settings';
import { FIXED_TEXT, LARGE_TEXT, color, font, time } from '../theme';
import { Button } from '../ui';
import { useBack } from '../useBack';
import { Notice } from './Notice';

const clock = (ms: number) => new Date(ms).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });

/** When something was, as "today, 18:42" or "9 Dec". */
function moment(ms: number) {
  const day = (at: number) => new Date(at).setHours(0, 0, 0, 0);
  const days = Math.round((day(Date.now()) - day(ms)) / 86_400_000);
  if (days <= 0) return `today, ${clock(ms)}`;
  if (days === 1) return `yesterday, ${clock(ms)}`;
  return new Date(ms).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
}

/** How far copying is; with `pause`, a button that pauses it. */
function Ring({ value, size = 34, pause }: { value: number; size?: number; pause?: boolean }) {
  const length = 2 * Math.PI * 14;
  return (
    <Svg width={size} height={size} viewBox="0 0 34 34">
      <Circle cx={17} cy={17} r={14} stroke="#ffffff29" strokeWidth={3} fill="none" />
      <Circle
        cx={17}
        cy={17}
        r={14}
        stroke={color.accent}
        strokeWidth={3}
        strokeLinecap="round"
        fill="none"
        strokeDasharray={`${Math.max(0.01, value) * length} ${length}`}
        rotation={-90}
        origin="17, 17"
      />
      {pause && <Rect x={13} y={13} width={2.8} height={8} rx={1} fill={color.fg} />}
      {pause && <Rect x={18.2} y={13} width={2.8} height={8} rx={1} fill={color.fg} />}
    </Svg>
  );
}

/** The person's computer on Home: whether it is here, what copies with it, or how to have one. */
export function ComputerRow() {
  const router = useRouter();
  const status = useNearbyStatus();
  const signedIn = useAccount((s) => s.status?.state === 'signedIn') || status?.signedIn;
  const closed = useSettings((s) => s.computerHintClosed);
  if (!status || !signedIn) return null;
  const computer = computerOf(status);
  if (!computer) {
    if (closed || status.newAccount || !status.signedIn) return null;
    return (
      <View style={[styles.row, styles.hint]}>
        <Laptop size={22} color={color.fg} />
        <View style={styles.words}>
          <Text style={styles.name}>Now sign in on your computer</Text>
          <Text style={styles.detail}>
            Get Nuzky at nuzky.app and sign in with the same account.
          </Text>
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Don't show again"
          hitSlop={13}
          onPress={() => setSettings({ computerHintClosed: true })}>
          <X size={18} color={color.muted} />
        </Pressable>
      </View>
    );
  }
  const { copying, paused, problem } = status;
  const left = copying && !paused ? timeLeft(copying.secondsLeft) : null;
  const clash = status.clashes[0];
  const detail = paused
    ? 'Copying is paused'
    : copying
      ? `Copying ${copying.name || 'a project'}`
      : !computer.here
        ? computer.lastMs
          ? `Not connected. Last seen ${moment(computer.lastMs)}`
          : 'Open Nuzky on it, on the same Wi-Fi'
        : (problem ?? (clash ? `You changed ${clash.name} on both. Choose one` : 'Projects are the same on both'));
  const choosing = !!clash && !paused && !copying && computer.here && !problem;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${computer.name}. ${[detail, left].filter(Boolean).join(', ')}`}
      onPress={() => (choosing ? useNearby.setState({ later: null }) : router.push('/account'))}
      style={styles.row}>
      <Laptop size={22} color={computer.here ? color.fg : color.muted} />
      <View style={styles.words}>
        <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.name}>
          {computer.name}
        </Text>
        <View style={styles.line}>
          <Text numberOfLines={copying && !paused ? 1 : 2} maxFontSizeMultiplier={LARGE_TEXT} style={[styles.detail, styles.shrinks]}>
            {detail}
          </Text>
          {left && (
            <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.detail}>
              , {left}
            </Text>
          )}
        </View>
      </View>
      {(copying || paused) && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={paused ? 'Go on copying' : 'Pause copying'}
          hitSlop={6}
          onPress={() => setCopying(paused)}
          style={styles.stop}>
          {paused ? <Play size={20} color={color.fg} /> : <Ring value={copying ? copying.done / Math.max(1, copying.total) : 0} pause />}
        </Pressable>
      )}
    </Pressable>
  );
}

/** A project that is on the computer only: it comes by itself or with a tap. */
export function ThereCard({ project, width, shape }: { project: NearbyProject; width: number; /** Of its picture, 9:16 without it. */ shape?: number }) {
  const poster = useNearby((s) => s.posters[project.id]);
  const copying = useNearby((s) => (s.status?.copying?.id === project.id ? s.status.copying : null));
  const [wanted, setWanted] = useState(false);
  const here = useNearby((s) => computers(s.status).some((d) => d.here));
  const paused = useNearby((s) => !!s.status?.paused);
  const coming = project.coming || wanted;
  const line = project.newer
    ? 'Update Nuzky'
    : coming && paused
      ? 'Paused'
      : copying
        ? `${Math.floor((copying.done / Math.max(1, copying.total)) * 100)}%`
        : coming
          ? 'Waiting'
          : amount(project.bytes);
  const take = () => {
    if (project.newer)
      return useEngine.setState({
        info: 'A newer Nuzky saved this project. Update Nuzky on this phone to open it.',
        offer: null,
        infoStays: false,
      });
    if (!here)
      return useEngine.setState({
        info: `It is on ${project.device}. Open Nuzky there, on the same Wi-Fi, to bring it here.`,
        offer: null,
        infoStays: false,
      });
    setWanted(true);
    bring(project.id);
  };
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${project.name}, on ${project.device}, ${line}`}
      onPress={coming ? undefined : take}
      style={[styles.card, { width }]}>
      <View style={[styles.thumb, !!shape && { aspectRatio: shape }]}>
        {poster && <Image source={{ uri: poster }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
        <View style={styles.veil}>
          {copying ? <Ring value={copying.done / Math.max(1, copying.total)} size={42} /> : <Laptop size={24} color={color.fg} />}
        </View>
        {project.durationUs > 0 && (
          <View style={styles.duration}>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.durationLabel}>
              {time(project.durationUs)}
            </Text>
          </View>
        )}
      </View>
      <View style={styles.caption}>
        <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.cardName}>
          {project.name}
        </Text>
        <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.cardLine}>
          {line}
        </Text>
      </View>
    </Pressable>
  );
}

/** The project was cut on both devices while they were apart: the person chooses which one goes on. */
export function ClashNotice({ bottom }: { bottom: number }) {
  const clash = useNearby((s) => s.status?.clashes[0]);
  const later = useNearby((s) => s.later);
  const crashed = useEngine((s) => s.crashed);
  if (!clash || later === clash.id || crashed) return null;
  return <Choice key={clash.id} clash={clash} bottom={bottom} onLater={() => useNearby.setState({ later: clash.id })} />;
}

function Choice({ clash, bottom, onLater }: { clash: NearbyClash; bottom: number; onLater: () => void }) {
  const insets = useSafeAreaInsets();
  const room = useRoom();
  const page = useSides();
  const mineNewer = clash.mine.modifiedMs >= clash.theirs.modifiedMs;
  const [mine, setMine] = useState(mineNewer);
  useBack(() => {
    onLater();
    return true;
  });
  const poster = useEngine((s) => s.projects?.find((p) => p.path.split('/').pop() === clash.path.split('/').pop())?.poster);
  const theirs = useNearby((s) => s.posters[clash.id]);
  const sides = [
    { own: true, newer: mineNewer, name: 'This phone', at: clash.mine, uri: poster ? `file://${poster}` : undefined },
    { own: false, newer: !mineNewer, name: clash.device, at: clash.theirs, uri: theirs },
  ].map((side) => ({ ...side, when: side.newer ? `Newer, ${moment(side.at.modifiedMs)}` : moment(side.at.modifiedMs) }));
  return (
    <>
      <View style={styles.dim} />
      <View accessibilityViewIsModal style={[styles.wrap, { bottom, left: 12 + page.left, right: 12 + page.right }]} pointerEvents="box-none">
        <Glass radius={20} fill style={styles.sheet}>
          <View style={[styles.inner, { maxHeight: room.height - bottom - insets.top - 12 }]}>
            <ScrollView alwaysBounceVertical={false} style={styles.scroll} contentContainerStyle={styles.scrolled}>
              <Text accessibilityRole="header" maxFontSizeMultiplier={LARGE_TEXT} style={styles.title}>
                You changed {clash.name} on both
              </Text>
              <Text style={styles.text}>Choose which one to keep editing. The other one stays in Versions on its device.</Text>
              <View accessibilityRole="radiogroup" style={styles.sides}>
                {sides.map((side) => (
                  <Pressable
                    key={side.name}
                    accessibilityRole="radio"
                    accessibilityState={{ checked: mine === side.own }}
                    accessibilityLabel={`${side.name}, ${time(side.at.durationUs)}, ${side.when}`}
                    onPress={() => setMine(side.own)}
                    style={[styles.side, mine === side.own && styles.sideOn]}>
                    <View style={styles.picture}>
                      {side.uri && <Image source={{ uri: side.uri }} style={StyleSheet.absoluteFill} resizeMode="cover" />}
                      <View style={styles.duration}>
                        <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.durationLabel}>
                          {time(side.at.durationUs)}
                        </Text>
                      </View>
                    </View>
                    <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.sideName}>
                      {side.name}
                    </Text>
                    <Text numberOfLines={2} maxFontSizeMultiplier={LARGE_TEXT} style={styles.sideWhen}>
                      {side.when}
                    </Text>
                  </Pressable>
                ))}
              </View>
            </ScrollView>
            <Button label={mine ? "Use this phone's version" : "Use the computer's version"} onPress={() => choose(clash.id, mine)} />
            <Button kind="raised" label="Not now" onPress={onLater} />
          </View>
        </Glass>
      </View>
    </>
  );
}

/** The account was made just now and nothing else is signed in to it: perhaps the person has another one on their
 * computer, which their projects would never meet. */
export function NewAccountNotice({ bottom }: { bottom: number }) {
  const router = useRouter();
  const fresh = useNearby((s) => s.status?.newAccount);
  const crashed = useEngine((s) => s.crashed);
  if (!fresh || crashed) return null;
  return (
    <Notice
      asks
      Icon={Laptop}
      title="This is a new account"
      text="If you use Nuzky on your computer, sign in with the same account."
      action="Scan the code on my computer"
      onAction={() => router.push('/scan')}
      more={{ label: 'Keep this account', onPress: keepAccount }}
      bottom={bottom}
    />
  );
}

/** Over the editor while the computer edits its project. */
export function ElsewhereNotice({ onLeave }: { onLeave: () => void }) {
  const device = useEngine((s) => s.snapshot?.elsewhere);
  const insets = useSafeAreaInsets();
  if (!device) return null;
  return (
    <Notice
      asks
      Icon={Laptop}
      title={`You're editing this on ${device}`}
      text={`Edit here, and ${device} only shows the project. Nothing is lost.`}
      action="Edit here"
      onAction={editHere}
      onClose={onLeave}
      bottom={Math.max(28, insets.bottom)}
    />
  );
}

const styles = StyleSheet.create({
  row: {
    minHeight: 60,
    borderRadius: 18,
    backgroundColor: color.panel,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 14,
    paddingVertical: 10,
    paddingHorizontal: 16,
  },
  hint: { alignItems: 'flex-start', paddingVertical: 16 },
  words: { flex: 1, gap: 2 },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, fontVariant: ['tabular-nums'] },
  line: { flexDirection: 'row' },
  shrinks: { flexShrink: 1 },
  stop: { width: 44, height: 44, marginRight: -6, alignItems: 'center', justifyContent: 'center' },
  card: { gap: 6 },
  thumb: {
    aspectRatio: 9 / 16,
    borderRadius: 14,
    overflow: 'hidden',
    backgroundColor: color.raised,
    padding: 6,
    justifyContent: 'flex-end',
    alignItems: 'flex-end',
  },
  veil: { ...StyleSheet.absoluteFill, backgroundColor: '#0000009e', alignItems: 'center', justifyContent: 'center' },
  duration: { borderRadius: 6, paddingVertical: 2, paddingHorizontal: 6, backgroundColor: '#000000a0' },
  durationLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 11, fontVariant: ['tabular-nums'] },
  caption: { gap: 1 },
  cardName: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  cardLine: { color: color.muted, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  dim: { ...StyleSheet.absoluteFill, backgroundColor: '#00000099' },
  wrap: { position: 'absolute', alignItems: 'center' },
  sheet: { width: '100%', maxWidth: 440 },
  inner: { padding: 20, gap: 14, borderRadius: 20, backgroundColor: '#18181bf0' },
  scroll: { flexGrow: 0 },
  scrolled: { gap: 14 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 19 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21, marginTop: -6 },
  sides: { flexDirection: 'row', gap: 10 },
  side: {
    width: 0,
    minWidth: 0,
    flexGrow: 1,
    borderRadius: 14,
    padding: 8,
    backgroundColor: color.raised,
    borderWidth: 2,
    borderColor: 'transparent',
  },
  sideOn: { borderColor: color.accent },
  picture: {
    height: 150,
    borderRadius: 8,
    overflow: 'hidden',
    backgroundColor: color.panel,
    justifyContent: 'flex-end',
    alignItems: 'flex-end',
    padding: 6,
  },
  sideName: { color: color.fg, fontFamily: font.semibold, fontSize: 14, marginTop: 8, marginHorizontal: 2 },
  sideWhen: { color: color.muted, fontFamily: font.regular, fontSize: 13, marginTop: 1, marginHorizontal: 2 },
});
