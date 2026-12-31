import { Alert } from 'react-native';

import type { Team, TeamPeople } from '../../../src/lib/types';
import { prompt } from '../ActionSheet';
import { fail } from '../engine';
import { say } from '../Messages';
import { teams } from '../teams';

/** Asks for an address and sends the invitation there, with why it did not work asked again in place. */
export function invite(team: Team, done?: (people: TeamPeople) => void) {
  prompt(
    `Invite to ${team.name}`,
    'They get an email with a link that works for 7 days, and join as a member.',
    [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Send', isPreferred: true, onPress: (typed?: string) => void send(team, (typed ?? '').trim(), done) },
    ],
    '',
    'email-address',
  );
}

export async function send(team: Team, email: string, done?: (people: TeamPeople) => void) {
  if (!email) return;
  try {
    const people = await teams.invite(team.id, email);
    done?.(people);
    say(`Invited ${email}. The link works for 7 days.`);
  } catch (e) {
    fail(e);
  }
}

/** Asks before something that takes the team away from somebody. */
export const confirm = (title: string, text: string, action: string, run: () => Promise<unknown>) =>
  Alert.alert(title, text, [
    { text: 'Cancel', style: 'cancel' },
    { text: action, style: 'destructive', onPress: () => void run().catch(fail) },
  ]);
