import { useEffect, useState } from "react";
import { AlertTriangle } from "lucide-react";
import { api, plainError } from "../../lib/api";
import { currentEpoch, setStabilize, stabilizeOf, stopStabilizing, useEditor, useJobs } from "../../lib/store";
import type { Clip, Stabilizing } from "../../lib/types";
import { Button, ProgressBar, Section, Segmented, Slider, Switch } from "../ui";
import { useFold } from "./folds";

const DEFAULT_STRENGTH = 0.5;
/** How long the strength rests before the section asks what came of it, so dragging it does not ask at every step. */
const SETTLED_MS = 150;

/**
 * Stabilization for one or more video clips: the camera's shake goes, or the picture stands still as on a tripod
 * (`crates/engine/src/stabilize.rs`). The camera's motion is measured once per file in the background; meanwhile the
 * preview shows the clips as recorded and the section says how far it is.
 */
export function StabilizeSection({ clips, fold = false }: { clips: Clip[]; fold?: boolean }) {
  const project = useEditor((s) => s.snap!.project);
  const ids = clips.map((c) => c.id);
  const settings = clips.map(stabilizeOf);
  const first = settings.find((s) => s.type !== "none");
  const on = settings.every((s) => s.type !== "none");
  const kind = on && settings.every((s) => s.type === first?.type) ? first!.type : null;
  const strengths = settings.flatMap((s) => (s.type === "smooth" ? [s.strength ?? DEFAULT_STRENGTH] : []));
  const paths = clips.flatMap((c) => {
    if (c.content.type !== "media" || stabilizeOf(c).type === "none") return [];
    const assetId = c.content.assetId;
    return project.assets.filter((a) => a.id === assetId).map((a) => a.path);
  });
  const job = useJobs("stabilize", paths);
  const found = useStabilizing(clips, !!first);
  const waiting = !job && paths.some((p) => found?.waiting.includes(p));
  const results = ids.flatMap((id) => found?.clips[id] ?? []);
  const zoom = Math.max(1, ...results.map((r) => r.zoom));
  const restless = kind === "tripod" && results.some((r) => !r.still);

  const status = job?.progress != null ? `measuring${job.progress > 0 ? ` ${Math.round(job.progress * 100)}%` : ""}` : job?.failed != null ? "not measured" : waiting ? "waiting" : null;
  const said = !first ? "Off" : kind === null ? "Mixed" : kind === "tripod" ? "Tripod" : strengths.every((s) => s === strengths[0]) ? `Smooth ${Math.round(strengths[0] * 100)} %` : "Smooth";
  const folding = useFold("stabilize", [said, status].filter(Boolean).join(" · "), !!first);

  return (
    <Section title="Stabilization" fold={fold ? folding : undefined}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-[12px] text-muted">Take out the camera shake</span>
        <Switch label="Stabilization" checked={on} onChange={(v) => setStabilize(ids, v ? { type: "smooth", strength: DEFAULT_STRENGTH } : { type: "none" })} />
      </div>
      {first && (
        <Segmented
          label="How the camera moves"
          value={kind}
          onChange={(id) => id !== kind && setStabilize(ids, id === "tripod" ? { type: "tripod" } : { type: "smooth", strength: strengths[0] ?? DEFAULT_STRENGTH })}
          options={[
            { id: "smooth", label: "Smooth", title: "The camera moves as it did, without the shake" },
            { id: "tripod", label: "Tripod", title: "The picture stands still" },
          ]}
        />
      )}
      {kind === "smooth" && (
        <Slider
          label="Strength"
          mixed={strengths.some((s) => s !== strengths[0])}
          value={strengths[0] * 100}
          min={0}
          max={100}
          step={1}
          unit="%"
          format={(v) => String(Math.round(v))}
          title="More takes slower swaying out too, and crops more"
          onChange={(v) => setStabilize(ids, { type: "smooth", strength: v / 100 }, `${ids.join(",")}:stabilize`)}
        />
      )}
      {job?.progress != null && (
        <div className="flex items-end justify-between gap-3">
          <div className="flex flex-1 flex-col gap-1.5" role="status">
            <span className="tabular text-[12px] text-muted">Measuring the camera's motion{job.progress > 0 && ` · ${Math.round(job.progress * 100)}%`}</span>
            <ProgressBar value={job.progress} label="Measuring the camera's motion" />
          </div>
          <Button className="h-7 px-2.5 text-[12px]" title="Stop measuring and turn Stabilization off" onClick={() => stopStabilizing(paths)}>
            Stop
          </Button>
        </div>
      )}
      {waiting && (
        <p role="status" className="text-[12px] text-muted">
          Waiting to measure the camera's motion
        </p>
      )}
      {restless && !job && !waiting && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          The camera moved too far to stand still, so it moves smoothly instead.
        </p>
      )}
      {results.length > 0 && !job && !waiting && <p className="tabular text-[12px] text-muted">{`Zoomed in ${zoom < 1.005 ? "less than 1" : Math.round((zoom - 1) * 100)} % to hide the moving edges`}</p>}
      {job?.failed != null && (
        <p role="status" className="flex items-start gap-1.5 text-[12px] text-muted">
          <AlertTriangle size={14} className="mt-px shrink-0 text-danger" />
          {`The camera's motion could not be measured: ${plainError(job.failed).split(": ").pop()}. The clip shows as recorded; turn Stabilization off to export it.`}
        </p>
      )}
    </Section>
  );
}

/** What came of stabilizing these clips and which files wait to be measured, asked again when the clips change or a file is measured. */
function useStabilizing(clips: Clip[], wanted: boolean): Stabilizing | null {
  const [found, setFound] = useState<Stabilizing | null>(null);
  const finished = useEditor((s) => Object.values(s.jobs).filter((j) => j.kind === "stabilize" && j.status !== "running").length);
  const revision = useEditor((s) => s.snap!.revision);
  const key = clips.map((c) => c.id).join("\n");
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    const epoch = currentEpoch();
    const ask = setTimeout(() => {
      api
        .stabilizing(key.split("\n"), epoch)
        .then((f) => current && currentEpoch() === epoch && setFound(f))
        .catch(() => current && setFound(null));
    }, SETTLED_MS);
    return () => {
      current = false;
      clearTimeout(ask);
    };
  }, [wanted, key, finished, revision]);
  return wanted ? found : null;
}
