import { Download, RefreshCw, TriangleAlert } from "lucide-react";
import { api } from "../../lib/api";
import { chooseInstead, downloadAgain, useSongs } from "../../lib/songs";
import { useSounds } from "../../lib/sounds";
import { ON_THIS_COMPUTER } from "../../lib/system";
import type { Asset, Clip } from "../../lib/types";
import { Button, LockReason, ProgressBar, lockedProps, useLockReason } from "../ui";

/** In the inspector of a clip that plays silence in place of a song: why, and the ways to have music there again. */
export function MissingSong({ clip, asset }: { clip: Clip; asset: Asset }) {
  const coming = useSongs((s) => s.coming === asset.id);
  const other = useSongs((s) => s.coming !== null && s.coming !== asset.id);
  const failed = useSongs((s) => s.failed[asset.id]);
  const progress = useSounds((s) => s.progress[asset.id] ?? 0);
  return (
    <section aria-label="Missing song" data-missing-song className="flex flex-col gap-3 rounded-[10px] border border-white/[.04] bg-white/[.025] p-3">
      <p role="status" className="flex items-start gap-2 text-[13px] leading-[18px] text-fg">
        <TriangleAlert size={16} className="mt-px shrink-0 text-warn" />
        {failed?.gone ? "YouTube doesn't have this song any more, so it can't be downloaded here. The video is silent." : (failed?.text ?? `This song isn't ${ON_THIS_COMPUTER}, so the video is silent here.`)}
      </p>
      {coming ? (
        <div className="flex items-center gap-2 text-[12px] text-muted">
          <ProgressBar value={progress} label={`Downloading ${asset.name}`} className="flex-1" />
          <span className="tabular">{Math.round(progress * 100)}%</span>
          <LockReason.Provider value={null}>
            <Button className="h-6 px-2.5 text-[12px]" onClick={() => void api.teamCancel()}>
              Stop
            </Button>
          </LockReason.Provider>
        </div>
      ) : (
        <div className="flex gap-2">
          {!failed?.gone && (
            <Button className="min-w-0 flex-1 px-2" disabled={other} disabledReason="Another song is downloading" onClick={() => void downloadAgain(asset)}>
              <Download size={14} /> Download again
            </Button>
          )}
          <Button className="min-w-0 flex-1 px-2" title="Choose other music for this clip" onClick={(e) => chooseInstead(clip.id, asset.name, e.detail === 0)}>
            <RefreshCw size={14} /> Replace…
          </Button>
        </div>
      )}
    </section>
  );
}

/** The same in one button on the song's row or tile in the library. */
export function SongAgain({ asset, className }: { asset: Asset; className: string }) {
  const coming = useSongs((s) => s.coming === asset.id);
  const other = useSongs((s) => s.coming !== null && s.coming !== asset.id);
  const progress = useSounds((s) => s.progress[asset.id] ?? 0);
  const lock = useLockReason();
  const why = lock ?? (other ? "Another song is downloading" : null);
  return (
    <button
      type="button"
      aria-label={coming ? `Stop downloading ${asset.name}` : `Download ${asset.name} again`}
      title={why ?? (coming ? "Downloading. Click to stop." : `It isn't ${ON_THIS_COMPUTER}, so it plays silence`)}
      onClick={() => (coming ? void api.teamCancel() : void downloadAgain(asset))}
      {...lockedProps(why)}
      className={className}
    >
      <span className="tabular truncate">{coming ? `${Math.round(progress * 100)}%` : "Download again"}</span>
    </button>
  );
}
