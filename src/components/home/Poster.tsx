import { useEffect } from "react";
import { CircleAlert, Film, Lock, Sparkles, TriangleAlert } from "lucide-react";
import { loadPoster, useLibrary } from "../../lib/library";
import { formatLabel } from "../../lib/presets";
import { formatTime } from "../../lib/time";
import type { LibraryProject } from "../../lib/types";
import { FadeImg } from "../ui";

/** An empty project's frame inside a box of `box` width over height, in the canvas's shape. */
function frameStyle(p: LibraryProject, box: number) {
  const ratio = p.width > 0 && p.height > 0 ? p.width / p.height : 9 / 16;
  return ratio < box ? { height: "100%", aspectRatio: `${ratio}` } : { width: "100%", aspectRatio: `${ratio}` };
}

const chip = "flex h-[22px] items-center gap-1 rounded-[6px] bg-black/65 px-[7px] text-[11px] font-semibold whitespace-nowrap text-white";

/**
 * The project's picture, its cover or else a frame, filling the box from its middle: rendered by the same renderer as the
 * export. While it loads, the box shows empty; `exporting` leaves only the length over the export's dim.
 */
export function Poster({ p, box, ai = false, compact = false, exporting = false }: { p: LibraryProject; /** Width over height of the box. */ box: number; ai?: boolean; compact?: boolean; exporting?: boolean }) {
  const poster = useLibrary((s) => s.posters[p.path]);
  useEffect(() => loadPoster(p), [p]);

  if (p.state === "broken")
    return (
      <div className="flex h-full w-full flex-col items-center justify-center gap-1.5 text-muted">
        <CircleAlert size={compact ? 15 : 20} className="text-danger" />
        {!compact && <span className="text-[12px]">Can't open</span>}
      </div>
    );
  if (p.state === "empty")
    return (
      <div className="flex h-full w-full items-center justify-center p-[12%]">
        <div className="flex max-h-full max-w-full flex-col items-center justify-center gap-1.5 rounded-[3px] border border-dashed border-white/15 text-muted" style={frameStyle(p, box)}>
          <Film size={compact ? 13 : 17} />
          {!compact && <span className="text-[11px]">Empty project</span>}
        </div>
      </div>
    );
  return (
    <>
      <div className={`absolute inset-0 bg-white/[.04] ${p.state === "busy" ? "opacity-35" : ""}`}>
        {poster?.url ? (
          <FadeImg src={poster.url} alt="" draggable={false} className="h-full w-full object-cover" />
        ) : (
          poster && (
            <div className="flex h-full w-full items-center justify-center text-subtle">
              <Film size={compact ? 13 : 17} />
            </div>
          )
        )}
      </div>
      {!compact && (
        <div className="absolute inset-x-2.5 bottom-2.5 z-[1] flex flex-wrap-reverse items-end justify-between gap-1">
          <span className="flex flex-wrap gap-1">
            {!exporting && p.width > 0 && p.height > 0 && <span className={`tabular ${chip}`}>{formatLabel(p.width, p.height)}</span>}
            {!exporting && (ai || p.state === "missing") && (
              <span className={chip}>
                {ai ? <Sparkles size={11} className="text-accent" /> : <TriangleAlert size={11} className="text-warn" />}
                {ai ? "AI" : `${p.missing} missing`}
              </span>
            )}
          </span>
          {p.state !== "busy" && <span className={`timecode ${chip} min-w-[50px] justify-center`}>{formatTime(p.durationUs, false)}</span>}
        </div>
      )}
      {!compact && p.state === "busy" && (
        <span className={`absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 ${chip}`}>
          <Lock size={11} /> In use
        </span>
      )}
    </>
  );
}
