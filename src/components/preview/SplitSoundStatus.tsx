import { useSplitSound } from "../../lib/splitSound";
import { JobChip } from "./ReframeStatus";

/** The split of a sound in the preview's status chip. */
export function SplitSoundStatus() {
  const id = useSplitSound((s) => s.job);
  const done = useSplitSound((s) => s.done);
  return (
    <JobChip
      id={id}
      working="Splitting voice and background"
      done={done}
      close={() => useSplitSound.setState({ done: null })}
      back="[data-split-sound]"
    />
  );
}
