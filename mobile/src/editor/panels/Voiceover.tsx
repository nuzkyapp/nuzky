import { Mic, Plus, Square, TriangleAlert } from 'lucide-react-native';
import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { Keyboard, Linking, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';

import { MIC_ADVICE } from '../../../../src/lib/soundPlace';
import { edit, message, useEngine, useMic } from '../../engine';
import { useRoom, useWhole } from '../../layout';
import { color, field, font, timecode } from '../../theme';
import type { Project } from '../../types';
import { Button } from '../../ui';
import { KeyboardRoom } from '../parts';
import { openPanel, useEditor, useLock, usePanelSlot } from '../state';
import { ToolPanel } from '../ToolPanel';
import { cancelCountdown, recordReason, reopenVoiceover, startCountdown, stopVoiceover, useVoiceover } from '../voiceover';

/** The meter spans -60 to 0 dBFS; the mark at -12 dBFS is where a voice's loudest moments should land. */
const share = (db: number) => Math.max(0, Math.min(1, (db + 60) / 60));

/** The microphone's level, drawn on its own as it changes 20 times a second, and what to change, on a line that keeps
 * its place so the script never moves. */
function Meter() {
  const level = useMic((s) => s.level);
  const warning = level?.warning ?? null;
  const fill = warning === 'loud' ? color.danger : warning ? color.warn : color.ok;
  return (
    <View style={styles.meter}>
      <View
        accessible
        accessibilityRole="progressbar"
        accessibilityLabel="Microphone level"
        accessibilityValue={{ text: level ? `${Math.round(level.peakDb)} dB` : 'No sound yet' }}
        style={styles.track}>
        <View style={[styles.level, { width: `${share(level?.peakDb ?? -60) * 100}%`, backgroundColor: fill }]} />
        <View style={[styles.mark, { left: `${share(-12) * 100}%` }]} />
      </View>
      <View accessibilityLiveRegion="polite" style={styles.advice}>
        {warning && (
          <>
            <TriangleAlert size={14} color={fill} />
            <Text style={styles.adviceText}>{MIC_ADVICE[warning]}</Text>
          </>
        )}
      </View>
    </View>
  );
}

/** How tall the script is: in a slot it takes what the rest of the panel leaves. */
function useWordsHeight() {
  const slot = usePanelSlot();
  return slot ? Math.max(LEAST_WORDS, slot.height - AROUND_WORDS) : WORDS;
}

let focuses = 0;

/** The project's script. While it is typed in, the field shows what was typed, not the confirmed project, which arrives a
 * moment later and would move the caret; each visit is one undo step. */
function Script({ script, locked, onTyping }: { script: string; locked: boolean; onTyping: (on: boolean) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const pending = useRef<{ text: string; key: string; timer: ReturnType<typeof setTimeout> } | null>(null);
  const key = useRef('');
  const height = useWordsHeight();
  const flush = () => {
    if (!pending.current) return;
    const { text, key, timer } = pending.current;
    clearTimeout(timer);
    pending.current = null;
    edit([{ type: 'setScript', text }], key).catch((e) => useEngine.setState({ error: message(e) }));
  };
  const latest = useRef(flush);
  latest.current = flush;
  const ended = useRef(onTyping);
  ended.current = onTyping;
  // A phone that opens or closes swaps the field without a blur.
  useEffect(
    () => () => {
      latest.current();
      ended.current(false);
    },
    [],
  );
  return (
    <TextInput
      multiline
      accessibilityLabel="Script"
      placeholder="Paste or write what you'll say"
      placeholderTextColor={color.muted}
      value={draft ?? script}
      editable={!locked}
      onFocus={() => {
        key.current = `script:${++focuses}`;
        setDraft(script);
        onTyping(true);
      }}
      onChangeText={(text) => {
        setDraft(text);
        if (pending.current) clearTimeout(pending.current.timer);
        pending.current = { text, key: key.current, timer: setTimeout(() => latest.current(), 400) };
      }}
      onBlur={() => {
        flush();
        setDraft(null);
        onTyping(false);
      }}
      selectionColor={color.accent}
      style={[{ height }, styles.field, locked && styles.off]}
    />
  );
}

const NO_SCRIPT = 'No script. Say what you like while the video plays.';

/** The script stands beside the video while the take runs, and not in the panel. */
export const ScriptBeside = createContext(false);

/** The script large beside the video, to read from a phone that stands on a table. */
export function ScriptToRead({ script }: { script: string }) {
  return (
    <ScrollView style={styles.beside} contentContainerStyle={styles.besideInside} accessibilityLabel="Script">
      <Text style={[styles.large, !script && styles.empty]}>{script || NO_SCRIPT}</Text>
    </ScrollView>
  );
}

/**
 * Record voiceover: the microphone's meter, the script, and Record, which counts down and records from the playhead while
 * the video plays without its sound. Stop puts the take on the timeline where it started.
 */
export function VoiceoverTool({ project }: { project: Project }) {
  const lock = useLock();
  const state = useVoiceover();
  const { phase, microphone, error, denied, startUs, unsaved, typing } = state;
  const tUs = useEngine((s) => s.transport.tUs);
  const recordedUs = useMic((s) => s.level?.recordedUs ?? 0);
  const recording = phase === 'recording' || phase === 'stopping';
  const reading = recording || phase === 'countdown';
  const stopping = phase === 'stopping';
  const script = project.script ?? '';
  const beside = useContext(ScriptBeside);
  const height = useWordsHeight();

  const detail = recording ? timecode(recordedUs) : phase === 'countdown' ? timecode(startUs) : (microphone ?? undefined);
  const footer =
    unsaved && !recording ? (
      <>
        <Text style={styles.note}>
          {lock ? 'Your take is not on the timeline yet. Add it once the AI is done editing.' : 'Your take is not on the timeline yet.'}
        </Text>
        <View style={styles.buttons}>
          <Button Icon={Plus} label="Add to timeline" height={48} reason={lock} onPress={() => stopVoiceover(true)} style={styles.main} />
          <Button label="Discard" kind="raised" height={48} onPress={() => stopVoiceover(false)} />
        </View>
      </>
    ) : recording ? (
      <View style={styles.buttons}>
        <Button Icon={Square} label="Stop" height={48} disabled={stopping} onPress={() => stopVoiceover(true)} style={styles.main} />
        <Button label="Discard" kind="raised" height={48} disabled={stopping} onPress={() => stopVoiceover(false)} />
      </View>
    ) : phase === 'countdown' ? (
      <Button label="Cancel" kind="raised" height={48} onPress={cancelCountdown} />
    ) : error ? (
      <Button
        label={denied ? 'Open Settings' : 'Try again'}
        kind="raised"
        height={48}
        onPress={() => (denied ? Linking.openSettings() : reopenVoiceover())}
      />
    ) : (
      <Button
        Icon={Mic}
        label={`Record from ${timecode(tUs)}`}
        height={48}
        reason={lock ?? recordReason(project, tUs, state)}
        onPress={startCountdown}
      />
    );

  return (
    <ToolPanel
      dock
      mono={reading}
      title={recording ? 'Recording' : 'Voiceover'}
      detail={detail}
      done={!reading}
      onClose={() => (typing ? Keyboard.dismiss() : openPanel(null))}>
      {!typing &&
        (error && !recording ? (
          <View accessibilityRole="alert" style={styles.error}>
            <TriangleAlert size={14} color={color.danger} />
            <Text style={styles.adviceText}>{error}</Text>
          </View>
        ) : (
          <Meter />
        ))}
      {reading && beside ? null : reading ? (
        <ScrollView style={[styles.words, { height }]} contentContainerStyle={styles.readInside} accessibilityLabel="Script">
          <Text style={[styles.read, !script && styles.empty]}>{script || NO_SCRIPT}</Text>
        </ScrollView>
      ) : (
        <Script script={script} locked={!!lock} onTyping={(on) => useVoiceover.setState({ typing: on })} />
      )}
      {!typing && footer}
      <KeyboardRoom />
    </ToolPanel>
  );
}

/** While the countdown and the take run nothing but the voiceover's panel can be touched, as a moved playhead or clip
 * would put the voice out of time; it shows 3, 2, 1 over the video, or with `quiet` only guards. While the script is
 * typed, a tap beside the panel closes the keyboard, which covers Record. */
export function VoiceoverGuard({ quiet, over }: { quiet?: boolean; /** It lies over the video alone. */ over?: boolean }) {
  const phase = useVoiceover((s) => s.phase);
  const count = useVoiceover((s) => s.count);
  const window = useRoom();
  const panel = useEditor((s) => s.covered);
  const covered = over ? 0 : window.width > window.height ? SIDE_LANES : panel;
  const typing = useVoiceover((s) => s.typing);
  if (typing) return <Pressable accessibilityLabel="Close the keyboard" onPress={Keyboard.dismiss} style={styles.guard} />;
  if (phase !== 'countdown' && phase !== 'recording' && phase !== 'stopping') return null;
  return (
    <View onStartShouldSetResponder={() => true} style={[styles.guard, { paddingBottom: covered }]}>
      {phase === 'countdown' && !quiet && (
        <View
          accessibilityRole="timer"
          accessibilityLiveRegion="assertive"
          accessibilityLabel={`Recording in ${count}`}
          style={styles.count}>
          <Text style={styles.number}>{count}</Text>
        </View>
      )}
    </View>
  );
}

/** The take growing up to the playhead, over the lanes of the timeline, `pxPerSecond` wide per second. */
export function RecordingClip({ playhead, bottom, pxPerSecond, strip }: { playhead: number; bottom: number; pxPerSecond: number; strip: boolean }) {
  const { layout, insets } = useWhole();
  /** Beside the edge with the controls and in a tall window the lanes reach the bottom, where the home indicator is. */
  const clear = layout === 'phone' || strip ? bottom : Math.max(bottom, insets.bottom - 8);
  const on = useVoiceover((s) => s.phase === 'recording' || s.phase === 'stopping');
  const recordedUs = useMic((s) => s.level?.recordedUs ?? 0);
  if (!on) return null;
  const width = Math.max(4, Math.min(playhead, (recordedUs / 1e6) * pxPerSecond));
  return (
    <View pointerEvents="none" style={[styles.take, { left: playhead - width, bottom: clear + 8, width }]}>
      {width > 60 && <Text style={styles.takeLabel}>Voiceover</Text>}
    </View>
  );
}

const WORDS = 116;
const LEAST_WORDS = 44;
/** The head, the meter and Record around the script. */
const AROUND_WORDS = 166;
/** The lanes and the row with Play under the video with the phone held sideways, where the panel stands beside it. */
const SIDE_LANES = 172;

const styles = StyleSheet.create({
  meter: { gap: 6 },
  track: { height: 6, borderRadius: 3, backgroundColor: '#ffffff14', overflow: 'hidden' },
  level: { position: 'absolute', left: 0, top: 0, bottom: 0, borderRadius: 3 },
  mark: { position: 'absolute', top: 0, bottom: 0, width: 1, backgroundColor: '#ffffff59' },
  advice: { height: 18, flexDirection: 'row', alignItems: 'center', gap: 6 },
  adviceText: { flexShrink: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  error: { minHeight: 30, flexDirection: 'row', alignItems: 'center', gap: 6 },
  words: { flexGrow: 0 },
  field: {
    ...field.box,
    paddingHorizontal: 12,
    paddingVertical: 10,
    color: color.fg,
    fontFamily: font.regular,
    fontSize: 15,
    lineHeight: 22,
    textAlignVertical: 'top',
  },
  readInside: { paddingBottom: 24 },
  read: { color: color.fg, fontFamily: font.regular, fontSize: 19, lineHeight: 30 },
  beside: { flex: 1 },
  besideInside: { paddingVertical: 16 },
  large: { color: color.fg, fontFamily: font.semibold, fontSize: 28, lineHeight: 36 },
  empty: { color: color.muted },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  buttons: { flexDirection: 'row', gap: 8 },
  main: { flex: 1 },
  off: { opacity: 0.4 },
  guard: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center' },
  count: { width: 140, height: 140, borderRadius: 70, backgroundColor: '#000000a0', alignItems: 'center', justifyContent: 'center' },
  number: { color: color.fg, fontFamily: font.monoSemibold, fontSize: 72 },
  take: { position: 'absolute', height: 30, borderRadius: 6, backgroundColor: color.danger, justifyContent: 'center', overflow: 'hidden' },
  takeLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 10, paddingHorizontal: 8 },
});
