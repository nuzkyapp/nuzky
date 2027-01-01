import { useLocalSearchParams, useNavigation, useRouter } from 'expo-router';
import { Check, CircleMinus, TriangleAlert } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActivityIndicator, Image, Keyboard, Platform, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { freeTemplateName } from '../../src/lib/templateNames';
import type { PlannedClip, TemplateInfo, TemplatePlan } from '../../src/lib/types';
import { KeyboardRoom } from '../src/editor/parts';
import { useThumb } from '../src/editor/panels/Media';
import { fail, message, result, sameProject, useEngine } from '../src/engine';
import { say } from '../src/Messages';
import { useKeyboardHeight } from '../src/phone';
import { loadOwnTemplates, useOwnTemplates } from '../src/team/templates';
import { color, field, font, time } from '../src/theme';
import { Button, SheetHeader } from '../src/ui';

const MAX_NAME = 80;

/** Keeps a project as a template: its name, which shots take new footage each time and what belongs in them, and what stays. */
export default function SaveTemplate() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const keyboard = useKeyboardHeight();
  const navigation = useNavigation();
  const { path, name: suggested = '', from } = useLocalSearchParams<{ path: string; name?: string; from?: 'home' }>();
  const own = useOwnTemplates();
  const [typed, setTyped] = useState<string | null>(null);
  const [plan, setPlan] = useState<TemplatePlan | null>(null);
  const [empty, setEmpty] = useState<Set<number>>(new Set());
  const [names, setNames] = useState<Record<number, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    result<TemplatePlan>('templatePlan', { path }).then(
      (read) => {
        if (!live) return;
        setPlan(read);
        setEmpty(new Set(read.clips.flatMap((c, i) => (c.empty ? [i] : []))));
        setNames(Object.fromEntries(read.clips.flatMap((c, i) => (c.shotName ? [[i, c.shotName]] : []))));
      },
      (e) => live && setError(message(e)),
    );
    return () => {
      live = false;
    };
  }, [path]);

  const name = typed ?? freeTemplateName(suggested, own);
  const taken = own?.some((t) => !t.builtIn && t.name.toLowerCase() === name.trim().toLowerCase()) ?? false;
  const why = !name.trim()
    ? 'Give the template a name.'
    : !plan
      ? 'Reading the project…'
      : plan.clips.length === 0
        ? 'The project has no video or photo.'
        : empty.size === 0
          ? 'Check at least one shot, so there is a place for new footage.'
          : null;

  const toggle = (i: number) =>
    setEmpty((now) => {
      const next = new Set(now);
      if (!next.delete(i)) next.add(i);
      return next;
    });

  const save = async () => {
    if (busy || !plan) return;
    Keyboard.dismiss();
    setBusy(true);
    setError(null);
    try {
      const shots = plan.clips.flatMap((c, i) => (empty.has(i) ? [{ clipId: c.clipIds[0], name: names[i]?.trim() || null }] : []));
      const saved = await result<TemplateInfo>('saveTemplate', { path, name: name.trim(), empty: shots, replace: taken });
      if (navigation.isFocused()) router.back();
      // Over the editor the templates would open a second one on top of it.
      if (from === 'home') say(`Saved “${saved.name}” as a template.`, { label: 'Show', run: () => router.push('/templates') });
      else say(`Saved “${saved.name}” as a template. New project starts from it.`);
      void loadOwnTemplates();
    } catch (e) {
      // Closed meanwhile, nothing on the screen would say it.
      if (!navigation.isFocused()) return fail(e);
      setError(message(e));
      setBusy(false);
    }
  };

  return (
    <View collapsable={false} style={styles.sheet}>
      <SheetHeader title="Save as a template" grabber={false} onClose={() => router.back()} />
      <ScrollView keyboardShouldPersistTaps="handled" keyboardDismissMode="on-drag" automaticallyAdjustKeyboardInsets contentContainerStyle={styles.content}>
        <TextInput
          value={name}
          onChangeText={setTyped}
          maxLength={MAX_NAME}
          editable={!busy}
          selectTextOnFocus
          returnKeyType="done"
          accessibilityLabel="Name of the template"
          placeholder="Name"
          placeholderTextColor={color.muted}
          selectionColor={color.accent}
          style={styles.name}
        />
        {taken && (
          <View style={styles.line}>
            <TriangleAlert size={16} color={color.warn} />
            <Text style={styles.stays}>This replaces your template “{name.trim()}”.</Text>
          </View>
        )}
        <View style={styles.head}>
          <Text accessibilityRole="header" style={styles.title}>
            New footage each time
          </Text>
          {!!plan?.clips.length && (
            <Text style={styles.count}>
              {empty.size} of {plan.clips.length}
            </Text>
          )}
        </View>
        {!plan && !error && <ActivityIndicator color={color.muted} style={styles.waiting} />}
        {!!plan?.clips.length && (
          <View style={styles.shots}>
            {plan.clips.map((clip, i) => (
              <Shot
                key={clip.clipIds[0]}
                path={path}
                clip={clip}
                on={empty.has(i)}
                first={i === 0}
                unnamed={`Shot ${[...empty].filter((j) => j < i).length + 1}`}
                name={names[i] ?? ''}
                onToggle={() => toggle(i)}
                onName={(text) => setNames((now) => ({ ...now, [i]: text }))}
              />
            ))}
          </View>
        )}
        {!!plan?.stays.length && (
          <Text style={styles.stays}>
            <Text style={styles.muted}>Stays: </Text>
            {plan.stays.join(', ')}
          </Text>
        )}
        {plan?.leftOut.map((text) => (
          <View key={text} style={styles.line}>
            <CircleMinus size={16} color={color.muted} />
            <Text style={[styles.stays, styles.muted]}>
              Left out: {text[0].toLowerCase()}
              {text.slice(1)}
            </Text>
          </View>
        ))}
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: keyboard > 0 && Platform.OS === 'ios' ? keyboard + 12 : Math.max(insets.bottom, 16) }]}>
        {error && (
          <Text accessibilityRole="alert" style={styles.error}>
            {error}
          </Text>
        )}
        <Button label={busy ? 'Saving…' : taken ? 'Replace template' : 'Save template'} disabled={busy} reason={why} onPress={save} />
        {Platform.OS === 'android' && <KeyboardRoom />}
      </View>
    </View>
  );
}

