import { Lock, Puzzle, Square } from "lucide-react";
import { useAgent } from "../lib/agent";
import { who } from "../lib/agentCursor";
import { PLUGIN_RUN, stopAiRun, useEditor } from "../lib/store";
import { Button, LockReason } from "./ui";

/** While an agent or a plugin edits, who it is and Stop, which keeps what it did so far and hands the project back. */
export function AiRunCapsule() {
  const run = useEditor((s) => (s.lockShown ? s.aiRun : null));
  const client = useEditor((s) => s.snap?.openRunAgent ?? null);
  const name = useAgent(() => who(client).name);
  if (!run) return null;
  const plugin = run.startsWith(PLUGIN_RUN) ? run.slice(PLUGIN_RUN.length) : null;
  return (
    <LockReason.Provider value={null}>
      <div
        data-tour="run-bar"
        role="status"
        title={plugin ? undefined : `${name} is editing: ${run}`}
        className="flex h-8 min-w-0 shrink-0 items-center gap-2 rounded-full bg-accent/[.12] pr-1 pl-3 text-[12px] font-medium whitespace-nowrap text-fg inset-ring inset-ring-accent/55"
      >
        {plugin ? <Puzzle size={13} className="shrink-0 text-accent" /> : <Lock size={13} className="shrink-0 text-accent" />}
        <span className="max-w-[220px] truncate">
          {plugin ? (
            <>
              {plugin} <span className="font-normal text-muted">is running</span>
            </>
          ) : (
            `${name} is editing`
          )}
        </span>
        <Button
          pill
          className="h-6 shrink-0 gap-1.5 px-2.5 text-[12px]"
          title="Stop the AI, keep what it did so far, and edit yourself"
          onClick={() => void stopAiRun().then(() => useEditor.setState({ view: "editor", launcherOpen: false }))}
        >
          <Square size={9} className="fill-current" />
          Stop
        </Button>
      </div>
    </LockReason.Provider>
  );
}
