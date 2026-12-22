import { useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { BUILT_IN_EFFECTS, MAX_EFFECTS, newEffect, sameEffect, shownParam, withParam, type EffectParam } from '../../../../src/lib/effects';
import type { Effect, EffectValue } from '../../../../src/lib/types';
import { message, useEngine } from '../../engine';
import { sayWhy } from '../../Messages';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { Toggle } from '../../ui';
import { changeClips, showChange, type Change } from '../clipActions';
import { useIssues } from '../looks';
import { ColorRow, LockNote, Note, PanelFrame, PanelHead, SliderRow } from '../parts';
import { endEdits } from '../previewEdits';
import { useLock, type Item } from '../state';
import { TileRow, type Scene, type Tile } from '../Tiles';
import { pictureOnly, useMainItem, useMoment } from './Look';

/** The effects that hit at the start of their clip and die away over it, and how far into the clip each shows best. */
const MOMENTS: Record<string, number> = { flash: 0.04, punch: 0.04, 'light-leak': 0.2 };
/** How long a tile plays its effect. */
const PLAYED_US = 1_200_000;
const COLORS = ['#ffffff', '#ff9a3c', '#ffd60a', '#ff453a', '#ff4fd8', '#2997ff'];

const FULL = `A clip takes up to ${MAX_EFFECTS} effects. Remove one first.`;

/** The effects of the main video under the playhead, from the dock. */
export function EffectsTool({ project }: { project: Project }) {
  const item = useMainItem(project);
  if (item) return <Effects key={item.clip.id} project={project} item={item} dock />;
  return (
    <PanelFrame>
      <PanelHead title="Effects" />
      <Text style={styles.empty}>Add a video first.</Text>
    </PanelFrame>
  );
}

/** The effects of the selected video, picture or adjustment layer. */
export const EffectsPanel = ({ project, item }: { project: Project; item: Item }) => (
  <Effects key={item.clip.id} project={project} item={item} />
);

/**
 * Nuzky's effects on the clip's own picture, those it has with a check, and the settings of the one chosen. An effect the
 * list does not have, a plugin's or a second one of a kind, stands before them.
 */
function Effects({ project, item, dock }: { project: Project; item: Item; dock?: boolean }) {
  const lock = useLock();
  const { clip } = item;
  const effects = clip.effects ?? [];
  const [chosen, choose] = useState(0);
  const open = Math.min(chosen, effects.length - 1);
  const rest = useMoment(clip);
  useEffect(() => endEdits, []);

  const change =
    (to: (effects: Effect[]) => Effect[] | null): Change =>
    ({ clip }) => {
      const next = to(clip.effects ?? []);
      return next && { type: 'setEffects', clipId: clip.id, effects: next };
    };
  const apply = (to: (effects: Effect[]) => Effect[] | null, key?: string) =>
    changeClips([clip.id], change(to), key)
      .catch((e) => useEngine.setState({ error: message(e) }))
      .finally(() => key && endEdits());

  const only = pictureOnly(project, item);
  const sceneOf = (effect: Effect): Scene => {
    const share = effect.plugin === BUILT_IN_EFFECTS[0].plugin ? MOMENTS[effect.effect] : undefined;
    const atUs = share === undefined ? rest : clip.startUs + clip.durationUs * share;
    const fromUs = share === undefined ? rest : clip.startUs;
    const untilUs = Math.min(fromUs + PLAYED_US, clip.startUs + clip.durationUs);
    return { cmds: [...only, { type: 'setEffects', clipId: clip.id, effects: [effect] }], atUs, fromUs, untilUs };
  };
  const listed = BUILT_IN_EFFECTS.map((def) => ({ def, at: effects.findIndex((e) => sameEffect(e, def)) }));
  const own = effects.flatMap((effect, i): Tile[] =>
    listed.some(({ at }) => at === i)
      ? []
      : [{ id: `own:${i}`, label: effect.name, scene: sceneOf(effect), on: i === open, checked: true, onPress: () => choose(i) }],
  );
  const tiles: Tile[] = [
    ...own,
    ...listed.map(({ def, at }): Tile => {
      const has = at >= 0;
      const add = () => {
        choose(effects.length);
        apply((now) => (now.some((e) => sameEffect(e, def)) || now.length >= MAX_EFFECTS ? null : [...now, newEffect(def)]));
      };
      return {
        id: def.id,
        label: def.name,
        scene: sceneOf(has ? effects[at] : newEffect(def)),
        on: has && at === open,
        checked: has,
        why: has ? null : (lock ?? (effects.length >= MAX_EFFECTS ? FULL : null)),
        onPress: () => (has ? choose(at) : add()),
      };
    }),
  ];
  const shown = effects[open];
  const remove = () => {
    choose(Math.max(0, open - 1));
    apply((now) => now.filter((e, i) => i !== open || e.plugin !== shown.plugin || e.effect !== shown.effect));
  };
  return (
    <PanelFrame above={!dock} gap={10}>
      <PanelHead
        title="Effects"
        detail={shown?.name}
        right={
          shown && (
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={`Remove ${shown.name}`}
              accessibilityHint={lock ?? undefined}
              accessibilityState={{ disabled: !!lock }}
              hitSlop={7}
              onPress={() => (lock ? sayWhy(lock) : remove())}
              style={[styles.remove, lock && styles.off]}>
              <Text style={styles.removeLabel}>Remove</Text>
            </Pressable>
          )
        }
      />
      <LockNote reason={lock} />
      <TileRow label="Effects" project={project} tiles={tiles} moving />
      {shown && (
        <Settings
          key={`${open}:${shown.plugin}/${shown.effect}`}
          clip={clip}
          effect={shown}
          disabled={!!lock}
          onMove={(id, value) =>
            showChange(
              [clip.id],
              change((now) => withParam(now, open, id, value)),
            )
          }
          onChange={(id, value, key) => apply((now) => withParam(now, open, id, value), key)}
        />
      )}
    </PanelFrame>
  );
}

function Settings({
  clip,
  effect,
  disabled,
  onMove,
  onChange,
}: {
  clip: Clip;
  effect: Effect;
  disabled: boolean;
  onMove: (id: string, value: EffectValue) => void;
  onChange: (id: string, value: EffectValue, key?: string) => void;
}) {
  const issue = useIssues((s) =>
    s.effects.find((i) => i.plugin === effect.plugin && i.effect === effect.effect && i.clipIds.includes(clip.id)),
  );
  if (issue)
    return <Note text={`${effect.name} ${issue.broken ? "doesn't work" : "isn't"} on this phone, so the clip is drawn without it.`} />;
  const params = BUILT_IN_EFFECTS.find((def) => sameEffect(effect, def))?.params ?? [];
  return params.map((param) => (
    <Param
      key={param.id}
      param={param}
      value={shownParam(param, effect)}
      disabled={disabled}
      onMove={(v) => onMove(param.id, v)}
      onChange={(v, key) => onChange(param.id, v, key)}
    />
  ));
}

function Param({
  param,
  value,
  disabled,
  onMove,
  onChange,
}: {
  param: EffectParam;
  value: EffectValue;
  disabled: boolean;
  onMove: (value: EffectValue) => void;
  onChange: (value: EffectValue, key?: string) => void;
}) {
  if (param.type === 'number')
    return (
      <SliderRow
        label={param.label}
        value={value as number}
        min={param.min}
        max={param.max}
        step={param.step}
        disabled={disabled}
        format={(v) => `${v}${param.unit === 'px' ? ' px' : (param.unit ?? '')}`}
        onMove={onMove}
        onDone={onChange}
      />
    );
  if (param.type === 'color')
    return <ColorRow label={param.label} colors={COLORS} value={value as string} disabled={disabled} onMove={onMove} onPick={onChange} />;
  return (
    <View style={styles.row}>
      <Text style={styles.label}>{param.label}</Text>
      <Toggle label={param.label} value={value as boolean} disabled={disabled} onChange={(on) => onChange(on)} />
    </View>
  );
}

const styles = StyleSheet.create({
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  row: { minHeight: 32, flexDirection: 'row', alignItems: 'center', gap: 10 },
  label: { flex: 1, marginLeft: 2, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  remove: { height: 30, paddingHorizontal: 12, borderRadius: 15, backgroundColor: color.raised, justifyContent: 'center' },
  removeLabel: { color: color.danger, fontFamily: font.medium, fontSize: 12 },
  off: { opacity: 0.4 },
});
