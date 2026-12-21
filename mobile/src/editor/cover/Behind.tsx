import { StyleSheet, View } from 'react-native';

import { lookOf, lookPatch, newOutline, type CoverLook } from '../../../../src/lib/coverParts';
import type { Thumbnail, ThumbnailBackground, ThumbnailOutline } from '../../../../src/lib/types';
import { Switch } from '../controls';
import { ColorRow, PanelTabs, SliderRow } from '../parts';
import { changing, editCover, withPerson } from './state';

const COLORS = ['#000000', '#ffffff', '#1c1c1e', '#ffd400', '#ff453a', '#2997ff', '#30d158'];

const LOOKS: { id: CoverLook; label: string }[] = [
  { id: 'filmed', label: 'As filmed' },
  { id: 'blurred', label: 'Blurred' },
  { id: 'color', label: 'Color' },
];

/** Never 0, so dragging it down does not turn the background back to as filmed under the finger. */
const LEAST_BLUR = 1;

const percent = (v: number) => `${v} %`;

/** What is behind the person, and the line around them. */
export function BehindTool({ cover: { background, outline, format } }: { cover: Thumbnail }) {
  const look = lookOf(background);
  const behind = changing((patch: Partial<ThumbnailBackground>) => (cover) => ({
    ...cover,
    background: { ...cover.background, ...patch },
  }));
  const line = changing(
    (patch: Partial<ThumbnailOutline>) => (cover) => (cover.outline ? { ...cover, outline: { ...cover.outline, ...patch } } : null),
  );
  const choose = (to: CoverLook) => {
    if (to === look) return;
    const change = () => behind.onChange(lookPatch(to));
    if (to === 'filmed') change();
    else withPerson(change);
  };
  return (
    <View style={styles.tool}>
      <PanelTabs label="Behind the person" tabs={LOOKS} value={look} onChange={choose} />
      {look === 'blurred' && (
        <>
          <SliderRow
            label="Blur"
            value={Math.round(background.blur * 100)}
            min={LEAST_BLUR}
            max={100}
            format={percent}
            onMove={(v) => behind.onMove({ blur: v / 100 })}
            onDone={(v, key) => behind.onChange({ blur: v / 100 }, key)}
          />
          <SliderRow
            label="Dim"
            value={Math.round(background.dim * 100)}
            min={0}
            max={100}
            format={percent}
            onMove={(v) => behind.onMove({ dim: v / 100 })}
            onDone={(v, key) => behind.onChange({ dim: v / 100 }, key)}
          />
        </>
      )}
      {look === 'color' && (
        <ColorRow
          label="Color"
          colors={COLORS}
          value={background.color}
          onMove={(c) => behind.onMove({ color: c })}
          onPick={(c, key) => behind.onChange({ color: c }, key)}
        />
      )}
      <Switch
        label="Line around person"
        on={[!!outline]}
        onChange={(on) => {
          const change = () => void editCover((cover) => ({ ...cover, outline: on ? newOutline(format) : null }));
          if (on) withPerson(change);
          else change();
        }}
      />
      {outline && (
        <>
          <ColorRow
            label="Line color"
            colors={COLORS}
            value={outline.color.slice(0, 7)}
            onMove={(c) => line.onMove({ color: c })}
            onPick={(c, key) => line.onChange({ color: c }, key)}
          />
          <SliderRow
            label="Line width"
            value={Math.round(outline.width)}
            min={1}
            max={40}
            format={(v) => `${v} px`}
            onMove={(v) => line.onMove({ width: v })}
            onDone={(v, key) => line.onChange({ width: v }, key)}
          />
        </>
      )}
    </View>
  );
}

const styles = StyleSheet.create({ tool: { gap: 10 } });
