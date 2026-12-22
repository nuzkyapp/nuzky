import { ChevronDown, ChevronUp, ListChecks, type LucideIcon } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { restackEdit } from '../../../../src/lib/project';
import { edit, message, useEngine } from '../../engine';
import { sayWhy } from '../../Messages';
import { color, font } from '../../theme';
import type { Project, Track } from '../../types';
import { Toggle } from '../../ui';
import { pickTracks } from '../clipActions';
import { useEditor, useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/** The track the selected clip is on: whether it shows, plays and is cut with the video, its place among the layers, and all its clips. */
export function TrackPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { track, clip, kind } = item;
  const change = (patch: Partial<Pick<Track, 'hidden' | 'muted' | 'keepInPlace'>>) =>
    edit([{ type: 'updateTrack', trackId: track.id, ...patch }]).catch(fail);
  const adjusting = track.clips.every((c) => c.content.type === 'adjustment');
  const row = (label: string, value: boolean, onChange: (on: boolean) => void) => (
    <View style={styles.row}>
      <Text style={styles.label}>{label}</Text>
      <Toggle label={label} value={value} disabled={!!lock} onChange={onChange} />
    </View>
  );
  const layer = (up: boolean) => {
    const cmd = restackEdit(project, track, [clip.id], up);
    const why = lock ?? (cmd ? null : up ? 'This is the top layer already.' : 'Nothing goes under the main video.');
    const move = () =>
      cmd &&
      edit([cmd])
        .then((done) => {
          const moved = done.project.tracks.find((t) => t.clips.some((c) => c.id === clip.id));
          if (moved) useEditor.setState({ selection: { trackId: moved.id, clipId: clip.id } });
        })
        .catch(fail);
    return <Action Icon={up ? ChevronUp : ChevronDown} label={up ? 'Layer up' : 'Layer down'} why={why} onPress={move} />;
  };
  const count = track.clips.length;
  return (
    <ToolPanel title={track.name || 'Track'} detail={`${count} ${count === 1 ? 'clip' : 'clips'}`}>
      {track.kind !== 'audio' && row('Hide', track.hidden, (hidden) => change({ hidden }))}
      {track.kind !== 'text' && !adjusting && row('Mute', track.muted, (muted) => change({ muted }))}
      {track.kind === 'audio' && row('Keep in place while cutting', track.keepInPlace, (keepInPlace) => change({ keepInPlace }))}
      <View style={styles.actions}>
        {(kind === 'overlay' || kind === 'text') && layer(true)}
        {(kind === 'overlay' || kind === 'text') && layer(false)}
        <Action Icon={ListChecks} label="Select all" why={null} onPress={() => pickTracks(project, [clip.id])} />
      </View>
    </ToolPanel>
  );
}

function Action({ Icon, label, why, onPress }: { Icon: LucideIcon; label: string; why: string | null; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityHint={why ?? undefined}
      accessibilityState={{ disabled: !!why }}
      onPress={() => (why ? sayWhy(why) : onPress())}
      style={[styles.action, why && styles.off]}>
      <Icon size={16} color={color.fg} />
      <Text numberOfLines={1} style={styles.actionLabel}>
        {label}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  row: { height: 32, flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  label: { color: color.fg, fontFamily: font.regular, fontSize: 14, marginLeft: 2 },
  actions: { flexDirection: 'row', gap: 8, paddingTop: 4 },
  action: {
    flex: 1,
    height: 44,
    borderRadius: 22,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: color.raised,
  },
  actionLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  off: { opacity: 0.35 },
});
