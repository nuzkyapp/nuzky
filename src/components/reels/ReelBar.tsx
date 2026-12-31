import { Pause, Play, SkipBack, SkipForward } from "lucide-react";
import { candidateOf, playEnding, toggleReelPlay, useReels } from "../../lib/reels";
import { keptByCrop } from "../../lib/reelRules";
import { useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import { IconButton, lockedProps } from "../ui";
import { labelOr } from "../preview/Transport";
import { useKeyLabels } from "../../lib/keys";
import { SafeZone } from "../preview/SafeZone";

/** The playhead in the recording; the reel's span stands over its words. */
function Where() {
  const timeUs = useEditor((s) => s.timeUs);
  return <span className="tabular truncate text-[13px] font-medium text-fg">{formatTime(timeUs)}</span>;
}

/** The transport while choosing reels: the reel from its start and its ending. Video in the top bar goes back. */
export function ReelBar() {
  const { withKey } = useKeyLabels();
  const playing = useEditor((s) => s.playing);
  const current = useReels((s) => s.current);
  const c = useEditor((s) => candidateOf(s.snap?.project, current));
  const why = c ? null : "Choose a reel first";
  return (
    <div className="bar grid h-11 w-full max-w-[620px] grid-cols-[1fr_auto_1fr] items-center gap-2 rounded-full pl-[18px] pr-1.5">
      <Where />
      <div className="flex items-center gap-2.5">
        <IconButton round label={labelOr("Reel start", withKey("Reel start", "goStart"), why)} disabled={!!why} onClick={() => c && useEditor.getState().seek(c.startUs)}>
          <SkipBack size={16} />
        </IconButton>
        <button
          type="button"
          aria-label={withKey(playing ? "Pause" : "Play the reel", "playPause")}
          title={withKey(playing ? "Pause" : "Play the reel", "playPause")}
          onClick={toggleReelPlay}
          {...lockedProps(why)}
          className="flex h-9 w-9 items-center justify-center rounded-full bg-fg text-black shadow-[0_1px_3px_rgb(0_0_0/.4)] transition-transform duration-[120ms] ease-out not-aria-disabled:active:scale-95 aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
        >
          {playing ? <Pause size={16} fill="currentColor" /> : <Play size={16} fill="currentColor" className="translate-x-px" />}
        </button>
        <IconButton round label={labelOr("Hear the ending", withKey("Hear the ending", "goEnd"), why)} disabled={!!why} onClick={playEnding}>
          <SkipForward size={16} />
        </IconButton>
      </div>
      <span />
    </div>
  );
}

/**
 * What Center crop keeps of the picture, fitted into the `width`×`height` canvas as a clip is: its middle 9:16, the rest
 * dimmed as the safe zone dims. `picture` is its width over height.
 */
export function CropGuide({ width, height, picture }: { width: number; height: number; picture: number }) {
  const kept = keptByCrop(width / height, picture);
  if (!kept) return null;
  const { left, top } = kept;
  return <SafeZone area={{ left, top, right: left + kept.width, bottom: top + kept.height }} width={1} height={1} />;
}
