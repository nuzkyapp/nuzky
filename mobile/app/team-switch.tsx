import { useLocalSearchParams, useRouter } from 'expo-router';
import { Check, Plus, UserRound, Users } from 'lucide-react-native';
import { useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { useLock } from '../src/editor/state';
import { fail, useEngine } from '../src/engine';
import { say, sayWhy } from '../src/Messages';
import { moveVideo, showTeam, teamOf, useShownTeam, useTeams } from '../src/teams';
import { TeamMark } from '../src/team/parts';
import { closed } from '../src/team/words';
import { color, font } from '../src/theme';
import { FitSheet, Row, SheetScroll } from '../src/ui';

/** Whose the video is, or whose things Home shows: the person's own, or a team's. */
export default function TeamSwitch() {
  const router = useRouter();
  const video = useLocalSearchParams<{ for?: string }>().for === 'video';
  const view = useTeams((s) => s.view);
  const shown = useShownTeam();
  const mark = useEngine((s) => (video ? (s.snapshot?.project.team ?? null) : null));
  const lock = useLock();
  const [busy, setBusy] = useState(false);
  const why = video ? lock : null;
  const current = video ? teamOf(view, mark?.id) : shown;
  const left = video && mark && !current ? mark : null;

  const choose = async (id: string | null) => {
    if (why) return sayWhy(why);
    if (!video) {
      showTeam(id);
      return router.back();
    }
    if (busy) return;
    setBusy(true);
    try {
      const before = await moveVideo(id);
      router.back();
      if (before === undefined) return;
      const name = teamOf(view, id)?.team.name;
      const text = name ? `Now for ${closed(name)} What's in the video stays as it is.` : "Now a personal video. What's in it stays as it is.";
      const back = before === null || teamOf(view, before);
      say(text, back ? { label: 'Undo', run: () => void moveVideo(before).catch(fail) } : null);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };
  const go = (screen: '/team-people' | '/team-new') => {
    router.back();
    router.push(screen === '/team-new' ? screen : { pathname: screen, params: { team: current?.team.id ?? '' } });
  };

  const choices = [{ id: null, name: 'Personal' }, ...(view?.teams ?? []).map(({ team }) => ({ id: team.id, name: team.name }))];
  return (
    <FitSheet title={video ? 'This video is for' : 'Show'}>
      <SheetScroll upTo={0.7} style={styles.content}>
        {why && <Text style={styles.why}>{why} You can switch when it&apos;s done.</Text>}
        {left && <Text style={styles.why}>It was made for {left.name}, which you&apos;re not in. It counts as personal.</Text>}
        <View accessibilityRole="radiogroup" style={[styles.rows, !!why && styles.dimmed]}>
          {choices.map(({ id, name }, i) => {
            const on = (current?.team.id ?? null) === id && !left;
            return (
              <Pressable
                key={id ?? 'personal'}
                accessibilityRole="radio"
                accessibilityState={{ checked: on, disabled: !!why }}
                accessibilityHint={why ?? undefined}
                onPress={() => choose(id)}
                style={[styles.row, i > 0 && styles.divided]}>
                {id ? <TeamMark name={name} size={26} /> : <View style={styles.personal}><UserRound size={20} color={color.muted} /></View>}
                <Text numberOfLines={1} style={styles.name}>
                  {name}
                </Text>
                {on && <Check size={18} color={color.accent} strokeWidth={2.5} />}
              </Pressable>
            );
          })}
        </View>
        {video ? (
          <Text style={styles.note}>The team&apos;s images, music and styles come first, and the AI follows its style. Nobody else sees the video.</Text>
        ) : (
          <View style={styles.rows}>
            {current && <Row Icon={Users} label={`Manage ${current.team.name}`} onPress={() => go('/team-people')} />}
            {current && <View style={styles.line} />}
            <Row Icon={Plus} label="New team" onPress={() => go('/team-new')} />
          </View>
        )}
      </SheetScroll>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 14 },
  why: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4 },
  rows: { borderRadius: 20, backgroundColor: '#ffffff0a', overflow: 'hidden' },
  dimmed: { opacity: 0.4 },
  row: { minHeight: 56, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16 },
  divided: { borderTopWidth: 1, borderTopColor: color.hairline },
  line: { height: 1, backgroundColor: color.hairline },
  personal: { width: 26, alignItems: 'center' },
  name: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 16 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingHorizontal: 4 },
});
