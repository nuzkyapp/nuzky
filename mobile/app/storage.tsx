import { Paths } from 'expo-file-system';
import { useFocusEffect, useRouter } from 'expo-router';
import { Box, ChevronLeft, FolderOpen, HardDrive, Trash2 } from 'lucide-react-native';
import { useCallback, useState } from 'react';
import { Alert, ScrollView, StyleSheet, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { forgetCoverTile } from '../src/editor/CoverTile';
import { forgetStrips } from '../src/editor/timeline/strips';
import { message, result, useEngine } from '../src/engine';
import { amount } from '../src/errors';
import { say } from '../src/Messages';
import { color } from '../src/theme';
import type { StorageUsage } from '../src/types';
import { GlassButton, Group, NavBar, Row } from '../src/ui';

function freeSpace() {
  try {
    return ` · ${amount(Paths.availableDiskSpace)} free`;
  } catch {
    return '';
  }
}

/** How much of the phone Nuzky takes, each part leading to where it can be made smaller. */
export default function Storage() {
  const insets = useSafeAreaInsets();
  const router = useRouter();
  const [usage, setUsage] = useState<StorageUsage | null>(null);
  const [clearing, setClearing] = useState(false);

  const measure = useCallback(
    () =>
      result<StorageUsage>('storageUsage')
        .then(setUsage)
        .catch((e) => useEngine.setState({ error: message(e) })),
    [],
  );
  useFocusEffect(
    useCallback(() => {
      measure();
    }, [measure]),
  );

  const clear = async () => {
    setClearing(true);
    try {
      const left = await result<number>('clearCache');
      forgetStrips();
      forgetCoverTile();
      say(`Cleared ${amount(Math.max(0, (usage?.cache ?? left) - left))}.`);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    }
    await measure();
    setClearing(false);
  };
  const askClear = () =>
    Alert.alert('Clear the cache?', 'Nuzky makes it again from your videos when it needs it. Your projects and videos stay.', [
      { text: 'Cancel', style: 'cancel' },
      { text: 'Clear', style: 'destructive', onPress: clear },
    ]);

  const size = (bytes?: number) => (bytes === undefined ? '' : amount(bytes));
  const total = usage && usage.projects + usage.trash + usage.models + usage.cache;
  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        left={<GlassButton Icon={ChevronLeft} label="Back to Settings" onPress={() => router.back()} />}
        title="Storage"
        subtitle={total === null ? 'Measuring…' : `${amount(total)} used${freeSpace()}`}
      />
      <ScrollView contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + 24 }]}>
        <Group>
          <Row Icon={FolderOpen} label="Projects and their videos" value={size(usage?.projects)} />
          <Row Icon={Trash2} label="Trash" value={size(usage?.trash)} onPress={() => router.push('/trash')} />
          <Row
            Icon={Box}
            label="Models"
            value={size(usage?.models)}
            onPress={() => router.push({ pathname: '/captions-model', params: { from: 'Storage' } })}
          />
          <Row
            Icon={HardDrive}
            label="Cache"
            value={clearing ? 'Clearing…' : size(usage?.cache)}
            disabled={clearing || !usage}
            onPress={askClear}
          />
        </Group>
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.bg },
  content: { paddingTop: 8, paddingHorizontal: 20, gap: 20 },
});
