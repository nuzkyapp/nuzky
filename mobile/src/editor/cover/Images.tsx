import { Image } from 'expo-image';
import { Folder, Images as Photos, Plus, RotateCcw, Trash2, type LucideIcon } from 'lucide-react-native';
import { useState } from 'react';
import { ActivityIndicator, Pressable, StyleSheet, Text, View } from 'react-native';

import { MAX_OVERLAYS, overlayPlace } from '../../../../src/lib/coverParts';
import type { Thumbnail } from '../../../../src/lib/types';
import { fileUri, sessionEpoch, useEngine } from '../../engine';
import { FIXED_TEXT, color, font } from '../../theme';
import type { Project } from '../../types';
import { fail } from '../controls';
import { pickFiles, pickPicture, picking, type Asset } from '../panels/Media';
import { Action, SideRow } from '../parts';
import { PlaceSliders } from './Place';
import { addImage, choose, editCover, imageIndex, imagePart, placedPart, removePart, useCover } from './state';

const FULL = `A cover takes up to ${MAX_OVERLAYS} images.`;

/** The images on the cover, such as a logo, and the size and place of the selected one; without one selected, the
 * pictures to add. */
export function ImageTool({ project, cover }: { project: Project; cover: Thumbnail }) {
  const at = imageIndex(useCover((s) => s.selected));
  const [asked, setAsked] = useState(false);
  const overlays = cover.overlays ?? [];
  const overlay = at === null ? undefined : overlays[at];
  const assetOf = (id: string) => project.assets.find((a) => a.id === id);
  const adding = overlays.length === 0 || (asked && !overlay);
  const asset = overlay && assetOf(overlay.assetId);
  return (
    <View style={styles.tool}>
      {overlays.length > 0 && (
        <SideRow>
          {(reveal) => (
            <>
              {overlays.map((o, i) => {
                const image = assetOf(o.assetId);
                const on = i === at;
                return (
                  <Pressable
                    key={i}
                    accessibilityRole="radio"
                    accessibilityLabel={image?.name ?? 'Missing image'}
                    accessibilityState={{ selected: on }}
                    onPress={() => choose(imagePart(i))}
                    onLayout={on ? reveal : undefined}
                    style={[styles.tile, on && styles.tileOn]}>
                    <Image source={image && { uri: fileUri(image.path) }} contentFit="contain" style={styles.picture} />
                  </Pressable>
                );
              })}
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Add image"
                accessibilityHint={overlays.length >= MAX_OVERLAYS ? FULL : undefined}
                accessibilityState={{ disabled: overlays.length >= MAX_OVERLAYS, expanded: adding }}
                onPress={() => {
                  if (overlays.length >= MAX_OVERLAYS) return useEngine.setState({ error: FULL });
                  choose(null);
                  setAsked(true);
                }}
                style={[styles.tile, overlays.length >= MAX_OVERLAYS && styles.off]}>
                <Plus size={18} color={color.fg} />
              </Pressable>
            </>
          )}
        </SideRow>
      )}
      {adding && <Sources project={project} />}
      {overlay && at !== null && (
        <>
          <PlaceSliders key={at} part={imagePart(at)} transform={overlay.transform} />
          <View style={styles.actions}>
            {asset && (
              <Action
                label="Reset"
                Icon={RotateCcw}
                onPress={() => editCover(placedPart(imagePart(at), overlayPlace(cover.format, asset)))}
              />
            )}
            <Action label="Remove" Icon={Trash2} onPress={() => removePart(imagePart(at))} />
          </View>
        </>
      )}
    </View>
  );
}

/** Where an image comes from: Photos, Files, or the pictures the project has. */
function Sources({ project }: { project: Project }) {
  const busy = picking((s) => s.running !== null);
  const images = project.assets.filter((a) => a.kind === 'image');
  const bring = (pick: () => Promise<Asset | undefined | null>) => async () => {
    if (busy) return;
    const epoch = sessionEpoch();
    // The user may switch to the other cover while the picture still downloads.
    const { format } = useCover.getState();
    try {
      const asset = await pick();
      if (asset && epoch === sessionEpoch()) await addImage(asset, format);
    } catch (e) {
      fail(e);
    }
  };
  return (
    <SideRow>
      {() => (
        <>
          <Source Icon={Photos} label="Photos" busy={busy} onPress={bring(pickPicture)} />
          <Source
            Icon={Folder}
            label="Files"
            busy={busy}
            onPress={bring(() => pickFiles(['image/*']).then((all) => all.find((a) => a.kind === 'image')))}
          />
          {images.map((image) => (
            <Pressable
              key={image.id}
              accessibilityRole="button"
              accessibilityLabel={`Add ${image.name}`}
              onPress={() => addImage(image)}
              style={[styles.source, styles.pictured]}>
              <Image source={{ uri: fileUri(image.path) }} contentFit="contain" style={styles.picture} />
            </Pressable>
          ))}
        </>
      )}
    </SideRow>
  );
}

function Source({ Icon, label, busy, onPress }: { Icon: LucideIcon; label: string; busy: boolean; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`Add an image from ${label}`}
      accessibilityState={{ busy, disabled: busy }}
      disabled={busy}
      onPress={onPress}
      style={styles.source}>
      {busy ? <ActivityIndicator size="small" color={color.fg} /> : <Icon size={20} color={color.accent} />}
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.label}>
        {label}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  tool: { gap: 10 },
  tile: {
    width: 48,
    height: 48,
    borderRadius: 10,
    borderWidth: 1.5,
    borderColor: 'transparent',
    padding: 4,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  tileOn: { borderColor: color.accent, backgroundColor: '#2997ff26' },
  picture: { width: '100%', height: '100%' },
  source: {
    width: 76,
    height: 64,
    borderRadius: 12,
    gap: 6,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
  pictured: { padding: 6 },
  label: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  actions: { flexDirection: 'row', gap: 8 },
  off: { opacity: 0.4 },
});
