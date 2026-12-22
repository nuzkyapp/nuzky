import { Minimize2, Pause, Play } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { PixelRatio, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useAi } from '../ai';
import { Preview, call, useEngine } from '../engine';
import { Glass } from '../Glass';
import { color, font, time } from '../theme';
import type { Project } from '../types';
import { placeCanvas } from './layers';
import { RunPill } from './panels/Ai';
import { Slider } from './panels/Slider';
import { togglePlay } from './playback';
import { MuteButton, SafeZone, SafeZoneButton, SpeedButton } from './PreviewButtons';

/** The video alone on black, with play and a scrubber, its sound, speed and safe zone, and Stop while the AI edits it; it
 * turns with the phone. */
export function FullScreen({ project, durationUs, onClose }: { project: Project; durationUs: number; onClose: () => void }) {
  const insets = useSafeAreaInsets();
  const transport = useEngine((s) => s.transport);
  const run = useEngine((s) => s.snapshot?.openRunLabel);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const { cw, ch, k, ox, oy } = placeCanvas(project, box);
  useEffect(() => {
    useAi.setState({ covered: true });
    return () => useAi.setState({ covered: false });
  }, []);
  const seek = (fraction: number) => {
    const tUs = Math.round(fraction * durationUs);
    useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
    call('seek', { tUs }).catch(() => {});
  };
  return (
    <View accessibilityViewIsModal style={styles.screen}>
      <View
        style={StyleSheet.absoluteFill}
        onLayout={(e) => {
          const { width, height } = e.nativeEvent.layout;
          setBox({ width, height });
          const pixels = PixelRatio.get();
          call('view', { width: Math.round(width * pixels), height: Math.round(height * pixels) }).catch(() => {});
        }}>
        <Preview style={StyleSheet.absoluteFill} />
        <View pointerEvents="none" style={[styles.over, { left: ox, top: oy, width: cw * k, height: ch * k }]}>
          <SafeZone project={project} />
        </View>
      </View>
      <View style={[styles.top, { top: insets.top + 8, right: insets.right + 16 }]}>
        <SafeZoneButton project={project} size={44} />
        <SpeedButton size={44} />
        <MuteButton size={44} />
        <Glass radius={22} solid="#1c1c20b8">
          <Pressable accessibilityRole="button" accessibilityLabel="Exit full screen" onPress={onClose} style={styles.round}>
            <Minimize2 size={18} color={color.fg} />
          </Pressable>
        </Glass>
      </View>
      {run && (
        <View pointerEvents="box-none" style={[styles.run, { bottom: Math.max(insets.bottom, 16) + 44 }]}>
          <RunPill label={run} />
        </View>
      )}
      <View style={[styles.controls, { left: insets.left + 16, right: insets.right + 16, bottom: Math.max(insets.bottom, 16) }]}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={transport.playing ? 'Pause' : 'Play'}
          onPress={() => togglePlay()}
          style={styles.play}>
          {transport.playing ? <Pause size={20} color="#000" fill="#000" /> : <Play size={20} color="#000" />}
        </Pressable>
        <View style={styles.bar}>
          <Text style={styles.time}>{time(transport.tUs)}</Text>
          <View style={styles.scrub}>
            <Slider
              label="Playhead"
              knob={16}
              value={durationUs ? transport.tUs / durationUs : 0}
              text={time(transport.tUs)}
              onChange={(v) => {
                useEngine.setState({ scrubbing: true });
                if (transport.playing) call('pause');
                seek(v);
              }}
              onDone={(v) => {
                seek(v);
                useEngine.setState({ scrubbing: false });
              }}
            />
          </View>
          <Text style={styles.time}>{time(durationUs)}</Text>
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { ...StyleSheet.absoluteFill, backgroundColor: '#000' },
  over: { position: 'absolute' },
  top: { position: 'absolute', flexDirection: 'row', gap: 8 },
  round: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  run: { position: 'absolute', left: 0, right: 0 },
  controls: { position: 'absolute', flexDirection: 'row', alignItems: 'center', gap: 12 },
  play: { width: 44, height: 44, borderRadius: 22, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  time: { color: color.fg, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  scrub: { flex: 1 },
  bar: {
    flex: 1,
    height: 44,
    borderRadius: 22,
    paddingHorizontal: 16,
    gap: 12,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: '#1c1c20b8',
  },
});
