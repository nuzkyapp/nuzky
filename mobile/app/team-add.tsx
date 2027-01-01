import { useLocalSearchParams, useNavigation, useRouter } from 'expo-router';
import { Check, Folder, Images, X, type LucideIcon } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActivityIndicator, Image, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import type { OwnStyleRule, SoundKind, TeamItemKind, TeamSuggestion } from '../../src/lib/types';
import { ImportProgress } from '../src/components/ProgressRow';
import { fail, useEngine } from '../src/engine';
import { say } from '../src/Messages';
import { goToTeam, ownStyle, shareOwnStyle, teams } from '../src/teams';
import { addPicked, askRights, useBringing } from '../src/team/items';
import { useTeam } from '../src/team/parts';
import { closed, counted } from '../src/team/words';
import { color, font, gallery } from '../src/theme';
import { Button, GlassButton, Group, NavBar } from '../src/ui';

const GROUPS: { title: string; kinds: TeamItemKind[] }[] = [
  { title: 'Images', kinds: ['image'] },
  { title: 'Templates', kinds: ['template'] },
  { title: 'Caption styles', kinds: ['caption-style'] },
  { title: 'Music and sounds', kinds: ['sound', 'youtube-song'] },
  { title: 'Fonts', kinds: ['font'] },
  { title: 'Filters', kinds: ['lut'] },
];

const TITLES: Partial<Record<TeamItemKind, string>> = {
  image: 'Add images',
  sound: 'Add music and sounds',
  template: 'Add templates',
  font: 'Add fonts',
  lut: 'Add filters',
  'caption-style': 'Add to the style',
};
const FILES: Partial<Record<TeamItemKind, string>> = {
  image: 'Pictures from Files',
  sound: 'MP3, M4A, WAV and more from Files',
  template: 'Templates from Files',
  font: 'OTF or TTF fonts from Files',
  lut: 'LUTs from Files, as .cube',
};

const ruleKey = (rule: OwnStyleRule) => `${rule.kind}:${rule.name}`;

/**
 * What the person has already, to put in a team: everything for a new one, else what fits `kind`, with Photos and Files
 * over it. Nothing goes before Add, and music and fonts only once the person says they have the rights.
 */
export default function TeamAdd() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const navigation = useNavigation();
  const params = useLocalSearchParams<{ team: string; kind?: TeamItemKind; role?: SoundKind; first?: string }>();
  const { team: id, kind, role, first } = params;
  const view = useTeam(id);
  const [found, setFound] = useState<TeamSuggestion[] | null>(null);
  const [rules, setRules] = useState<{ all: OwnStyleRule[]; leftOut: number } | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const bringing = useBringing();
  const styleToo = !kind || kind === 'caption-style';

  useEffect(() => {
    if (!id) return;
    const fits = ({ kind: of }: TeamSuggestion) => !kind || of === kind || (kind === 'sound' && of === 'youtube-song');
    teams.suggestions(id).then(
      (all) => {
        const some = all.filter(fits);
        setFound(some);
        // A new team starts with what needs no word on its rights; the rest waits for a tap.
        if (first) setChosen((now) => new Set([...now, ...some.filter((s) => !s.needsRights).map((s) => s.id)]));
      },
      (e) => {
        setFound([]);
        fail(e);
      },
    );
    if (styleToo)
      ownStyle().then(
        ({ rules: all, leftOut }) => {
          setRules({ all, leftOut });
          if (first) setChosen((now) => new Set([...now, ...all.map(ruleKey)]));
        },
        () => setRules({ all: [], leftOut: 0 }),
      );
    else setRules({ all: [], leftOut: 0 });
  }, [id, kind, first, styleToo]);

  if (!view) return null;
  const { team } = view;
  const toggle = (key: string) =>
    setChosen((now) => {
      const next = new Set(now);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  const things = found?.filter((s) => chosen.has(s.id)) ?? [];
  const said = rules?.all.filter((rule) => chosen.has(ruleKey(rule))) ?? [];
  const count = things.length + said.length;
  const finish = () => (first ? goToTeam(id) : router.back());

  const add = async () => {
    if (busy) return;
    const needing = things.filter((s) => s.needsRights);
    if (needing.length > 0 && !(await askRights(team, needing.length === 1 ? needing[0].name : `${needing.length} sounds, fonts or templates`))) return;
    setBusy(true);
    try {
      if (said.length > 0) await shareOwnStyle(id, said);
      const added = things.length > 0 ? await teams.addOwn(id, things.map((s) => s.id), needing.length > 0) : null;
      const names = added?.exists.map((key) => things.find((s) => s.id === key)?.name).filter(Boolean) ?? [];
      const failed = [...(added?.failed ?? []), ...(names.length > 0 ? [`${team.name} already has ${names.join(', ')}.`] : [])];
      if (failed.length > 0) useEngine.setState({ error: failed.join(' ') });
      const went = (added?.items.length ?? 0) + said.length;
      if (navigation.isFocused()) finish();
      if (went > 0) say(`${counted(went, 'thing')} ${went === 1 ? 'is' : 'are'} in ${closed(team.name)}`);
    } catch (e) {
      fail(e);
      setBusy(false);
    }
  };
  const bring = async (from: 'photos' | 'files') => {
    // What was added stands in the list this screen was opened from.
    if (kind && (await addPicked(team, kind, from, role ?? null)) && navigation.isFocused()) router.back();
  };

  const loading = !found || !rules;
  const nothing = !loading && found.length + rules.all.length === 0;
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar left={<GlassButton Icon={X} label={first ? 'Skip' : 'Close'} onPress={finish} />} title={kind ? (TITLES[kind] ?? 'Add') : 'Put in what you have'} subtitle={team.name} />
      <ScrollView contentContainerStyle={styles.content}>
        {kind && FILES[kind] && (
          <View style={styles.sources}>
            {kind === 'image' && <Source Icon={Images} label={gallery} disabled={!!bringing.running} onPress={() => bring('photos')} />}
            <Source Icon={Folder} label="Files" detail={kind === 'image' ? undefined : FILES[kind]} disabled={!!bringing.running} onPress={() => bring('files')} />
          </View>
        )}
        {bringing.running &&
          (bringing.progress ? (
            <ImportProgress progress={bringing.progress} onCancel={() => bringing.running?.stop()} />
          ) : (
            <ActivityIndicator accessibilityLabel="Adding" color={color.muted} />
          ))}
        {(first || !nothing || kind === 'image') && (
          <Text style={styles.text}>
            {first
              ? 'Everyone in the team gets what you leave ticked. Nothing goes before you press Add.'
              : kind === 'image'
                ? "Teams don't share videos, only pictures."
                : 'What you have on this phone and the team does not.'}
          </Text>
        )}
        {loading && <ActivityIndicator accessibilityLabel="Looking for what you have" color={color.muted} style={styles.loading} />}
        {nothing && !(kind && FILES[kind]) && <Text style={styles.text}>There is nothing of yours to put in yet. You can add a logo, music and rules any time.</Text>}
        {rules && rules.all.length > 0 && (
          <Group title="Rules for the AI, word for word">
            {rules.all.map((rule) => (
              <Tick key={ruleKey(rule)} label={rule.name} detail={rule.text} on={chosen.has(ruleKey(rule))} onPress={() => toggle(ruleKey(rule))} />
            ))}
          </Group>
        )}
        {rules && rules.leftOut > 0 && (
          <Text style={styles.text}>
            {counted(rules.leftOut, 'rule')} {rules.leftOut === 1 ? 'names' : 'name'} one of your recordings, so {rules.leftOut === 1 ? 'it stays' : 'they stay'} with you.
          </Text>
        )}
        {GROUPS.map(({ title, kinds }) => {
          const some = found?.filter((s) => kinds.includes(s.kind)) ?? [];
          if (some.length === 0) return null;
          return (
            <Group key={title} title={title}>
              {some.map((s) => (
                <Tick
                  key={s.id}
                  label={s.name}
                  detail={s.kind === 'youtube-song' ? 'From YouTube, shared as a link' : undefined}
                  picture={s.thumbnail}
                  on={chosen.has(s.id)}
                  onPress={() => toggle(s.id)}
                />
              ))}
            </Group>
          );
        })}
      </ScrollView>
      {(first || !nothing) && <View style={[styles.foot, { paddingBottom: Math.max(insets.bottom, 16) }]}>
        {first && <Button kind="raised" label="Skip" disabled={busy} onPress={finish} style={styles.half} />}
        <Button
          label={busy ? 'Adding…' : count > 0 ? `Add ${counted(count, 'thing')}` : 'Add'}
          disabled={busy}
          reason={count > 0 ? null : 'Choose what the team gets first.'}
          onPress={add}
          style={styles.half}
        />
      </View>}
    </View>
  );
}

