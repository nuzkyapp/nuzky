import { createContext, useContext, useEffect, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Loader2 } from "lucide-react";
import { Button, LockReason, ProgressBar } from "../ui";

export const StepActionsSlot = createContext<HTMLElement | null>(null);

/** A step shown as a part of Settings rather than in Get set up: its text is quieter and its download is no prominent action. */
export const InSettings = createContext(false);
export const useInSettings = () => useContext(InSettings);

/** A step's own buttons, in the dialog's footer before Skip, Next or Done, so they stay in view while the step scrolls. */
export function StepActions({ children }: { children: ReactNode }) {
  const slot = useContext(StepActionsSlot);
  return slot && createPortal(children, slot);
}

/** A step's download: what it does, how far it is and Stop, which `stop` names. */
export function StepDownload({ text, label, progress, stop, onStop, className = "" }: { text: string; label: string; progress: number; stop: string; onStop: () => void; className?: string }) {
  return (
    <LockReason.Provider value={null}>
      <div className={`${className} flex flex-col gap-1.5`} role="status">
        <div className="flex items-center gap-2 text-[12px]">
          <Loader2 size={13} className="shrink-0 animate-spin text-accent" />
          <span className="min-w-0 flex-1 truncate text-fg">{text}</span>
          {progress > 0 && <span className="tabular text-muted">{Math.round(progress * 100)}%</span>}
          <Button variant="ghost" className="h-7 px-2" aria-label={stop} onClick={onStop}>
            Stop
          </Button>
        </div>
        <ProgressBar value={progress} label={label} />
      </div>
    </LockReason.Provider>
  );
}

/** Starting, stopping or ending a download removes the button that was pressed; the focus goes to what took its place. */
export function useDownloadFocus(running: boolean, stop: string, ended?: unknown) {
  useEffect(() => {
    if (document.activeElement !== document.body) return;
    document.querySelector<HTMLElement>(running ? `#setup-panel button[aria-label="${stop}"]` : "#setup-panel footer button:not([data-sample])")?.focus();
  }, [running, stop, ended]);
}
