import {
  ArrowDown,
  ArrowDownToLine,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  ArrowUpFromLine,
  Ban,
  Bell,
  Blend,
  Droplet,
  FlipHorizontal2,
  Keyboard,
  PanelLeft,
  PartyPopper,
  RotateCw,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
} from 'lucide-react-native';

import { ANIMATIONS } from '../../../../src/lib/presets';
import { animationScene } from '../../../../src/lib/tileScenes';
import type { AnimationKind } from '../../../../src/lib/types';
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
