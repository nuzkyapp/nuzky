import { useRouter } from 'expo-router';

import { useTabEnd } from '../../src/Screen';
import { TeamHome } from '../../src/team/TeamHome';
import { useShownTeam } from '../../src/teams';
import { YourStyle } from '../../src/YourStyle';

/** Your style, or while Home shows a team, all the team shares. */
export default function Style() {
  const router = useRouter();
  const team = useShownTeam();
  const bottom = useTabEnd(96);
  if (team) return <TeamHome team={team} bottom={bottom} />;
  return <YourStyle bottom={bottom} onTalk={() => router.push('/style-chat')} />;
}
