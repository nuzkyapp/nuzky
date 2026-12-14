import { NativeTabs } from 'expo-router/native-tabs';

import { color, font } from '../../src/theme';

export default function Tabs() {
  return (
    <NativeTabs
      tintColor={color.accent}
      iconColor={{ default: color.muted, selected: color.accent }}
      labelStyle={{ default: { fontFamily: font.medium, fontSize: 10, color: color.muted }, selected: { color: color.accent } }}
      backgroundColor={color.panel}>
      <NativeTabs.Trigger name="index">
        <NativeTabs.Trigger.Icon sf="folder" drawable="ic_folder" />
        <NativeTabs.Trigger.Label>Projects</NativeTabs.Trigger.Label>
      </NativeTabs.Trigger>
      <NativeTabs.Trigger name="reels">
        <NativeTabs.Trigger.Icon sf="movieclapper" drawable="ic_movie" />
        <NativeTabs.Trigger.Label>Reels</NativeTabs.Trigger.Label>
      </NativeTabs.Trigger>
      <NativeTabs.Trigger name="style">
        <NativeTabs.Trigger.Icon sf="wand.and.sparkles" drawable="ic_auto_fix" />
        <NativeTabs.Trigger.Label>Style</NativeTabs.Trigger.Label>
      </NativeTabs.Trigger>
      <NativeTabs.Trigger name="settings">
        <NativeTabs.Trigger.Icon sf="gearshape" drawable="ic_settings" />
        <NativeTabs.Trigger.Label>Settings</NativeTabs.Trigger.Label>
      </NativeTabs.Trigger>
      <NativeTabs.Trigger name="search" role="search">
        <NativeTabs.Trigger.Icon drawable="ic_search" />
        <NativeTabs.Trigger.Label>Search</NativeTabs.Trigger.Label>
      </NativeTabs.Trigger>
    </NativeTabs>
  );
}
