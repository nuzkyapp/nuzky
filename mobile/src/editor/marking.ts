import { leaveDrawing, undoPoint, useMasks } from './MaskPen';
import { leaveMarking, undoStroke, useObject } from './ObjectBrush';

/** What the fingers mark on the preview now, before it is in the project. */
type Marking = {
  /** Puts it away as Back does; what is finished is kept. */
  leave: () => void;
  /** Takes the last step back, null before the first one. */
  undo: (() => void) | null;
};

/** The mask being drawn or the object being marked, whose steps Undo and Back take before those of the project; null while
 * there is neither. */
export function useMarking(): Marking | null {
  const points = useMasks((s) => s.drawing?.points.length ?? null);
  const strokes = useObject((s) => s.marking?.before.length ?? null);
  if (points !== null) return { leave: leaveDrawing, undo: points > 0 ? undoPoint : null };
  return strokes === null ? null : { leave: leaveMarking, undo: strokes > 0 ? undoStroke : null };
}
