import { useEffect, useState } from "react";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { aiLocked, currentEpoch, setEnhance, useEditor } from "./store";
import type { Clip, Enhancing } from "./types";
import { sameTimeline } from "./timelineViews";

interface EnhanceState {
  /** The model is missing: what its download adds up to, asked before the clips are enhanced. */
  asking: { clipIds: string[]; sizeMb: number; seconds: number; epoch: string | undefined } | null;
  /** The clip whose picture is compared, and the moment of the timeline it shows. */
  comparing: { clipId: string; atUs: number; epoch: string | undefined } | null;
}

export const useEnhance = create<EnhanceState>(() => ({ asking: null, comparing: null }));

useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap !== prev.snap && !sameTimeline(s.snap, prev.snap)) useEnhance.setState({ asking: null, comparing: null });
});

export const isEnhanced = (clip: Clip) => clip.content.type === "media" && !!clip.content.enhance;

const fail = (e: unknown) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });

/** Shows the enhanced copies of these clips, made in the background; the first time it asks before downloading the model. */
export async function enhanceClips(clipIds: string[], seconds = 0) {
  if (aiLocked() || clipIds.length === 0) return;
  const epoch = currentEpoch();
  try {
    const models = await api.visionModels("enhance");
    if (currentEpoch() !== epoch) return;
    if (models.unavailable) return fail(models.unavailable);
    // One clip that cannot be enhanced would keep the others from it.
    const { clips } = await api.enhancing(clipIds, epoch);
    if (currentEpoch() !== epoch) return;
    const fit = clipIds.filter((id) => clips[id] && !clips[id].unfit);
    if (fit.length === 0) return fail(clipIds.map((id) => clips[id]?.unfit).find(Boolean) ?? "Only video and image clips can be enhanced");
    const about = seconds || fit.reduce((sum, id) => sum + clips[id].seconds, 0);
    if (!models.downloaded) return useEnhance.setState({ asking: { clipIds: fit, sizeMb: models.sizeMb, seconds: about, epoch } });
    await setEnhance(fit, true);
  } catch (e) {
    fail(e);
  }
}

export const downloadEnhanceModel = () => api.startVisionModels(false, "enhance").catch(fail);

/** The answer to the question about the model; the copies are made as soon as it is there. */
export function answerEnhance(download: boolean) {
  const { asking } = useEnhance.getState();
  useEnhance.setState({ asking: null });
  if (!download || !asking || asking.epoch !== currentEpoch() || aiLocked()) return;
  void downloadEnhanceModel();
  void setEnhance(asking.clipIds, true);
}

/** Opens the comparison of one picture of the clip: the one at the playhead, or in its middle when it shows elsewhere. */
export function compareEnhanced(clip: Clip) {
  const { timeUs } = useEditor.getState();
  const inside = timeUs >= clip.startUs && timeUs < clip.startUs + clip.durationUs;
  useEnhance.setState({ comparing: { clipId: clip.id, atUs: Math.round(inside ? timeUs : clip.startUs + clip.durationUs / 2), epoch: currentEpoch() } });
}

/** "40 s", "4 min" or "1 h 20 min": as exact as an estimate is. */
export function aboutTime(seconds: number): string {
  if (seconds < 55) return `${Math.max(5, Math.ceil(seconds / 5) * 5)} s`;
  const minutes = Math.max(1, Math.round(seconds / 60));
  if (minutes < 60) return `${minutes} min`;
  const rest = Math.round((minutes % 60) / 10) * 10;
  return rest === 60 ? `${Math.floor(minutes / 60) + 1} h` : `${Math.floor(minutes / 60)} h${rest ? ` ${rest} min` : ""}`;
}

/** How long the edit rests before it is asked again, so a trim does not ask at every step. */
const SETTLED_MS = 200;

/** What enhancing these clips takes and came to, asked again when the project changes, a copy is made or the model comes. */
export function useEnhancing(clips: Clip[]): Enhancing | null {
  const [found, setFound] = useState<Enhancing | null>(null);
  const finished = useEditor((s) => Object.values(s.jobs).filter((j) => j.kind === "enhance" && j.status !== "running").length);
  const revision = useEditor((s) => s.snap!.revision);
  const key = clips.map((c) => c.id).join("\n");
  useEffect(() => {
    let current = true;
    const epoch = currentEpoch();
    const ask = setTimeout(() => {
      api
        .enhancing(key.split("\n"), epoch)
        .then((f) => current && currentEpoch() === epoch && setFound(f))
        .catch(() => current && setFound(null));
    }, SETTLED_MS);
    return () => {
      current = false;
      clearTimeout(ask);
    };
  }, [key, finished, revision]);
  return found;
}

/** Whether the model can run and is installed, and how far its download is. */
export function useEnhanceModel() {
  const [status, setStatus] = useState<{ sizeMb: number; downloaded: boolean; unavailable: string | null } | null>(null);
  const downloading = useEditor((s) => {
    const job = Object.values(s.jobs).find((j) => j.status === "running" && (j.kind === "enhance-model" || (j.kind === "vision-models" && j.label === "Enhancing model")));
    return job ? job.progress : null;
  });
  const busy = downloading !== null;
  const exported = useEditor((s) => Object.values(s.jobs).filter((j) => j.kind === "export" && j.status !== "running").length);
  useEffect(() => {
    if (busy) return;
    let current = true;
    api
      .visionModels("enhance")
      .then((s) => current && setStatus(s))
      .catch(() => current && setStatus(null));
    return () => {
      current = false;
    };
  }, [busy, exported]);
  return status && { ...status, downloading };
}

/** When each job was first seen moving, and how far it was. */
const seen = new Map<string, { at: number; from: number }>();

/** About how many seconds a running job of these ids still takes, once it has gone on for a while. */
export function useSecondsLeft(ids: string[]): number | null {
  const job = useEditor((s) => ids.map((id) => s.jobs[id]).find((j) => j?.status === "running"));
  if (!job || job.progress <= 0) return null;
  const first = seen.get(job.id);
  if (!first || job.progress < first.from) {
    seen.set(job.id, { at: performance.now(), from: job.progress });
    return null;
  }
  const done = job.progress - first.from;
  const took = (performance.now() - first.at) / 1000;
  return done > 0.01 && took > 2 ? (took / done) * (1 - job.progress) : null;
}
