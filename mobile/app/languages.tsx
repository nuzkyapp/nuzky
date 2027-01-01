import { useRouter } from 'expo-router';
import { Check, Search } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { languageGroups, withChosen } from '../../src/lib/languages';
import { AUTO, languageName } from '../../src/lib/transcript';
import { useUndrawnLanguages } from '../src/editor/styles';
import { useLanguageChoice } from '../src/languages';
import { setSettings, useSettings } from '../src/settings';
import { color, field, font } from '../src/theme';
import { SheetHeader } from '../src/ui';

const phone = [Intl.DateTimeFormat().resolvedOptions().locale];

/** The offered languages with a search field: those chosen before and the phone's first, the experimental ones last. */
export default function Languages() {
  const router = useRouter();
  const insets = useSafeAreaInsets();
  const asked = useLanguageChoice((s) => s.asked);
  const [chosen] = useState(() => useSettings.getState().languages);
  const [query, setQuery] = useState('');
  useEffect(() => () => useLanguageChoice.getState().asked?.onClose?.(), []);
  const undrawn = useUndrawnLanguages();
  if (!asked) return null;
  const typed = query.trim();
  const auto = asked.auto && languageName(AUTO).toLowerCase().includes(typed.toLowerCase());
  const groups = languageGroups(chosen, phone, query, [...(asked.without ?? []), ...(undrawn ?? [])]);
  const pick = (code: string) => {
    if (code !== AUTO) setSettings({ languages: withChosen(useSettings.getState().languages, code) });
    router.back();
    if (code !== asked.value) asked.onPick(code);
  };
  const row = (code: string, name: string, native?: string, tagged = false) => (
    <Pressable
      key={code}
      accessibilityRole="button"
      accessibilityState={{ selected: code === asked.value }}
      accessibilityLabel={[name, native !== name && native, tagged && 'experimental'].filter(Boolean).join(', ')}
      onPress={() => pick(code)}
      style={({ pressed }) => [styles.row, pressed && styles.pressed]}>
      <View style={styles.names}>
        <Text style={styles.name}>{name}</Text>
        {!!native && native !== name && <Text style={styles.native}>{native}</Text>}
      </View>
      {tagged && <Text style={styles.native}>Experimental</Text>}
      {code === asked.value && <Check size={18} color={color.accent} />}
    </Pressable>
  );
  return (
    <View collapsable={false} style={styles.sheet}>
      <SheetHeader title={asked.title} grabber={false} onClose={() => router.back()} />
      <View style={styles.search}>
        <Search size={16} color={color.subtle} />
        <TextInput
          value={query}
          onChangeText={setQuery}
          placeholder="Search languages"
          placeholderTextColor={color.muted}
          accessibilityLabel="Search languages"
          returnKeyType="search"
          autoCorrect={false}
          autoCapitalize="none"
          clearButtonMode="while-editing"
          style={styles.input}
        />
      </View>
      <ScrollView keyboardShouldPersistTaps="handled" keyboardDismissMode="on-drag" contentContainerStyle={[styles.list, { paddingBottom: insets.bottom + 24 }]}>
        {auto && row(AUTO, languageName(AUTO))}
        {groups.map((group) => (
          <View key={group.title}>
            <Text accessibilityRole="header" style={styles.title}>
              {group.title}
            </Text>
            {group.experimental && <Text style={styles.note}>Nobody has properly tried these yet.</Text>}
            {group.languages.map((l) => row(l.code, l.name, l.native, l.experimental && !group.experimental))}
          </View>
        ))}
        {!auto && groups.length === 0 && <Text style={styles.none}>No language matches “{typed}”</Text>}
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  sheet: { flex: 1 },
  search: { ...field.box, height: 44, marginHorizontal: 20, marginBottom: 8, paddingHorizontal: 12, flexDirection: 'row', alignItems: 'center', gap: 8 },
  input: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 16, paddingVertical: 0 },
  list: { paddingHorizontal: 20 },
  title: { color: color.muted, fontFamily: font.semibold, fontSize: 13, paddingTop: 18, paddingBottom: 2 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18, paddingBottom: 2 },
  row: { minHeight: 48, flexDirection: 'row', alignItems: 'center', gap: 10 },
  pressed: { opacity: 0.6 },
  names: { flex: 1, flexDirection: 'row', flexWrap: 'wrap', alignItems: 'baseline', columnGap: 8 },
  name: { color: color.fg, fontFamily: font.regular, fontSize: 16 },
  native: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  none: { color: color.muted, fontFamily: font.regular, fontSize: 15, paddingVertical: 24, textAlign: 'center' },
});
