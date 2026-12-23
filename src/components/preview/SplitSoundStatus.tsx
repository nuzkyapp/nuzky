import { useSplitSound } from "../../lib/splitSound";
import { useKey } from "../../lib/chromaKey";
import { useObject } from "../../lib/object";
import { useFaces } from "../../lib/faces";
import { useFollow } from "../../lib/follow";
import { useReframe } from "../../lib/reframe";
import { undoAction } from "../../lib/store";
import { JobChip } from "./ReframeStatus";

/** The split of a sound in the preview's status chip, above the chips of Reframe, Follow, the screen picker and the face check while one shows. */
export function SplitSoundStatus() {
  const id = useSplitSound((s) => s.job);
  const done = useSplitSound((s) => s.done);
  const reframe = useReframe((s) => !!s.job || (!!s.done && !!undoAction(s.done.snap).valid?.()));
  const follow = useFollow((s) => !!s.picking || !!s.job || (!!s.done && !!undoAction(s.done.snap).valid?.()));
  const marking = useObject((s) => !!s.marking);
  const picking = useKey((s) => !!s.picking) || marking;
  const faces = useFaces((s) => !!s.job || !!s.found || !!s.moved);
  const under = Number(reframe || follow || picking) + Number(faces);
  return (
    <JobChip
      id={id}
      working="Splitting voice and background"
      done={done}
      close={() => useSplitSound.setState({ done: null })}
      back="[data-split-sound]"
      place={under === 0 ? undefined : under === 1 ? "bottom-11" : "bottom-20"}
    />
  );
}
