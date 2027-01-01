import { ChevronDown, ChevronUp, ListChecks, type LucideIcon } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { restackEdit } from '../../../../src/lib/project';
import { edit, fail } from '../../engine';
import { sayDone, sayWhy } from '../../Messages';
import { color, font } from '../../theme';
import type { Project, Track } from '../../types';
import { pickTracks, undoOffer } from '../clipActions';
import { Switch } from '../controls';
import { isCaptionTrack, select, useEditor, useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';

/** The track the selected clip is on: whether it shows, plays, can be changed and is cut with the video, its place among the layers, and all its clips. */
export function TrackPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { track, clip, kind } = item;
  const change = (patch: Partial<Pick<Track, 'hidden' | 'muted' | 'keepInPlace'>>) =>
    edit([{ type: 'updateTrack', trackId: track.id, ...patch }]).catch(fail);
  /** A locked track's clips do not select, so locking lets go of this one. */
  const setLocked = (locked: boolean) =>
    edit([{ type: 'updateTrack', trackId: track.id, locked }])
      .then((done) => {
        if (!locked) return;
        select(null);
        const name = isCaptionTrack(track) ? 'Captions' : track.name || 'The track';
        sayDone(`${name} locked. Tap one of its clips to unlock it.`, done, undoOffer(done));
      })
      .catch(fail);
  const adjusting = track.clips.every((c) => c.content.type === 'adjustment');
  const row = (label: string, value: boolean, onChange: (on: boolean) => void) => <Switch label={label} on={[value]} onChange={onChange} />;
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
      {row('Lock', !!track.locked, setLocked)}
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
