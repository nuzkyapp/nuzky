import { StyleSheet, Text, View } from 'react-native';

import { SHARED } from '../src/telemetry';
import { color, font, type } from '../src/theme';
import { FitSheet, SheetScroll } from '../src/ui';

const EXAMPLE = `Export failed: MEDIA_UNREADABLE
File 1 (video, 4 clips): mov · hevc 1080×1920 29.97 fps VFR · rotated 90° · aac 48 kHz · iPhone 15 Pro
Nuzky 1.0.0 · iOS 26.1 · iPhone 17 · 8 GB
Before it: import 2 files · user splitClip · job captions done · job export started`;

/** What goes to Nuzky's author, in full, with a report as it is sent. */
export default function ReportExample() {
  return (
    <FitSheet title="What is sent">
      <SheetScroll upTo={0.75} style={styles.content}>
        {Object.values(SHARED).map(({ label, detail }) => (
          <View key={label} style={styles.part}>
            <Text style={styles.label}>{label}</Text>
            <Text style={styles.detail}>{detail}</Text>
          </View>
        ))}
        <Text style={styles.label}>Example of a problem report</Text>
        <Text selectable style={[type.measure, styles.example]}>
          {EXAMPLE}
        </Text>
        <Text style={styles.detail}>
          Never tied to your name, email or account. Stop sharing any time in Settings, Privacy, which also shows the newest of what this
          phone sent, word for word, and deletes all of it.
        </Text>
      </SheetScroll>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 20, gap: 12 },
  part: { gap: 3 },
  label: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  example: { color: color.fg, fontSize: 11, lineHeight: 17, padding: 12, borderRadius: 12, backgroundColor: color.well },
});
