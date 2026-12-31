import { Button, Host, Menu, Rectangle, Section } from '@expo/ui/swift-ui';
import { accessibilityLabel, contentShape, opacity, shapes } from '@expo/ui/swift-ui/modifiers';
import type { ReactNode } from 'react';
import { Keyboard, Platform, Pressable, StyleSheet, View, type StyleProp, type ViewStyle } from 'react-native';

import { withChosen, yoursFirst, type Language } from '../../src/lib/languages';
import { showActionSheet } from './ActionSheet';
import { setSettings, useSettings } from './settings';

/** Those the user chose before and the phone's own, apart from the rest. */
export const yours = (languages: Language[], chosen: string[]) => yoursFirst(languages, chosen, [Intl.DateTimeFormat().resolvedOptions().locale]);

type Props = {
  /** What the language is for, such as "Language". */
  label: string;
  languages: Language[];
  value: string;
  onChange: (code: string) => void;
  style: StyleProp<ViewStyle>;
  children: ReactNode;
};

/** A row that opens the system's drop-down menu of languages, the user's own first. */
export function LanguageMenu({ label, languages, value, onChange, style, children }: Props) {
  const { yours: first, others } = yours(languages, useSettings((s) => s.languages));
  const named = `${label}, ${languages.find(([code]) => code === value)?.[1] ?? ''}`;
  const pick = (code: string) => {
    Keyboard.dismiss();
    setSettings({ languages: withChosen(useSettings.getState().languages, code) });
    onChange(code);
  };
  if (Platform.OS !== 'ios') {
    const all = [...first, ...others];
    const ask = () => showActionSheet({ title: label, options: [...all.map(([, name]) => name), 'Cancel'], cancelButtonIndex: all.length }, (i) => i < all.length && pick(all[i][0]));
    return (
      <Pressable accessibilityRole="button" accessibilityLabel={named} onPress={ask} style={style}>
        {children}
      </Pressable>
    );
  }
  const items = (some: Language[]) => some.map(([code, name]) => <Button key={code} label={name} systemImage={code === value ? 'checkmark' : undefined} onPress={() => pick(code)} />);
  return (
    <View style={style}>
      {children}
      <Host style={StyleSheet.absoluteFill} colorScheme="dark">
        <Menu label={<Rectangle modifiers={[opacity(0.001), contentShape(shapes.rectangle())]} />} modifiers={[accessibilityLabel(named)]}>
          {first.length > 0 && <Section title="Your languages">{items(first)}</Section>}
          {others.length > 0 && <Section title={first.length > 0 ? 'More languages' : undefined}>{items(others)}</Section>}
        </Menu>
      </Host>
    </View>
  );
}
