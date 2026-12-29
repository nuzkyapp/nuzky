import { Plus } from "lucide-react";
import { shotAt } from "../../lib/shots";
import { useLockWhy, useEditor } from "../../lib/store";
import { formatDuration } from "../../lib/time";
import { pickAndFill } from "../panel/assets";
import { Button } from "../ui";

/** Over an empty shot of a template the paused preview names what belongs there and takes it. */
export function EmptyShotHint() {
  const playing = useEditor((s) => s.playing);
  const dragging = useEditor((s) => !!(s.assetDrag ?? s.fileDrag));
  const shot = useEditor((s) => (s.snap ? shotAt(s.snap.project, s.timeUs) : undefined));
  const lockWhy = useLockWhy();
  const locked = lockWhy !== null;
  if (!shot || playing || dragging) return null;
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-[8%] z-20 flex flex-col items-center gap-2 px-3 text-center" data-empty-shot={shot.clip.id}>
      <p className="max-w-full rounded-md bg-black/70 px-2 py-1 text-[12px] font-medium text-white">
        {shot.asset.name} <span className="tabular font-normal text-white/75">{formatDuration(shot.clip.durationUs)}</span>
      </p>
      <Button
        pill
        disabled={locked}
        disabledReason={lockWhy ?? undefined}
        onClick={() => void pickAndFill(shot.clip.id, false)}
        className="pointer-events-auto h-7 bg-black/70! px-3 text-[12px] text-white hover:bg-black/85!"
      >
        <Plus size={13} /> Drop or choose…
      </Button>
    </div>
  );
}
