import { Image } from 'expo-image';
import { useLocalSearchParams, useRouter } from 'expo-router';
import { CloudDownload, Plus, TriangleAlert } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { useRoom } from '../src/layout';
import { Empty, TeamScreen, useTeam, useTeamItems } from '../src/team/parts';
import { standing, unusable } from '../src/team/words';
import { LARGE_TEXT, color, font } from '../src/theme';
import { GlassButton } from '../src/ui';

const EDGE = 20;
const GAP = 10;

/** The logos and pictures a team shares. */
export default function TeamImages() {
  const router = useRouter();
  const { team: id } = useLocalSearchParams<{ team: string }>();
  const team = useTeam(id);
  const images = useTeamItems(id)?.filter(({ item }) => item.kind === 'image') ?? null;
  const { width, fontScale } = useRoom();
  const columns = fontScale >= LARGE_TEXT ? 2 : 3;
  const tile = Math.floor((width - 2 * EDGE - (columns - 1) * GAP) / columns);
  return (
    <TeamScreen
      team={team}
      title="Images"
      loading={!images}
      right={<GlassButton Icon={Plus} label="Add images" onPress={() => router.push({ pathname: '/team-add', params: { team: id, kind: 'image' } })} />}>
      {images?.length === 0 && <Empty>No images yet. Add your logo, and everyone can put it in a video with one tap.</Empty>}
      <View style={styles.grid}>
        {images?.map((entry) => {
          const off = unusable(entry);
          const Icon = entry.file === 'coming' ? CloudDownload : TriangleAlert;
          return (
            <Pressable
              key={entry.item.id}
              accessibilityRole="button"
              accessibilityLabel={`${entry.item.name}, ${standing(entry)}`}
              onPress={() => router.push({ pathname: '/team-item', params: { team: id, item: entry.item.id } })}
              style={[styles.card, { width: tile }]}>
              <View style={[styles.picture, { height: tile }]}>
                {entry.thumbnail && <Image source={{ uri: `file://${entry.thumbnail}` }} contentFit="contain" style={styles.image} />}
                {off && <Icon size={20} color={color.muted} />}
              </View>
              <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.name}>
                {entry.item.name}
              </Text>
              <Text numberOfLines={2} maxFontSizeMultiplier={LARGE_TEXT} style={[styles.by, !!entry.refused && styles.refused]}>
                {entry.refused ? 'Not in the team yet' : standing(entry)}
              </Text>
            </Pressable>
          );
        })}
      </View>
    </TeamScreen>
  );
}

const styles = StyleSheet.create({
  grid: { flexDirection: 'row', flexWrap: 'wrap', columnGap: GAP, rowGap: 16 },
  card: { gap: 3 },
  picture: { borderRadius: 14, padding: 10, marginBottom: 3, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  image: { width: '100%', height: '100%' },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  by: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  refused: { color: color.warn },
});
