import { Image } from 'expo-image';
import { router, useIsFocused } from 'expo-router';
import { Image as ImageIcon, TriangleAlert } from 'lucide-react-native';
import { useEffect } from 'react';
import { PixelRatio, Pressable, StyleSheet, Text, View, type StyleProp, type ViewStyle } from 'react-native';
import { create } from 'zustand';

import { firstFormat, frameGone, thumbnailOf } from '../../../src/lib/coverParts';
import type { CoverView } from '../../../src/lib/types';
import { result, useEngine } from '../engine';
import { sayWhy } from '../Messages';
import { FIXED_TEXT, color, font } from '../theme';
import type { Project } from '../types';

/** The cover is drawn once the project rests this long. */
const SETTLED_MS = 600;

/** The tile's picture, and the project's state it shows; it outlives the tile, which goes when it scrolls out of sight. */
const useDrawn = create<{ epoch?: string; at: string; path: string | null }>(() => ({ at: '', path: null }));

/** Has the picture drawn again, as after the cache it lay in was cleared. */
export const forgetCoverTile = () => useDrawn.setState({ epoch: undefined, at: '', path: null });

/** The cover as it exports, cut to a square tile at the start of the main track, an empty one until there is a cover, or a
 * warning once its frame was cut out of the video. It opens the cover editor; `why` says why it cannot. */
export function CoverTile({
  project,
  size,
  why,
  style,
}: {
  project: Project;
  size: number;
  why: string | null;
  style?: StyleProp<ViewStyle>;
}) {
  const cover = thumbnailOf(project, firstFormat(project));
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const revision = useEngine((s) => s.snapshot?.revision);
  const masks = useEngine((s) => Object.values(s.jobs).filter((j) => j.kind === 'cover-mask' && j.done).length);
  const inFront = useIsFocused();
  const drawn = useDrawn();
  const at = `${epoch} ${revision} ${masks} ${size}`;

  // While the cover editor is open it draws the cover itself; both would take turns decoding the frame.
  useEffect(() => {
    if (!cover || !inFront || useDrawn.getState().at === at) return;
    let live = true;
    const side = size * PixelRatio.get();
    const width = Math.round(cover.format === 'cover_9x16' ? side : (side * 16) / 9);
    const timer = setTimeout(() => {
      result<CoverView & { path: string }>('cover', { thumbnail: cover, width, tile: true, epoch }).then(
        ({ path }) => live && useDrawn.setState({ epoch, at, path }),
        () => live && useDrawn.setState({ epoch, at, path: null }),
      );
    }, SETTLED_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [cover, inFront, size, epoch, at]);

  const gone = !!cover && frameGone(project, cover);
  const picture = cover && !gone && drawn.epoch === epoch ? drawn.path : null;
  const Icon = gone ? TriangleAlert : ImageIcon;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={gone ? 'Edit the cover, which needs another frame' : cover ? 'Edit the cover' : 'Make a cover'}
      accessibilityHint={why ?? undefined}
      accessibilityState={{ disabled: !!why }}
      hitSlop={{ top: 4, bottom: 4 }}
      onPress={() => (why ? sayWhy(why) : router.push('/cover'))}
      style={[styles.tile, { width: size, height: size }, !!why && styles.dimmed, style]}>
      {picture ? (
        <>
          <Image source={{ uri: `file://${picture}` }} cachePolicy="none" contentFit="cover" style={StyleSheet.absoluteFill} />
          <View pointerEvents="none" style={styles.name}>
            <Text maxFontSizeMultiplier={1} style={styles.nameLabel}>
              Cover
            </Text>
          </View>
          <View pointerEvents="none" style={styles.rim} />
        </>
      ) : (
        <>
          <Icon size={16} color={gone ? color.warn : color.muted} />
          <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.label}>
            Cover
          </Text>
        </>
      )}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  tile: {
    borderRadius: 8,
    overflow: 'hidden',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 2,
  },
  label: { color: color.muted, fontFamily: font.regular, fontSize: 10 },
  name: { position: 'absolute', left: 2, right: 2, bottom: 2, borderRadius: 5, backgroundColor: '#00000099', alignItems: 'center' },
  nameLabel: { color: color.fg, fontFamily: font.medium, fontSize: 9, lineHeight: 13 },
  rim: { ...StyleSheet.absoluteFill, borderRadius: 8, borderWidth: 1, borderColor: '#ffffff1a' },
  dimmed: { opacity: 0.4 },
});
