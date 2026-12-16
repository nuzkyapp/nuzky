import { useEffect, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { api } from "./api";
import { useEditor } from "./store";
import type { VisionModels } from "./types";

export type VisionSet = "background" | "eyes" | "reframe";

/**
 * Whether the models of `set` can run and are installed, and the running download with how far it is; checked again
 * after a download, an export and a reframe. One download runs at a time, whichever set it gets.
 */
export function useVisionModels(set: VisionSet) {
  const [status, setStatus] = useState<VisionModels | null>(null);
  const download = useEditor(
    useShallow((s) => {
      const job = Object.values(s.jobs).find((j) => j.id.startsWith("vision-models:") && j.status === "running");
      return { job: job?.id ?? null, progress: job?.progress ?? null };
    }),
  );
  const busy = download.job !== null;
  // An export and a reframe download what they need themselves.
  const ended = useEditor((s) => Object.values(s.jobs).filter((j) => (j.kind === "export" || j.kind === "reframe") && j.status !== "running").length);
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
