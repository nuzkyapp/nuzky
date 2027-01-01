import { useRouter } from 'expo-router';
import { ChevronDown, Clapperboard, Music2, Undo2, UserRound } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { emptyShots, shotOf } from '../../../src/lib/shots';
import type { MissingSong } from '../../../src/lib/types';
import { fail } from '../engine';
import { Glass } from '../Glass';
import { sayWhy } from '../Messages';
import { projectTeam, useHasTeams, useTeams } from '../teams';
import { TeamMark } from '../team/parts';
import { counted } from '../team/words';
import { FIXED_TEXT, color, font } from '../theme';
import type { Clip, Project } from '../types';
import { Button } from '../ui';
import { PanelFrame } from './parts';
import { bringBack, changeSong } from './songs';
import { useLock } from './state';

/** Whose the video is, under its name, and the sheet that changes it. There for people in a team, or a video of one. */
export function VideoSwitcher({ project }: { project: Project }) {
  const router = useRouter();
  const has = useHasTeams();
  const team = useTeams((s) => projectTeam(s.view, project));
  const lock = useLock();
  if (!has) return null;
  const name = team?.team.name ?? 'Personal';
  return (
    <Glass radius={14} shadow={false} style={lock ? styles.dimmed : undefined}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`This video is for ${name}`}
        accessibilityHint={lock ? `${lock} You can switch when it's done.` : 'Switches between yourself and your teams'}
        accessibilityState={{ disabled: !!lock }}
        hitSlop={{ top: 6, bottom: 10, left: 12, right: 12 }}
        onPress={() => (lock ? sayWhy(`${lock} You can switch when it's done.`) : router.push({ pathname: '/team-switch', params: { for: 'video' } }))}
        style={styles.switcher}>
        {team ? <TeamMark name={name} size={17} /> : <UserRound size={14} color={color.muted} />}
        <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.name}>
          {name}
        </Text>
        <ChevronDown size={13} color={color.muted} />
      </Pressable>
    </Glass>
  );
}

/** The mark of the team a video is for, before its name while a panel leaves no room for the switcher. */
export function VideoMark({ project }: { project: Project }) {
  const team = useTeams((s) => projectTeam(s.view, project));
  return team ? <TeamMark name={team.team.name} size={16} /> : null;
}

/** Over the toolbar of a song that is silent here: why, and the way to another one. */
export function SilentSong({ song }: { song: MissingSong }) {
  const router = useRouter();
  const lock = useLock();
  return (
    <PanelFrame above gap={12}>
      <Text style={styles.text}>
        {song.here ? `This phone has ${song.title} now, so it can play again.` : `${song.title} plays on your computer. Here you can use another one.`}
      </Text>
      <View style={styles.buttons}>
        {song.here && <Button Icon={Undo2} label="Put it back" height={44} reason={lock} onPress={() => void bringBack(song)} style={styles.button} />}
        <Button Icon={Music2} kind="raised" label="Choose other music" height={44} reason={lock} onPress={() => void changeSong(router, song).catch(fail)} style={styles.button} />
      </View>
    </PanelFrame>
  );
}

/** Over the preview of an empty shot: what belongs there, and the way to choose it. */
export function ShotToFill({ project, clip }: { project: Project; clip: Clip }) {
  const router = useRouter();
  const lock = useLock();
  const shot = shotOf(project, clip.id);
  if (!shot) return null;
  const left = emptyShots(project).length;
  return (
    <View pointerEvents="box-none" style={styles.fill}>
      <Text numberOfLines={3} style={styles.shot}>
        {shot.asset.name}
      </Text>
      <Button
        Icon={Clapperboard}
        label="Choose a video"
        height={44}
        reason={lock}
        onPress={() => router.push({ pathname: '/fill-shots', params: { clip: shot.clip.id } })}
      />
      {left > 1 && <Text style={styles.left}>{counted(left, 'empty shot')}</Text>}
    </View>
  );
}

const styles = StyleSheet.create({
  switcher: { height: 28, maxWidth: 210, paddingLeft: 7, paddingRight: 10, gap: 6, flexDirection: 'row', alignItems: 'center' },
  name: { flexShrink: 1, color: color.fg, fontFamily: font.medium, fontSize: 13 },
  dimmed: { opacity: 0.4 },
  text: { color: color.fg, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
  buttons: { flexDirection: 'row', gap: 8 },
  button: { flex: 1, paddingHorizontal: 12 },
  fill: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center', gap: 12, padding: 24 },
  shot: { color: color.fg, fontFamily: font.semibold, fontSize: 17, textAlign: 'center' },
  left: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
});
