import { useState, type ReactNode } from 'react';
import { ScrollView, StyleSheet, useWindowDimensions } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { LockNote, PanelFrame, PanelHead } from './parts';
import { useLock } from './state';

/** What stands around the controls of a panel over the item toolbar: its head and edges, and the toolbar under it. */
const AROUND = 132;
/** The least the preview with Play keeps, upright and with the phone held sideways. */
const PREVIEW = 260;
const PREVIEW_SIDEWAYS = 130;

/** How tall the controls of a panel over the item toolbar may be, so the preview and the toolbar stay on the screen. */
function useRoom() {
  const { width, height } = useWindowDimensions();
  const insets = useSafeAreaInsets();
  return Math.max(100, height - insets.bottom - AROUND - (width > height ? PREVIEW_SIDEWAYS : PREVIEW));
}

/** A panel with its head and, while the AI edits, why editing is off. A `dock` panel takes the dock's place; the
 * others sit above the item toolbar, and their controls scroll where the screen is too low for them. */
export function ToolPanel({
  title,
  detail,
  mono,
  right,
  done = true,
  dock,
  children,
  onClose,
}: {
  title: string;
  detail?: string;
  mono?: boolean;
  right?: ReactNode;
  done?: boolean;
  dock?: boolean;
  children: ReactNode;
  onClose?: () => void;
}) {
  const lock = useLock();
  const room = useRoom();
  const [tall, setTall] = useState(0);
  return (
    <PanelFrame above={!dock}>
      <PanelHead title={title} detail={detail} mono={mono} right={right} done={done} onClose={onClose} />
      <LockNote reason={lock} />
      {dock ? (
        children
      ) : (
        <ScrollView
          scrollEnabled={tall > room}
          bounces={false}
          keyboardShouldPersistTaps="handled"
          onContentSizeChange={(_, height) => setTall(Math.floor(height))}
          style={[styles.scroll, { maxHeight: room }]}
          contentContainerStyle={styles.controls}>
          {children}
        </ScrollView>
      )}
    </PanelFrame>
  );
}

const EDGE = 16;

const styles = StyleSheet.create({
  scroll: { flexGrow: 0, marginHorizontal: -EDGE, marginVertical: -2 },
  controls: { gap: 8, paddingHorizontal: EDGE, paddingVertical: 2 },
});
