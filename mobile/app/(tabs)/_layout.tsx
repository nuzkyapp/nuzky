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
      <NativeTabs.Trigger name="settings">
        <NativeTabs.Trigger.Icon sf="gearshape" drawable="ic_settings" />
        <NativeTabs.Trigger.Label>Settings</NativeTabs.Trigger.Label>
      </NativeTabs.Trigger>
      <NativeTabs.Trigger name="search" role="search">
        <NativeTabs.Trigger.Label>Search</NativeTabs.Trigger.Label>
      </NativeTabs.Trigger>
    </NativeTabs>
  );
}
