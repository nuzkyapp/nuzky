import {
  ArrowDown,
  ArrowDownToLine,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  ArrowUpDown,
  ArrowUpFromLine,
  Ban,
  Bell,
  Blend,
  Droplet,
  Eye,
  FlipHorizontal2,
  HeartPulse,
  Keyboard,
  PanelLeft,
  PartyPopper,
  RotateCw,
  Squircle,
  Vibrate,
  Waves,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
} from 'lucide-react-native';

import { ANIMATIONS, LOOPS } from '../../../../src/lib/presets';
import { animationScene, loopOf, loopScene } from '../../../../src/lib/tileScenes';
import type { AnimationKind, LoopAnimation, LoopKind } from '../../../../src/lib/types';
import type { Clip, Project } from '../../types';
import { useLock } from '../state';
import { TileRow } from '../Tiles';

const ICONS: Record<AnimationKind, LucideIcon> = {
  fade: Blend,
  zoomIn: ZoomIn,
  zoomOut: ZoomOut,
  slideUp: ArrowUp,
  slideDown: ArrowDown,
  slideLeft: ArrowLeft,
  slideRight: ArrowRight,
  pop: PartyPopper,
  typewriter: Keyboard,
  blur: Droplet,
  spin: RotateCw,
  swing: Bell,
  bounce: ArrowDownToLine,
  flip: FlipHorizontal2,
  wipe: PanelLeft,
  rise: ArrowUpFromLine,
};

/** The animations a clip can start or end with, each playing on the clip itself for `durationUs`. */
export function AnimationTiles({
  project,
  clip,
  slot,
  durationUs,
  onPick,
}: {
  project: Project;
  clip: Clip;
  slot: 'in' | 'out';
  durationUs: number;
  onPick: (kind: AnimationKind | null) => void;
}) {
  const lock = useLock();
  const chosen = (slot === 'in' ? clip.animIn : clip.animOut)?.kind ?? null;
  const none = { id: 'none', label: 'None', Icon: Ban, on: !chosen, why: lock, onPress: () => chosen && onPick(null) };
  const kinds = ANIMATIONS.filter((a) => clip.content.type === 'text' || !a.textOnly);
  const tiles = kinds.map(({ kind, label }) => ({
    id: kind,
    label,
    Icon: ICONS[kind],
    scene: animationScene(clip, slot, kind, durationUs),
    on: kind === chosen,
    why: lock,
    onPress: () => kind !== chosen && onPick(kind),
  }));
  return (
    <TileRow key={slot} label={slot === 'in' ? 'Entry animation' : 'Exit animation'} project={project} tiles={[none, ...tiles]} frames />
  );
}

const LOOP_ICONS: Record<LoopKind, LucideIcon> = {
  pulse: HeartPulse,
  bounce: ArrowDownToLine,
  float: ArrowUpDown,
  sway: Waves,
  shake: Vibrate,
  jelly: Squircle,
  blink: Eye,
  spin: RotateCw,
};

/** The movements a clip can repeat while it shows, each playing on the clip itself. */
export function LoopTiles({ project, clip, onPick }: { project: Project; clip: Clip; onPick: (loop: LoopAnimation | null) => void }) {
  const lock = useLock();
  const chosen = clip.animLoop?.kind ?? null;
  const none = { id: 'none', label: 'None', Icon: Ban, on: !chosen, why: lock, onPress: () => chosen && onPick(null) };
  const tiles = LOOPS.map((preset) => ({
    id: preset.kind,
    label: preset.label,
    Icon: LOOP_ICONS[preset.kind],
    scene: loopScene(clip, preset),
    on: preset.kind === chosen,
    why: lock,
    onPress: () => preset.kind !== chosen && onPick(loopOf(clip, preset)),
  }));
  return <TileRow key="loop" label="Looping animation" project={project} tiles={[none, ...tiles]} frames />;
}
