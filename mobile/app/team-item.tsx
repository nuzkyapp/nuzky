import { Image } from 'expo-image';
import { useLocalSearchParams, useRouter } from 'expo-router';
import { Flag, History, Pencil, RefreshCw, Trash2, Undo2 } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import type { TeamEntry } from '../../src/lib/types';
import { fail } from '../src/engine';
import { useOnline } from '../src/settings';
import { teams, useTeams } from '../src/teams';
import { renameItem, trashItem } from '../src/team/items';
import { useTeam, useTeamItems } from '../src/team/parts';
import { KIND_NAMES, dayOf, standing, stored } from '../src/team/words';
import { color, font, time } from '../src/theme';
import { FitSheet, Row, SheetScroll } from '../src/ui';

/** What the file is: its size on the screen or its length, and in the storage. */
function facts({ item }: TeamEntry) {
  const { width, height, durationUs } = item.meta as { width?: number; height?: number; durationUs?: number };
  return [KIND_NAMES[item.kind], width && height ? `${width} × ${height}` : null, durationUs ? time(durationUs) : null, item.size ? stored(item.size) : null]
    .filter(Boolean)
    .join(' · ');
}

/** One thing a team shares: who added it, and what everyone in the team can do with it. */
export default function TeamItemSheet() {
  const router = useRouter();
  const { team: id, item: itemId } = useLocalSearchParams<{ team: string; item: string }>();
  const team = useTeam(id);
  const items = useTeamItems(id);
  const { online } = useOnline();
  const entry = items?.find(({ item }) => item.id === itemId) ?? null;
  const gone = items !== null && !entry;
  const [picture, setPicture] = useState<string | null>(null);
  const template = entry?.item.kind === 'template' && entry.file === 'here';
  useEffect(() => {
    if (!template) return;
    teams.picture(id, itemId).then(setPicture, () => {});
  }, [template, id, itemId]);
  useEffect(() => {
    if (gone && useTeams.getState().view && router.canGoBack()) router.back();
  }, [gone, router]);
  if (!team || !entry) return null;
  const { item, thumbnail, waiting, refused } = entry;
  const shown = item.kind === 'image' ? thumbnail : picture;
  const change = () => {
    router.back();
    void trashItem(team.team, entry);
  };
  return (
    <FitSheet title={item.name}>
      <SheetScroll upTo={0.8} style={styles.content}>
        {shown && (
          <View style={[styles.picture, item.kind === 'template' && styles.tall]}>
            <Image source={{ uri: `file://${shown}` }} contentFit="contain" style={StyleSheet.absoluteFill} />
          </View>
        )}
        <View style={styles.words}>
          <Text style={styles.fact}>{facts(entry)}</Text>
          <Text style={[styles.by, !!refused && styles.refused]}>
            {standing(entry)}
            {!waiting && !refused && item.author && `, ${dayOf(item.updatedAt)}`}
          </Text>
        </View>
        <View style={styles.rows}>
          {refused && <Row Icon={RefreshCw} label="Try again" acts onPress={() => void teams.retry(id).catch(fail)} />}
          {refused && item.revision > 0 && <Row Icon={Undo2} label="Drop my change" acts onPress={() => void teams.discardChange(id, itemId).catch(fail)} />}
          <Row Icon={Pencil} label="Rename" acts onPress={() => renameItem(team.team, entry)} />
          <Row
            Icon={History}
            label="Earlier versions"
            reason={!online ? 'Connect to the internet to see earlier versions.' : item.revision === 0 ? 'It has no earlier versions yet.' : null}
            onPress={() => {
              router.back();
              router.push({ pathname: '/team-history', params: { team: id, item: itemId } });
            }}
          />
          <Row
            Icon={Flag}
            label="Report it"
            reason={online ? null : 'Connect to the internet to report it.'}
            onPress={() => {
              router.back();
              router.push({ pathname: '/team-report', params: { team: id, item: itemId } });
            }}
          />
          <Row Icon={Trash2} label="Move to trash" danger acts onPress={change} />
        </View>
        <Text style={styles.note}>Videos that already use it keep it. The trash keeps it for 30 days.</Text>
      </SheetScroll>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 14 },
  picture: { height: 150, borderRadius: 14, overflow: 'hidden', backgroundColor: '#ffffff0a' },
  tall: { height: 220 },
  words: { gap: 2, paddingHorizontal: 4 },
  fact: { color: color.fg, fontFamily: font.medium, fontSize: 13, fontVariant: ['tabular-nums'] },
  by: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  refused: { color: color.warn },
  rows: { borderRadius: 20, backgroundColor: '#ffffff0a', overflow: 'hidden' },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 17, paddingHorizontal: 4 },
});
