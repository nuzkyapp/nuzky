import { leaveDrawing, undoPoint, useMasks } from './MaskPen';

/** What the fingers mark on the preview now, before it is in the project. */
type Marking = {
  /** Puts it away as Back does; what is finished is kept. */
  leave: () => void;
  /** Takes the last step back, null before the first one. */
  undo: (() => void) | null;
};

/** The mask being drawn, whose steps Undo and Back take before those of the project; null while nothing is marked. */
export function useMarking(): Marking | null {
  const points = useMasks((s) => s.drawing?.points.length ?? null);
  return points === null ? null : { leave: leaveDrawing, undo: points > 0 ? undoPoint : null };
}
