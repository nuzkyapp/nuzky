import { Tabs, type BottomTabBarProps } from 'expo-router/js-tabs';
import { GalleryVerticalEnd, House, LayoutGrid, Search, Settings, SwatchBook } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { Keyboard, Platform, Pressable, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Glass } from '../../src/Glass';
import { hasRail, useLayout } from '../../src/layout';
import { Rail, RailButton, RailCapsule, ToolFace } from '../../src/Rail';
import { HandedButtons, Screen, createHanded } from '../../src/Screen';
import { FIXED_TEXT, color, font } from '../../src/theme';
import { useShownTeam } from '../../src/teams';
import { GlassButton } from '../../src/ui';

const TABS = [
  { name: 'index', label: 'Projects', Icon: LayoutGrid },
  { name: 'reels', label: 'Reels', Icon: GalleryVerticalEnd },
  { name: 'style', label: 'Style', Icon: SwatchBook },
  { name: 'settings', label: 'Settings', Icon: Settings },
] as const;
/** Stands in the place of Style while Home shows a team. */
const TEAM = { name: 'style', label: 'Team', Icon: House } as const;

/** What each tab hands over for the edge with the controls, which the tab bar draws for them all. */
const HANDED = Object.fromEntries([...TABS.map(({ name }) => name), 'search'].map((name) => [name, createHanded()]));

export default function TabsLayout() {
  return (
    <Tabs
      tabBar={(props) => <TabBar {...props} />}
      screenOptions={{ headerShown: false, sceneStyle: { backgroundColor: color.bg } }}
      screenLayout={({ route, children }) => (
        <Screen uses={route.name === 'index' ? 'window' : 'page'} handed={HANDED[route.name]}>
          {children}
        </Screen>
      )}>
      {TABS.map((tab) => (
        <Tabs.Screen key={tab.name} name={tab.name} options={{ title: tab.label }} />
      ))}
      <Tabs.Screen name="search" options={{ title: 'Search' }} />
    </Tabs>
  );
}

function TabBar({ state, emitter, navigateToTab }: BottomTabBarProps) {
  const insets = useSafeAreaInsets();
  const typing = useKeyboardShown();
  const team = useShownTeam();
  const tabs = TABS.map((tab) => (team && tab.name === TEAM.name ? TEAM : tab));
  const rail = hasRail(useLayout());
  const window = useWindowDimensions();
  const tabWidth = (window.width - 2 * EDGE - SEARCH - GAP - 2 * INSET - (TABS.length - 1) * 2) / TABS.length;
  const current = state.routes[state.index]?.name;

  const go = (name: string) => {
    const route = state.routes.find((r) => r.name === name);
    if (!route) return;
    const event = emitter.emit({ type: 'tabPress', target: route.key, canPreventDefault: true });
    if (current !== name && !event.defaultPrevented) navigateToTab(route.key);
  };

  if (typing) return null;
  if (rail)
    return (
      <View pointerEvents="box-none" style={StyleSheet.absoluteFill}>
        <Rail
          low={
            <RailCapsule>
              <View accessibilityRole="tablist">
                {tabs.map(({ name, label, Icon }) => (
                  <ToolFace key={name} role="tab" Icon={Icon} label={label} open={current === name} onPress={() => go(name)} />
                ))}
              </View>
            </RailCapsule>
          }>
          <HandedButtons handed={HANDED[current]} to={0} />
          <RailButton
            Icon={Search}
            label="Search projects"
            selected={current === 'search'}
            tint={current === 'search' ? color.accent : color.fg}
            onPress={() => go('search')}
          />
          <HandedButtons handed={HANDED[current]} from={0} />
        </Rail>
      </View>
    );
  return (
    <View pointerEvents="box-none" style={[styles.bar, { bottom: Math.max(insets.bottom, 16) }]}>
      <Glass radius={31} fill style={styles.capsule}>
        <View accessibilityRole="tablist" style={styles.tabs}>
          {tabs.map(({ name, label, Icon }) => {
            const on = current === name;
            return (
              <Pressable
                key={name}
                accessibilityRole="tab"
                accessibilityLabel={label}
                accessibilityState={{ selected: on }}
                onPress={() => go(name)}
                style={[styles.tab, { width: tabWidth }, on && styles.tabOn]}>
                <Icon size={21} color={on ? color.accent : color.fg} />
                <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={[styles.label, on && styles.labelOn]}>
                  {label}
                </Text>
              </Pressable>
            );
          })}
        </View>
      </Glass>
      <GlassButton
        Icon={Search}
        label="Search projects"
        size={SEARCH}
        iconColor={current === 'search' ? color.accent : color.fg}
        onPress={() => go('search')}
      />
    </View>
  );
}

function useKeyboardShown() {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (Platform.OS !== 'android') return;
    const show = Keyboard.addListener('keyboardDidShow', () => setShown(true));
    const hide = Keyboard.addListener('keyboardDidHide', () => setShown(false));
    return () => {
      show.remove();
      hide.remove();
    };
  }, []);
  return shown;
}

const EDGE = 16;
const SEARCH = 62;
const GAP = 10;
const INSET = 5;

const styles = StyleSheet.create({
  bar: { position: 'absolute', left: EDGE, right: EDGE, flexDirection: 'row', alignItems: 'center', gap: GAP },
  capsule: { flex: 1 },
  tabs: { height: SEARCH, padding: INSET, gap: 2, flexDirection: 'row' },
  tab: { borderRadius: SEARCH / 2 - INSET, gap: 3, alignItems: 'center', justifyContent: 'center' },
  tabOn: { backgroundColor: color.accentTint },
  label: { color: color.fg, fontFamily: font.medium, fontSize: 10 },
  labelOn: { color: color.fg, fontFamily: font.semibold },
});
