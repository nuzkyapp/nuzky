import { AlertTriangle, Brush, EyeOff } from "lucide-react";
import { api, plainError } from "../../lib/api";
import { aboutTime, useSecondsLeft } from "../../lib/enhance";
import { clearCutout, cutoutOf, finishMarking, followAgain, getObjectModel, setRemoved, startMarking, useFollowing, useObject, useObjectModel, whyNotDone } from "../../lib/object";
import { isKeyed } from "../../lib/chromaKey";
import { useEditor, useJobs } from "../../lib/store";
import { formatTime } from "../../lib/time";
import type { Clip } from "../../lib/types";
import { Button, ProgressBar, Section, Segmented } from "../ui";
import { openFold, useFold } from "./folds";

/** Opens the section above, where what shows behind the object is chosen. */
const showBackground = () => {
  openFold("background");
  requestAnimationFrame(() => document.querySelector<HTMLElement>('[role=group][aria-label=Background] button')?.focus());
};

/** Parts worth a look shown at once; the others follow once these are corrected. */
const SHOWN = 3;

const span = ([from, to]: [number, number]) => (to - from < 1_000_000 ? formatTime(from) : `${formatTime(from)} – ${formatTime(to)}`);

/**
 * Cuts an object out of a video or image clip, or takes it out of the picture: marked with a brush in the preview
 * (`ObjectBrush`), it is followed through the clip in the background, which shows as recorded until then. The section
 * says how far that is and where the outline needs a look.
 */
