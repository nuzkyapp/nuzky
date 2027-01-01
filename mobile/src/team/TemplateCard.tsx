import { Image } from 'expo-image';
import { useRouter } from 'expo-router';
import { CloudDownload, LayoutTemplate, TriangleAlert } from 'lucide-react-native';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import type { TeamView, TemplateInfo } from '../../../src/lib/types';
import { sayWhy } from '../Messages';
import { LARGE_TEXT, color, font, time } from '../theme';
import { templateMenu } from './ownTemplates';
import { PartHead, useTeamItems } from './parts';
import { itemOf, usePoster, useTeamTemplates } from './templates';
import { counted, unusable } from './words';

/** The shape of a card, that of most templates; one of another shape stands whole in it. */
const TALL = 16 / 9;

export const shotsText = ({ shots, durationUs }: TemplateInfo) => [shots.length > 0 && counted(shots.length, 'shot'), durationUs > 0 && time(durationUs)].filter(Boolean).join(' · ');

/** A template by its picture. Pressing it picks the videos for its shots; touching and holding it opens what can be done with it. */
export function TemplateCard({ template, width, why = null }: { template: TemplateInfo; width: number; why?: string | null }) {
  const router = useRouter();
  const poster = usePoster(template);
  const { team } = template;
  const off = why ?? (template.error ? 'This template does not open on this phone. Update Nuzky, or ask who added it to share it again.' : null);
  const manage = team ? () => router.push({ pathname: '/team-item', params: { team, item: itemOf(template) } }) : () => templateMenu(template);
  const Icon = why ? CloudDownload : template.error ? TriangleAlert : LayoutTemplate;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${template.name}, ${shotsText(template)}`}
      accessibilityHint={off ?? 'Starts a video from it'}
      accessibilityState={{ disabled: !!off }}
      accessibilityActions={[{ name: 'activate' }, { name: 'longpress', label: team ? 'Rename, earlier versions or move to Trash' : template.builtIn ? 'Share' : 'Share, rename or delete' }]}
      onAccessibilityAction={(e) => (e.nativeEvent.actionName === 'longpress' ? manage() : off ? sayWhy(off) : start(router, template))}
      onPress={() => (off ? sayWhy(off) : start(router, template))}
      onLongPress={manage}
      style={[styles.card, { width }]}>
      <View style={[styles.picture, { height: Math.round(width * TALL) }]}>
        {poster && <Image source={{ uri: poster }} contentFit="contain" style={StyleSheet.absoluteFill} />}
        {(off || poster === null) && (
          <View style={[styles.center, !!off && styles.veil]}>
            <Icon size={22} color={off ? color.fg : color.muted} />
          </View>
        )}
      </View>
      <View style={styles.words}>
        <Text numberOfLines={2} maxFontSizeMultiplier={LARGE_TEXT} style={styles.name}>
          {template.name}
        </Text>
        <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.shots}>
          {shotsText(template)}
        </Text>
      </View>
    </Pressable>
  );
}

const start = (router: ReturnType<typeof useRouter>, { id, team }: TemplateInfo) =>
  router.push({ pathname: '/fill-shots', params: team ? { template: id, team } : { template: id } });

/** The templates of a team with why each cannot be used now, null until they are read. */
export function useTemplatesOf(team: TeamView | null) {
  const items = useTeamItems(team?.team.id);
  const templates = useTeamTemplates(team?.team.id, items);
  if (!templates || !items) return null;
  return templates.map((template) => {
    const entry = items.find(({ item }) => item.id === itemOf(template));
    return { template, why: entry ? unusable(entry) : null };
  });
}

const EDGE = 20;
const CARD = 112;

/** A sideways row of a team's templates, leafed through like pictures, with the way to all of them. */
export function TemplateRow({ team }: { team: TeamView }) {
  const router = useRouter();
  const all = useTemplatesOf(team);
  if (all?.length === 0) return null;
  return (
    <View style={styles.row}>
      <PartHead title="Templates" action={all ? `All ${all.length}` : undefined} onAction={() => router.push('/templates')} />
      <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.scroll} contentContainerStyle={styles.cards}>
        {all
          ? all.map(({ template, why }) => <TemplateCard key={template.id} template={template} width={CARD} why={why} />)
          : [0, 1, 2].map((i) => <View key={i} style={[styles.picture, { width: CARD, height: Math.round(CARD * TALL) }]} />)}
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  card: { gap: 8 },
  picture: { borderRadius: 14, overflow: 'hidden', backgroundColor: color.raised },
  center: { ...StyleSheet.absoluteFill, alignItems: 'center', justifyContent: 'center' },
  veil: { backgroundColor: '#00000080' },
  words: { gap: 2 },
  name: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  shots: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  row: { gap: 14 },
  scroll: { marginHorizontal: -EDGE },
  cards: { paddingHorizontal: EDGE, gap: 10 },
});
