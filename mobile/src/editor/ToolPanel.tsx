import { useState, type ReactNode } from 'react';
import { ScrollView, StyleSheet } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { useRoom } from '../layout';
import { LockNote, HEAD_SIDEWAYS, PanelFrame, PanelHead } from './parts';
import { useLock, usePanelSlot } from './state';

/** The head and the edges of a panel. */
const AROUND = 62;
/** The item toolbar under a panel with the phone upright. */
const TOOLBAR = 70;
/** The least the preview with Play keeps with the phone upright. */
const PREVIEW = 260;

/** How tall the controls of a panel over the item toolbar may be, so the preview and the toolbar stay on the screen. */
function useControlsRoom() {
  const { width, height } = useRoom();
  const insets = useSafeAreaInsets();
  return Math.max(100, height - insets.bottom - AROUND - (width > height ? HEAD_SIDEWAYS : TOOLBAR + PREVIEW));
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
  const room = useControlsRoom();
  const slot = usePanelSlot();
  const [tall, setTall] = useState(0);
  return (
    <PanelFrame above={!dock}>
      <PanelHead title={title} detail={detail} mono={mono} right={right} done={done} onClose={onClose} />
      <LockNote reason={lock} />
      {dock || slot ? (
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
