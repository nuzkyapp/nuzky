import { AlertTriangle, Pause, Play } from "lucide-react";
import { pausing, phonesHere, timeLeft, useNearby } from "../../lib/nearby";
import { formatLabel } from "../../lib/presets";
import { formatLength } from "../../lib/time";
import type { NearbyProject } from "../../lib/types";
import { CARD_BOX } from "./ProjectCard";

const percent = (done: number, total: number) => (total > 0 ? Math.min(100, Math.floor((done / total) * 100)) : 0);

/** Under the page's title while something is copied with the phone, or why it is not; otherwise `children`. */
export function CopyingLine({ children }: { children: React.ReactNode }) {
  const status = useNearby((s) => s.status);
  const copying = status?.copying;
  const here = phonesHere(status);
  if (status?.paused && here.length > 0)
    return (
      <span className="flex h-[18px] items-center gap-2">
        Copying with {here[0].name} is paused
        <Toggle on={false} />
      </span>
    );
  if (copying) {
    const left = timeLeft(copying.secondsLeft);
    return (
      <span className="flex h-[18px] min-w-0 items-center gap-2" role="status">
        <span aria-hidden className="h-1 w-14 shrink-0 overflow-hidden rounded-full bg-white/[.12]">
          <span className="block h-full rounded-full bg-accent" style={{ width: `${percent(copying.done, copying.total)}%` }} />
        </span>
        <span className="truncate">
          Copying {copying.name || "a project"} {copying.sending ? "to" : "from"} {copying.device}
          {left && `, ${left}`}
        </span>
        <Toggle on />
      </span>
    );
  }
  if (status?.problem && here.length > 0)
    return (
      <span className="flex h-[18px] min-w-0 items-center gap-1.5" role="status">
        <AlertTriangle size={13} className="shrink-0 text-warn" />
        <span className="truncate">{status.problem}</span>
      </span>
    );
  return children;
}

function Toggle({ on }: { on: boolean }) {
  const label = on ? "Pause copying" : "Go on copying";
  return (
    <button type="button" title={label} aria-label={label} onClick={() => pausing(on)} className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-muted transition-colors duration-[120ms] hover:bg-white/[.1] hover:text-fg">
      {on ? <Pause size={12} /> : <Play size={12} />}
    </button>
  );
}

/** A project on its way from the phone: its picture under how much of it is here. */
export function ArrivingCard({ p }: { p: NearbyProject }) {
  const poster = useNearby((s) => s.posters[p.id]);
  const copying = useNearby((s) => (s.status?.copying?.id === p.id ? s.status.copying : null));
  const done = copying ? percent(copying.done, copying.total) : 0;
  const ratio = p.width > 0 && p.height > 0 ? formatLabel(p.width, p.height) : null;
  return (
    <div role="group" aria-label={`${p.name}, on its way from ${p.device}`} data-arriving={p.id} className="flex min-w-0 cursor-default flex-col">
      <div className="relative w-full overflow-hidden rounded-[10px] bg-stage shadow-[inset_0_0_0_1px_rgb(255_255_255/.07)]" style={{ aspectRatio: `${CARD_BOX}` }}>
        {poster && <img src={poster} alt="" className="h-full w-full object-cover" />}
        <div className="absolute inset-0 flex flex-col justify-end gap-2.5 bg-black/60 p-3.5 text-[12px]">
          <div className="tabular flex items-center justify-between gap-2 font-semibold text-fg">
            <span className="truncate">From {p.device}</span>
            <span>{copying ? `${done} %` : "Waiting"}</span>
          </div>
          <div role="progressbar" aria-label={`Copying ${p.name}`} aria-valuenow={done} aria-valuemin={0} aria-valuemax={100} className="h-1 overflow-hidden rounded-full bg-white/[.2]">
            <div className="h-full rounded-full bg-white" style={{ width: `${done}%` }} />
          </div>
        </div>
      </div>
      <div className="mt-2.5 flex min-w-0 flex-col gap-[3px]">
        <div className="truncate text-[14px] leading-[17px] font-semibold text-fg">{p.name}</div>
        <div className="tabular truncate text-[12px] text-muted">{[formatLength(p.durationUs), ratio].filter(Boolean).join(" · ")}</div>
      </div>
    </div>
  );
}
