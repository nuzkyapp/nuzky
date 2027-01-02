import { useFocusEffect, useRouter } from 'expo-router';
import { Search as SearchIcon } from 'lucide-react-native';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context';

import { quotedAfter } from '../../../src/lib/transcript';
import { openPanel } from '../../src/editor/state';
import { call, message, result, useEngine } from '../../src/engine';
import { fold, matches, open, refresh } from '../../src/library';
import type { HomeProject, Said } from '../../src/types';
import { useHasTeams } from '../../src/teams';
import { color, field, font, time } from '../../src/theme';
import { Group, Row, ScreenTitle } from '../../src/ui';

const TYPING_MS = 250;

/**
 * Where the words of `query` were said, searched shortly after typing stops. The last answer stays until the next one
 * comes, and an answer to words typed before is dropped.
 */
function useSaid(query: string) {
  const [said, setSaid] = useState<{ query: string; found: Said | null }>({ query: '', found: null });
  const asked = useRef(0);
  const searched = fold(query).replace(/\s+/g, '').length >= 2;
  useEffect(() => {
    const id = ++asked.current;
    if (!searched) return setSaid({ query, found: null });
    const timer = setTimeout(() => {
      result<Said>('searchSaid', { query }).then(
        (found) => id === asked.current && setSaid({ query, found }),
        (e) => {
          if (id !== asked.current) return;
          setSaid({ query, found: null });
          useEngine.setState({ error: message(e) });
        },
      );
    }, TYPING_MS);
    return () => clearTimeout(timer);
  }, [query, searched]);
  return { found: searched ? said.found : null, searching: searched && said.query !== query };
}

/** What the search through speech could not cover. */
function uncovered(found: Said, projects: HomeProject[]): string | null {
  if (found.transcribed === 0) return 'None of your projects is transcribed yet, so only names were searched.';
  const names = found.untranscribed.map((path) => projects.find((p) => p.path === path)?.name).filter((name) => name !== undefined);
  if (names.length === 0) return null;
  if (names.length === 1) return `${names[0]} isn't transcribed, so only its name was searched.`;
  if (names.length === 2) return `${names[0]} and ${names[1]} aren't transcribed, so only their names were searched.`;
  return `${names.length} projects aren't transcribed, so only their names were searched.`;
}

export default function Search() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const all = useEngine((s) => s.projects);
  const collections = useEngine((s) => s.collections);
  const hasTeams = useHasTeams();
  const [text, setText] = useState('');
  const query = text.trim();
  const { found: said, searching } = useSaid(query);
  const projects = all ?? [];
  const found = query ? projects.filter((p) => matches(p, query, collections)) : projects;
  const hits = (said?.hits ?? []).flatMap((hit) => {
    const project = projects.find((p) => p.path === hit.path);
    return project ? [{ ...hit, project }] : [];
  });
  const note = said && !searching ? uncovered(said, projects) : null;

  useFocusEffect(
    useCallback(() => {
      refresh();
    }, []),
  );

  const show = async (project: HomeProject, atUs?: number) => {
    if (!(await open(project))) return;
    router.navigate('/editor');
    if (atUs === undefined) return;
    useEngine.setState((s) => ({ transport: { ...s.transport, tUs: atUs } }));
    call('seek', { tUs: atUs }).catch(() => {});
    openPanel('transcript');
  };

  return (
    <SafeAreaView edges={['top']} style={styles.screen}>
      <View style={styles.top}>
        <View style={styles.titleRow}>
          <ScreenTitle>Search</ScreenTitle>
        </View>
        <View style={styles.field}>
          <SearchIcon size={18} color={color.muted} />
          <TextInput
            value={text}
            onChangeText={setText}
            placeholder="Names and what was said"
            placeholderTextColor={color.muted}
            returnKeyType="search"
            autoCorrect={false}
            autoCapitalize="none"
            clearButtonMode="while-editing"
            keyboardAppearance="dark"
            accessibilityLabel="Search projects and what was said in them"
            style={styles.input}
          />
          {searching && <ActivityIndicator size="small" color={color.muted} />}
        </View>
      </View>
      <ScrollView
        contentInsetAdjustmentBehavior="never"
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="on-drag"
        contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 96 }]}>
        {found.length > 0 && (
          <Group title={hits.length > 0 ? 'Projects' : undefined}>
            {found.map((p) => (
              <Row key={p.path} label={p.name} detail={hasTeams ? (p.team ? (p.teamLeft ? `Was for ${p.team.name}` : p.team.name) : 'Personal') : undefined} value={p.durationUs > 0 ? time(p.durationUs) : ''} onPress={() => show(p)} />
            ))}
          </Group>
        )}
        {hits.length > 0 && (
          <Group title="Said in your videos">
            {hits.map((hit) => (
              <Pressable
                key={`${hit.path}:${hit.startUs}`}
                accessibilityRole="button"
                accessibilityLabel={`${hit.before} ${hit.text} ${hit.after}, ${hit.project.name} at ${time(hit.startUs)}`}
                onPress={() => show(hit.project, hit.startUs)}
                style={styles.hit}>
                <Text numberOfLines={2} style={styles.quote}>
                  “{hit.before && `…${hit.before} `}
                  <Text style={styles.words}>{hit.text}</Text>
                  {hit.after && ` ${quotedAfter(hit.after)}`}”
                </Text>
                <Text numberOfLines={1} style={styles.where}>
                  {hit.project.name} · {time(hit.startUs)}
                </Text>
              </Pressable>
            ))}
          </Group>
        )}
        {all !== null && found.length === 0 && hits.length === 0 && !searching && (
          <Text style={styles.empty}>{projects.length ? `Nothing matches “${query}”.` : 'No projects yet.'}</Text>
        )}
        {note && <Text style={styles.note}>{note}</Text>}
      </ScrollView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  top: { paddingTop: 4, paddingHorizontal: 20, gap: 16 },
  content: { paddingTop: 16, paddingHorizontal: 20, gap: 16 },
  titleRow: { minHeight: 44, justifyContent: 'center' },
  field: {
    ...field.box,
    height: 44,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 10,
    paddingHorizontal: 14,
  },
  input: { flex: 1, height: 44, color: color.fg, fontFamily: font.regular, fontSize: 15, paddingVertical: 0 },
  hit: { minHeight: 60, justifyContent: 'center', gap: 2, paddingHorizontal: 16, paddingVertical: 10 },
  quote: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  words: { color: color.fg, fontFamily: font.semibold },
  where: { color: color.subtle, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 15, textAlign: 'center', marginTop: 24 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
});
