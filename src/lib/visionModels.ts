import { useEffect, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { api } from "./api";
import { useEditor } from "./store";
import type { VisionModels } from "./types";

/** The label of the download an agent's question starts, as the backend names it. */
export const AGENT_VISION_MODELS = "Face and person models";

/** The downloads that bring the models of each set, by label: its own and those with the same files. */
const DOWNLOADS = {
  eyes: ["Face models", "Cover models", AGENT_VISION_MODELS],
  face: ["Face model", "Face models", "Cover models", AGENT_VISION_MODELS],
};

/**
 * Whether the models of `set` can run and are installed, and the running download that brings them with how far it is;
 * checked again after any download, an export and a reframe, which get what they need themselves.
 */
export function useVisionModels(set: keyof typeof DOWNLOADS) {
  const [status, setStatus] = useState<VisionModels | null>(null);
  const download = useEditor(
    useShallow((s) => {
      const job = Object.values(s.jobs).find((j) => j.kind === "vision-models" && j.status === "running" && DOWNLOADS[set].includes(j.label));
      return { job: job?.id ?? null, progress: job?.progress ?? null };
    }),
  );
  const busy = download.job !== null;
  const ended = useEditor((s) => Object.values(s.jobs).filter((j) => ["export", "reframe", "vision-models"].includes(j.kind) && j.status !== "running").length);
  useEffect(() => {
    if (busy) return;
    let current = true;
    api
      .visionModels(set)
      .then((s) => current && setStatus(s))
      .catch(() => current && setStatus(null));
    return () => {
      current = false;
    };
  }, [set, busy, ended]);
  return status && { ...status, downloading: download.progress, job: download.job };
}
