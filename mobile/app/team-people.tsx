import { useFocusEffect, useLocalSearchParams, useRouter } from 'expo-router';
import { ChevronDown, Flag, LogOut, Mail, Pencil, Trash2, UserPlus, XCircle } from 'lucide-react-native';
import { useCallback, useEffect, useState } from 'react';
import { ActivityIndicator, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';

import type { TeamInvite, TeamMember, TeamPeople, TeamRole, TeamStorage } from '../../src/lib/types';
import { promptText, showActionSheet } from '../src/ActionSheet';
import { fail, message } from '../src/engine';
import { say, sayWhy } from '../src/Messages';
import { useOnline } from '../src/settings';
import { showTeam, teams } from '../src/teams';
import { Avatar, TeamScreen, useTeam, useTeamItems } from '../src/team/parts';
import { confirm, invite, send } from '../src/team/people';
import { closed, counted, daysUntil, stored } from '../src/team/words';
import { LARGE_TEXT, color, font } from '../src/theme';
import { Button, GlassButton, Group, Row } from '../src/ui';

const ROLE: Record<TeamRole, string> = { admin: 'Admin', member: 'Member' };
const ALONE = "You're the only admin. Make somebody else an admin first.";

const KINDS = [
  { label: 'Templates', of: ['template'] },
  { label: 'Music and sounds', of: ['sound'] },
  { label: 'Images', of: ['image'] },
  { label: 'Fonts and filters', of: ['font', 'lut'] },
];

/** Who is in the team and what each may do, the invitations that wait, what takes up the storage, and leaving. */
export default function TeamPeopleScreen() {
  const router = useRouter();
  const { online } = useOnline();
  const { team: id } = useLocalSearchParams<{ team: string }>();
  const view = useTeam(id);
  const items = useTeamItems(id);
  const [people, setPeople] = useState<TeamPeople | null>(null);
  const [storage, setStorage] = useState<TeamStorage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const large = useWindowDimensions().fontScale >= LARGE_TEXT;
  const team = view?.team;
  const admin = team?.role === 'admin';
  const load = useCallback(() => {
    if (!id) return;
    setError(null);
    teams.storage(id).then(setStorage, () => {});
    teams.people(id).then(setPeople, (e) => setError(message(e)));
  }, [id]);
  useFocusEffect(load);
  // Somebody joined, or something was added or deleted.
  const now = `${team?.members} ${team?.usedBytes} ${team?.role} ${items?.length}`;
  useEffect(load, [load, now]);
  if (!team) return <TeamScreen team={null} title="People and storage" children={null} />;

  const members = people?.members ?? [];
  const alone = admin && people !== null && members.filter((m) => m.role === 'admin').length === 1;
  const offline = online ? null : 'Connect to the internet to change who is in the team.';
  const run = async (work: () => Promise<TeamPeople>, said: string) => {
    if (busy) return;
    setBusy(true);
    try {
      setPeople(await work());
      say(said);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const change = (member: TeamMember) => {
    if (offline) return sayWhy(offline);
    if (member.me && alone) return sayWhy(members.length > 1 ? ALONE : "You're the only one in the team, so you stay its admin.");
    const options = [member.role === 'admin' ? 'Make a member' : 'Make an admin', ...(member.me ? [] : ['Remove from the team']), 'Cancel'];
    showActionSheet(
      {
        title: member.name,
        message: 'An admin also invites and removes people and deletes for good. Everyone uses, adds and changes everything.',
        options,
        cancelButtonIndex: options.length - 1,
        destructiveButtonIndex: member.me ? undefined : 1,
        userInterfaceStyle: 'dark',
      },
      (i) => {
        const role: TeamRole = member.role === 'admin' ? 'member' : 'admin';
        if (i === 0) void run(() => teams.setRole(id, member.id, role), `${member.name} is ${role === 'admin' ? 'an admin' : 'a member'} now.`);
        else if (!member.me && i === 1)
          confirm(
            `Remove ${member.name}?`,
            `${member.name} can't open the team's things any more. What they added stays in the team.`,
            'Remove',
            () => run(() => teams.removeMember(id, member.id), `Removed ${closed(member.name)}`),
          );
      },
    );
  };
  const changeInvite = ({ id: inviteId, email }: TeamInvite) =>
    showActionSheet({ title: email, options: ['Send again', 'Withdraw the invitation', 'Cancel'], cancelButtonIndex: 2, destructiveButtonIndex: 1, userInterfaceStyle: 'dark' }, (i) => {
      if (i === 0) void send(team, email, setPeople);
      else if (i === 1) void run(() => teams.withdrawInvite(id, inviteId), `Withdrew the invitation of ${email}.`);
    });
  const leave = () =>
    confirm(
      `Leave ${team.name}?`,
      "Its images, music, templates and style go from this phone. What you added stays with the team. Your videos stay with you, with your personal ones, and keep working.",
      'Leave',
      async () => {
        await teams.leave(id);
        showTeam(null);
        if (router.canDismiss()) router.dismissAll();
        router.navigate('/');
        say(`You left ${closed(team.name)} Your videos for it are with your personal ones.`);
      },
    );
  /** Closing a team cannot be undone and is for everyone, so its name has to be typed. */
  const closeTeam = () =>
    promptText(
      `Close ${team.name} for everyone?`,
      `Everything shared in it is deleted at once, and this can't be undone. Everyone's videos stay with them. Type the team's name to close it.`,
      '',
      'Close the team',
      async (typed) => {
        if (typed.trim().toLowerCase() !== team.name.trim().toLowerCase()) return say(typed ? `That isn't the name of the team, so ${team.name} stays.` : `${team.name} stays. To close it, type its name first.`);
        try {
          await teams.delete(id);
          showTeam(null);
          if (router.canDismiss()) router.dismissAll();
          router.navigate('/');
          say(`Closed ${closed(team.name)}`);
        } catch (e) {
          fail(e);
        }
      },
      true,
    );
  const rename = () =>
    promptText('Rename the team', undefined, team.name, 'Rename', (name) => {
      if (name && name !== team.name) teams.rename(id, name).catch(fail);
    });

  const used = storage?.usedBytes ?? team.usedBytes;
  const limit = storage?.limitBytes ?? team.limitBytes;
  const full = used / Math.max(1, limit);
  const kinds = KINDS.map(({ label, of }) => ({ label, bytes: (storage?.kinds ?? []).filter((k) => of.includes(k.kind)).reduce((sum, k) => sum + k.bytes, 0) })).filter((k) => k.bytes > 0);
  return (
    <TeamScreen
      team={view}
      title="People and storage"
      right={admin ? <GlassButton Icon={UserPlus} label="Invite people" reason={offline} onPress={() => invite(team, setPeople)} /> : undefined}>
      {people ? (
        <Group title="People">
          {members.map((member) => (
            <PersonRow key={member.id} member={member} onPress={admin ? () => change(member) : undefined} />
          ))}
          {people.invites.map((invited) => {
            const days = daysUntil(invited.expiresAt);
            const again = (
              <Pressable accessibilityRole="button" accessibilityLabel={`Send again to ${invited.email}`} hitSlop={12} disabled={busy} onPress={() => void send(team, invited.email, setPeople)}>
                <Text style={styles.link}>Send again</Text>
              </Pressable>
            );
            return (
              <Pressable key={invited.id} accessibilityRole="button" accessibilityLabel={`${invited.email}, invited`} onPress={() => changeInvite(invited)} style={styles.person}>
                <Avatar>
                  <Mail size={16} color={color.muted} />
                </Avatar>
                <View style={styles.words}>
                  <Text numberOfLines={large ? undefined : 1} style={styles.name}>
                    {invited.email}
                  </Text>
                  <Text style={styles.detail}>{days > 0 ? `Invited, ${counted(days, 'day')} left` : 'The invitation ran out'}</Text>
                  {large && again}
                </View>
                {!large && again}
              </Pressable>
            );
          })}
        </Group>
      ) : error ? (
        <View style={styles.failed}>
          <Text accessibilityRole="alert" style={styles.detail}>
            {online ? error : 'Connect to the internet to see who is in the team.'}
          </Text>
          <Button kind="raised" height={44} label="Try again" onPress={load} />
        </View>
      ) : (
        <ActivityIndicator accessibilityLabel="Loading the people" color={color.muted} />
      )}
      <Group title="Storage">
        <View
          accessible
          accessibilityLabel={`${stored(used)} of ${stored(limit)} used`}
          style={styles.storage}>
          <View style={styles.used}>
            <Text style={styles.name}>
              {stored(used)} of {stored(limit)}
            </Text>
            <Text style={styles.left}>{full >= 1 ? 'Full' : `${stored(Math.max(0, limit - used))} left`}</Text>
          </View>
          <View style={styles.track}>
            <View style={[styles.fill, { width: `${Math.min(1, full) * 100}%` }, full >= 0.95 && { backgroundColor: color.warn }]} />
          </View>
          {kinds.map(({ label, bytes }) => (
            <View key={label} style={styles.kind}>
              <Text style={styles.detail}>{label}</Text>
              <Text style={styles.detail}>{stored(bytes)}</Text>
            </View>
          ))}
          {!!storage?.waitingBytes && <Text style={styles.detail}>{stored(storage.waitingBytes)} more waits on this phone to be sent.</Text>}
        </View>
        <Row Icon={Trash2} label="Trash" value={storage?.trashBytes ? stored(storage.trashBytes) : undefined} onPress={() => router.push({ pathname: '/team-trash', params: { team: id } })} />
      </Group>
      <Group>
        {admin && <Row Icon={Pencil} label="Rename the team" reason={offline} acts onPress={rename} />}
        <Row
          Icon={Flag}
          label="Report the team"
          reason={online ? null : 'Connect to the internet to report it.'}
          onPress={() => router.push({ pathname: '/team-report', params: { team: id } })}
        />
      </Group>
      <Group>
        <Row
          Icon={LogOut}
          label="Leave the team"
          detail={alone ? (members.length > 1 ? 'Make somebody else an admin first' : "You're the only one in it, so close it instead") : undefined}
          danger
          acts
          reason={offline ?? (alone ? (members.length > 1 ? ALONE : "You're the only one in the team. Close it instead.") : null)}
          onPress={leave}
        />
        {admin && <Row Icon={XCircle} label="Close the team" danger acts reason={offline} onPress={closeTeam} />}
      </Group>
    </TeamScreen>
  );
}

function PersonRow({ member, onPress }: { member: TeamMember; onPress?: () => void }) {
  const large = useWindowDimensions().fontScale >= LARGE_TEXT;
  const lines = large ? undefined : 1;
  const role = <Text style={styles.role}>{ROLE[member.role]}</Text>;
  const body = (
    <>
      <Avatar name={member.name || member.email} />
      <View style={styles.words}>
        <Text numberOfLines={lines} style={styles.name}>
          {member.name || member.email}
        </Text>
        <Text numberOfLines={lines} style={styles.detail}>
          {member.me ? 'You' : member.email}
        </Text>
        {large && role}
      </View>
      {!large && role}
      {onPress && <ChevronDown size={14} color={color.muted} />}
    </>
  );
  if (!onPress)
    return (
      <View accessible style={styles.person}>
        {body}
      </View>
    );
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${member.name || member.email}, ${ROLE[member.role]}`}
      accessibilityHint="Changes the role or removes from the team"
      onPress={onPress}
      style={styles.person}>
      {body}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  person: { minHeight: 60, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16, paddingVertical: 8 },
  words: { flex: 1, gap: 2 },
  name: { color: color.fg, fontFamily: font.medium, fontSize: 15, fontVariant: ['tabular-nums'] },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  role: { color: color.muted, fontFamily: font.regular, fontSize: 15 },
  link: { color: color.accent, fontFamily: font.semibold, fontSize: 14 },
  failed: { gap: 12, padding: 16, borderRadius: 20, backgroundColor: color.panel },
  storage: { gap: 8, padding: 16 },
  used: { flexDirection: 'row', flexWrap: 'wrap', justifyContent: 'space-between', columnGap: 12 },
  left: { color: color.muted, fontFamily: font.regular, fontSize: 15, fontVariant: ['tabular-nums'] },
  track: { height: 4, marginBottom: 4, borderRadius: 2, backgroundColor: '#ffffff1a', overflow: 'hidden' },
  fill: { height: 4, borderRadius: 2, backgroundColor: color.accent },
  kind: { flexDirection: 'row', justifyContent: 'space-between', gap: 12 },
});
