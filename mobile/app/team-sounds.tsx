import { useLocalSearchParams, useRouter } from 'expo-router';
import { Plus } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { StyleSheet, View } from 'react-native';

import type { SoundKind } from '../../src/lib/types';
import { SoundRow, type SoundItem } from '../src/components/SoundRow';
import { stopSound } from '../src/editor/panels/Sound';
import { fail, startJob, useEngine } from '../src/engine';
import { teams } from '../src/teams';
import { Empty, TeamScreen, useTeam, useTeamItems } from '../src/team/parts';
import { sharedId, sharedSounds } from '../src/team/sounds';
import { GlassButton, Segmented } from '../src/ui';

/** The music and the sound effects a team shares, to listen to and to manage. */
export default function TeamSounds() {
  const router = useRouter();
  const { team: id } = useLocalSearchParams<{ team: string }>();
  const team = useTeam(id);
  const items = useTeamItems(id);
  const [kind, setKind] = useState<SoundKind>('music');
  const [playing, setPlaying] = useState<{ id: string; job: string } | null>(null);
  const job = useEngine((s) => (playing ? s.jobs[playing.job] : undefined));
  useEffect(() => () => void stopSound(), []);
  useEffect(() => {
    if (!job?.done) return;
    setPlaying(null);
    if (job.error && !job.cancelled) fail(job.error);
  }, [job]);

  const play = async (row: SoundItem) => {
    if (playing?.id === row.id) {
      setPlaying(null);
      return void stopSound();
    }
    try {
      setPlaying({ id: row.id, job: await startJob('playSound', { path: await teams.soundFile(id, sharedId(row)) }) });
    } catch (e) {
      fail(e);
    }
  };
  const rows = sharedSounds(items ?? [], kind);
  return (
    <TeamScreen
      team={team}
      title="Music and sounds"
      loading={!items}
      right={<GlassButton Icon={Plus} label="Add music or sounds" onPress={() => router.push({ pathname: '/team-add', params: { team: id, kind: 'sound', role: kind } })} />}>
      <Segmented
        label="Show"
        fill
        value={kind}
        options={[
          { value: 'music', label: 'Music' },
          { value: 'effect', label: 'Sound effects' },
        ]}
        onChange={setKind}
        segmentStyle={styles.segment}
      />
      {rows.length === 0 && <Empty>{kind === 'music' ? 'No music yet.' : 'No sound effects yet.'} What you add stands first in Sounds, in every video for the team.</Empty>}
      <View style={styles.list}>
        {rows.map((row) => (
          <SoundRow
            key={row.id}
            row={row}
            action={null}
            playing={playing?.id === row.id}
            chosen={false}
            inProject={false}
            loading={false}
            progress={playing?.id === row.id && job?.phase === 'Playing' ? (job.progress ?? 0) : 0}
            offline={false}
            lock={null}
            finding={false}
            adding={null}
            onPlay={() => void play(row)}
            onAdd={() => {}}
            onFind={() => {}}
            onMore={() => router.push({ pathname: '/team-item', params: { team: id, item: sharedId(row) } })}
          />
        ))}
      </View>
    </TeamScreen>
  );
}

const styles = StyleSheet.create({
  segment: { minHeight: 34 },
  list: { marginHorizontal: -8 },
});