export function ObjectSection({ clip }: { clip: Clip }) {
  const cutout = cutoutOf(clip);
  const marking = useObject((s) => s.marking?.clipId === clip.id);
  const ready = useObject((s) => !!s.marking && !s.marking.busy && !whyNotDone(s.marking, clip));
  const models = useObjectModel();
  const path = useEditor((s) => s.snap!.project.assets.find((a) => clip.content.type === "media" && a.id === clip.content.assetId)?.path);
  const job = useJobs("object", cutout && path ? [path] : []);
  const left = useSecondsLeft(path ? [`object:${path}`] : []);
  const following = useFollowing(clip.id, !!cutout);
  const found = following?.clips[clip.id];
  const bare = useEditor(
    (s) => !!cutout && clip.content.type === "media" && (clip.content.background?.type ?? "none") === "none" && !isKeyed(clip) && !!s.snap?.project.tracks.find((t) => t.id === "main")?.clips.some((c) => c.id === clip.id),
  );
  const unavailable = models?.unavailable ? plainError(models.unavailable) : null;
  const needsModel = !unavailable && models && !models.downloaded;
  const running = job?.progress != null;
  const waits = !!cutout && !needsModel && !unavailable && !job && !!path && !!following?.waiting.includes(path);
  const stopped = waits && !!path && !!following?.stopped.includes(path);
  // What it is not sure of first: an object behind something is not seen there for good reason.
  const unsure = found?.unsure ?? [];
  const parts = [...unsure.map((at) => ({ at, seen: true })), ...(found?.gone ?? []).map((at) => ({ at, seen: false }))];

  const section = (el: HTMLElement | null) => el?.setAttribute("data-object-section", "");

  const said = cutout ? (cutout.remove ? "Background kept" : "Object kept") : "Off";
  const status = running
    ? `following it${job.progress! > 0 ? ` ${Math.round(job.progress! * 100)}%` : ""}`
    : job?.failed != null
      ? "not followed"
      : cutout && unavailable
        ? "can't run here"
        : cutout && needsModel
          ? "needs its model"
          : stopped
            ? "stopped"
            : waits
              ? "waiting"
              : unsure.length > 0
                ? `${unsure.length} to check`
                : null;
  const folding = useFold("object", [said, status].filter(Boolean).join(" · "), !!cutout);

  return (
    <Section title="Cut out object" fold={folding} ref={section}>
      {cutout && (
        <Segmented
          label="Cut out object"
          value={cutout.remove ? "remove" : "keep"}
          onChange={(v) => void setRemoved(clip.id, v === "remove")}
          options={[
            { id: "keep", label: "Keep object", title: "Show only the object" },
            { id: "remove", label: "Keep background", title: "Show everything but the object, with a hole where it was" },
          ]}
        />
      )}
      {unavailable && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          {unavailable}
        </p>
      )}
      {needsModel && (
        <div role="status" className="flex items-center justify-between gap-2 text-[12px] text-muted">
          {models.downloading !== null ? (
            <div className="flex flex-1 flex-col gap-1.5">
              <span className="tabular">Downloading the object model{models.downloading > 0 && ` · ${Math.round(models.downloading * 100)}%`}</span>
              <ProgressBar value={models.downloading} label="Downloading the object model" />
            </div>
          ) : (
            <>
              <span>Cutting out an object needs its model ({models.sizeMb} MB)</span>
              <Button className="h-7 px-2.5 text-[12px]" onClick={() => getObjectModel(cutout ? null : clip.id)}>
                Download
              </Button>
            </>
          )}
        </div>
      )}
      {running && (
        <div className="flex items-end justify-between gap-3">
          <div className="flex flex-1 flex-col gap-1.5" role="status">
            <span className="tabular text-[12px] text-muted">
              Following the object{job.progress! > 0 && ` · ${Math.round(job.progress! * 100)}%`}
              {left !== null && ` · ${aboutTime(left)} left`}
            </span>
            <ProgressBar value={job.progress!} label="Following the object" />
          </div>
          <Button className="h-7 px-2.5 text-[12px]" title="Stop following the object; what is done is kept" onClick={() => path && void api.cancelJob(`object:${path}`)}>
            Stop
          </Button>
        </div>
      )}
      {waits && (
        <div role="status" className="flex items-center justify-between gap-2 text-[12px] text-muted">
          <span>{stopped ? "Stopped. The rest of the clip shows as recorded" : "Waiting to follow the object"}</span>
          {stopped && (
            <Button className="h-7 px-2.5 text-[12px]" onClick={() => followAgain(clip.id)}>
              Continue
            </Button>
          )}
        </div>
      )}
      {job?.failed != null && (
        <div role="status" className="flex items-center justify-between gap-2 text-[12px] text-muted">
          <span className="flex items-start gap-1.5">
            <AlertTriangle size={14} className="mt-px shrink-0 text-danger" />
            {`The object could not be followed: ${plainError(job.failed).split(": ").pop()}`}
          </span>
          <Button className="h-7 shrink-0 px-2.5 text-[12px]" onClick={() => followAgain(clip.id)}>
            Try again
          </Button>
        </div>
      )}
      {parts.slice(0, SHOWN).map(({ at, seen }) => (
        <div key={`${seen}${at[0]}`} role="status" className="flex items-center justify-between gap-2 text-[12px] text-muted">
          <span className="tabular flex items-start gap-1.5">
            {seen ? <AlertTriangle size={14} className="mt-px shrink-0 text-warn" /> : <EyeOff size={14} className="mt-px shrink-0" />}
            {seen ? "Not sure" : "Not seen"} at {span(at)}
          </span>
          <Button className="h-7 shrink-0 px-2.5 text-[12px]" title="Go there and mark the object" onClick={() => startMarking(clip.id, at[0])}>
            Check
          </Button>
        </div>
      ))}
      {parts.length > SHOWN && <p className="text-[12px] text-muted">and {parts.length - SHOWN} more</p>}
      {bare && (
        <div className="flex items-center justify-between gap-2 text-[12px] text-muted">
          <span>{cutout?.remove ? "Nothing shows in the hole" : "Nothing is behind the object"}</span>
          <Button className="h-7 shrink-0 px-2.5 text-[12px]" title="Blur, a color or an image behind it; or put the clip on a track above another" onClick={showBackground}>
            Choose background
          </Button>
        </div>
      )}
      {!unavailable && models?.downloaded && (
        <div className="flex gap-2">
          {marking ? (
            <Button className="flex-1" data-mark-object disabled={!ready} disabledReason="Paint over the object in the preview first" onClick={() => void finishMarking()}>
              Done
            </Button>
          ) : (
            <Button className="flex-1" data-mark-object onClick={() => startMarking(clip.id)}>
              <Brush size={14} />
              {cutout ? "Correct in this frame" : "Mark the object"}
            </Button>
          )}
          {cutout && !marking && (
            <Button title="Show the clip as recorded" onClick={() => void clearCutout(clip.id)}>
              Clear
            </Button>
          )}
        </div>
      )}
    </Section>
  );
}