/** A shot of the project: a checked one is empty in the template and can say what belongs there. */
function Shot({ path, clip, on, first, unnamed, name, onToggle, onName }: { path: string; clip: PlannedClip; on: boolean; first: boolean; unnamed: string; name: string; onToggle: () => void; onName: (text: string) => void }) {
  // Only the open project's media has pictures here.
  const asset = useEngine((s) => (sameProject(s.snapshot?.path, path) ? s.snapshot?.project.assets.find((a) => a.id === clip.assetId) : undefined));
  const thumb = useThumb(asset);
  const when = `${time(clip.durationUs, true)} at ${time(clip.startUs)}`;
  return (
    <View style={[styles.shot, !first && styles.divided]}>
      <Pressable
        accessibilityRole="checkbox"
        accessibilityLabel={`${clip.name}, ${when}, is new each time`}
        accessibilityState={{ checked: on }}
        onPress={onToggle}
        style={styles.check}>
        <View style={[styles.box, on && styles.boxOn]}>{on && <Check size={14} color="#fff" strokeWidth={3} />}</View>
      </Pressable>
      {thumb && <Image source={{ uri: thumb }} style={styles.thumb} />}
      <View style={styles.words}>
        {on ? (
          <TextInput
            value={name}
            onChangeText={onName}
            maxLength={MAX_NAME}
            returnKeyType="done"
            placeholder={`${unnamed}: what to film`}
            placeholderTextColor={color.muted}
            accessibilityLabel={`What belongs in the shot of ${clip.name}`}
            selectionColor={color.accent}
            style={styles.what}
          />
        ) : (
          <Text style={styles.what}>Stays in the template</Text>
        )}
        <Text numberOfLines={1} ellipsizeMode="middle" style={styles.detail}>
          {clip.name} · {when}
        </Text>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  sheet: { flex: 1, backgroundColor: color.panel },
  content: { paddingHorizontal: 16, paddingBottom: 16, gap: 12 },
  name: { ...field.box, minHeight: 48, paddingHorizontal: 14, color: color.fg, fontFamily: font.regular, fontSize: 16 },
  head: { flexDirection: 'row', alignItems: 'baseline', justifyContent: 'space-between', paddingTop: 8, paddingHorizontal: 4 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  count: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  waiting: { paddingVertical: 24 },
  shots: { borderRadius: 20, backgroundColor: '#ffffff0a', overflow: 'hidden' },
  shot: { minHeight: 64, flexDirection: 'row', alignItems: 'center', gap: 10, paddingRight: 14 },
  divided: { borderTopWidth: 1, borderTopColor: color.hairline },
  check: { width: 52, minHeight: 64, alignItems: 'center', justifyContent: 'center' },
  box: { width: 22, height: 22, borderRadius: 6, borderWidth: 1.5, borderColor: color.muted, alignItems: 'center', justifyContent: 'center' },
  boxOn: { backgroundColor: color.accentStrong, borderColor: color.accentStrong },
  thumb: { width: 36, height: 48, borderRadius: 6, backgroundColor: color.raised },
  words: { flex: 1, paddingVertical: 8 },
  what: { minHeight: 28, paddingVertical: 2, color: color.fg, fontFamily: font.medium, fontSize: 15 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  line: { flexDirection: 'row', gap: 8, paddingHorizontal: 4 },
  stays: { flexShrink: 1, paddingHorizontal: 4, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  muted: { color: color.muted },
  error: { color: color.danger, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  footer: { paddingHorizontal: 16, paddingTop: 12, gap: 10, borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: color.hairline },
});