function Source({ Icon, label, detail, disabled, onPress }: { Icon: LucideIcon; label: string; detail?: string; disabled: boolean; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="button" accessibilityState={{ disabled }} disabled={disabled} onPress={onPress} style={[styles.source, disabled && styles.dimmed]}>
      <Icon size={22} color={color.fg} />
      <Text style={styles.sourceLabel}>{label}</Text>
      {detail && <Text style={styles.sourceDetail}>{detail}</Text>}
    </Pressable>
  );
}

function Tick({ label, detail, picture, on, onPress }: { label: string; detail?: string; picture?: string | null; on: boolean; onPress: () => void }) {
  return (
    <Pressable accessibilityRole="checkbox" accessibilityLabel={label} accessibilityHint={detail} accessibilityState={{ checked: on }} onPress={onPress} style={styles.tick}>
      <View style={[styles.box, on && styles.boxOn]}>{on && <Check size={14} color="#fff" strokeWidth={3} />}</View>
      {picture && <Image source={{ uri: `file://${picture}` }} resizeMode="contain" style={styles.picture} />}
      <View style={styles.words}>
        <Text style={styles.label}>{label}</Text>
        {detail && <Text style={styles.detail}>{detail}</Text>}
      </View>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, paddingBottom: 20, gap: 20 },
  sources: { flexDirection: 'row', gap: 8 },
  source: { flex: 1, borderRadius: 20, backgroundColor: color.panel, alignItems: 'center', gap: 6, paddingVertical: 16, paddingHorizontal: 12 },
  dimmed: { opacity: 0.4 },
  sourceLabel: { color: color.fg, fontFamily: font.medium, fontSize: 14 },
  sourceDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12, textAlign: 'center' },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  loading: { marginTop: 24 },
  tick: { minHeight: 52, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16, paddingVertical: 10 },
  box: { width: 22, height: 22, borderRadius: 7, borderWidth: 1.5, borderColor: '#ffffff59', alignItems: 'center', justifyContent: 'center' },
  boxOn: { borderColor: color.accentStrong, backgroundColor: color.accentStrong },
  picture: { width: 36, height: 36, borderRadius: 8, backgroundColor: color.raised },
  words: { flex: 1, gap: 2 },
  label: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  foot: { flexDirection: 'row', gap: 10, paddingTop: 12, paddingHorizontal: 20, borderTopWidth: 1, borderTopColor: color.hairline },
  half: { flex: 1 },
});
