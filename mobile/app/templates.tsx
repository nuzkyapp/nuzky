import { useRouter } from 'expo-router';
import { ChevronLeft, FolderOpen, Plus } from 'lucide-react-native';
import { useState, type ReactNode } from 'react';
import { ScrollView, StyleSheet, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import type { TemplateInfo } from '../../src/lib/types';
import { useRoom } from '../src/layout';
import { useShownTeam } from '../src/teams';
import { Empty, PartHead, SyncNote } from '../src/team/parts';
import { openTemplateFile } from '../src/team/ownTemplates';
import { TemplateCard, useTemplatesOf } from '../src/team/TemplateCard';
import { useOwnTemplates } from '../src/team/templates';
import { color } from '../src/theme';
import { GlassButton, NavBar } from '../src/ui';

const EDGE = 20;
const GAP = 12;

/** Every template a video can start from: the team's first, then one's own and Nuzky's, closed while a team has some. */
export default function Templates() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const { width } = useRoom();
  const team = useShownTeam();
  const shared = useTemplatesOf(team);
  const own = useOwnTemplates();
  const card = Math.floor((width - 2 * EDGE - 2 * GAP) / 3);
  const cards = (templates: TemplateInfo[]) => templates.map((template) => <TemplateCard key={template.id} template={template} width={card} />);
  const closed = !!shared?.length;
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={ChevronLeft} label="Back" onPress={() => router.back()} />}
        title="Templates"
        right={
          team ? (
            <GlassButton
              Icon={Plus}
              label={`Add a template to ${team.team.name}`}
              onPress={() => router.push({ pathname: '/team-add', params: { team: team.team.id, kind: 'template' } })}
            />
          ) : (
            <GlassButton Icon={FolderOpen} label="Open a template file" onPress={openTemplateFile} />
          )
        }
      />
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}>
        {team && <SyncNote view={team} />}
        {team && shared && (
          <View style={styles.part}>
            <PartHead mark={team.team.name} title={team.team.name} count={shared.length} />
            {shared.length === 0 ? (
              <Empty>No templates yet. Save a video as a template in the editor, under Edit and Timeline, then add it here with +.</Empty>
            ) : (
              <View style={styles.grid}>
                {shared.map(({ template, why }) => (
                  <TemplateCard key={template.id} template={template} width={card} why={why} />
                ))}
              </View>
            )}
          </View>
        )}
        {own && (!team || shared) && (
          <View style={styles.parts}>
            <Fold key={`own ${closed}`} title="Your templates" templates={own.filter((t) => !t.builtIn)} closed={closed}>
              {cards}
            </Fold>
            <Fold key={`built in ${closed}`} title="Made by Nuzky" templates={own.filter((t) => t.builtIn)} closed={closed}>
              {cards}
            </Fold>
          </View>
        )}
      </ScrollView>
    </View>
  );
}

function Fold({ title, templates, closed, children }: { title: string; templates: TemplateInfo[]; closed: boolean; children: (templates: TemplateInfo[]) => ReactNode }) {
  const [open, setOpen] = useState(!closed);
  if (templates.length === 0) return null;
  return (
    <View style={styles.part}>
      <PartHead title={title} count={templates.length} action={open ? 'Hide' : 'Show'} onAction={() => setOpen(!open)} />
      {open && <View style={styles.grid}>{children(templates)}</View>}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: EDGE, gap: 24 },
  parts: { gap: 20 },
  part: { gap: 14 },
  grid: { flexDirection: 'row', flexWrap: 'wrap', columnGap: GAP, rowGap: 20 },
});
