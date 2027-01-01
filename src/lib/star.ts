import { openWebPage } from "../components/WebPage";
import { useSource } from "./source";
import { useEditor } from "./store";
import { stored } from "./stored";
import type { JobEvent } from "./types";
import { leftAlone, restartBlocker } from "./updates";

/** The author's request for a star on GitHub: after finished exports, rarely, and never again once the person opened GitHub from it or said so. */
type Saved = { /** Finished since the last request. */ exports: number; asked: number; askedAt: number; done: boolean };

const KEY = "nuzky.star";
const EXPORTS_BETWEEN = 3;
const DAY_MS = 24 * 60 * 60 * 1000;
const DAYS_TO_SECOND = 30;
const DAYS_TO_LATER = 180;

function load(): Saved {
  const v = stored<Partial<Saved>>(KEY);
  return { exports: Number(v?.exports) || 0, asked: Number(v?.asked) || 0, askedAt: Number(v?.askedAt) || 0, done: v?.done === true };
}

const save = (change: Partial<Saved>) => localStorage.setItem(KEY, JSON.stringify({ ...load(), ...change }));

function due({ exports, asked, askedAt, done }: Saved) {
  if (done || exports < EXPORTS_BETWEEN) return false;
  return asked === 0 || Date.now() - askedAt >= (asked === 1 ? DAYS_TO_SECOND : DAYS_TO_LATER) * DAY_MS;
}

let waiting = 0;

/** Counts a finished export, the person's own or their agent's, and asks at the next quiet moment once it is time. */
export function countExport(job: JobEvent) {
  if (job.status !== "done" || !(job.kind === "export" || (job.kind === "agent" && job.label === "Exporting"))) return;
  save({ exports: load().exports + 1 });
  if (!waiting && due(load())) waiting = window.setInterval(askWhenQuiet, 1000);
}

/** The toast about the export has gone, and the person is in Nuzky with nothing playing, open or running. */
function askWhenQuiet() {
  if (useEditor.getState().toasts.length > 0 || useSource.getState().playing || document.querySelector("[role=dialog]") || restartBlocker() || !leftAlone()) return;
  window.clearInterval(waiting);
  waiting = 0;
  const { asked } = load();
  save({ exports: 0, asked: asked + 1, askedAt: Date.now() });
  const never = () => save({ done: true });
  useEditor.getState().toast({
    kind: "info",
    text: "Like Nuzky?",
    thanks: "Thank you!",
    action: {
      label: "Star on GitHub",
      run: () => {
        never();
        openWebPage("repository");
      },
    },
    secondary: asked > 0 ? { label: "Don't ask again", run: never } : undefined,
  });
}
