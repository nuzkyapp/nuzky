import { Lock, Puzzle, Square } from "lucide-react";
import { useAgent } from "../lib/agent";
import { who } from "../lib/agentCursor";
import { PLUGIN_RUN, stopAiRun, useEditor } from "../lib/store";
import { labelWidth } from "../lib/textWidth";

const LABEL_MAX = 220;

/** While an agent or a plugin edits, who it is and Stop, which keeps what it did so far and hands the project back. */
export function AiRunCapsule({ className = "h-8", short = false }: { className?: string; short?: boolean }) {
  const run = useEditor((s) => (s.lockShown ? s.aiRun : null));
  const client = useEditor((s) => s.snap?.openRunAgent ?? null);
  const name = useAgent(() => who(client).name.replace(/^Claude Code$/, "Claude"));
  if (!run) return null;
  const plugin = run.startsWith(PLUGIN_RUN) ? run.slice(PLUGIN_RUN.length) : null;
  const full = Math.min(LABEL_MAX, plugin ? labelWidth(plugin, 500, 13) + labelWidth(" is running", 400, 13) : labelWidth(`${name} is editing`, 500, 13));
  return (
    <div
      data-tour="run-bar"
      role="status"
      title={plugin ? (short ? `${plugin} is running` : undefined) : `${name} is editing: ${run}`}
      className={`flex min-w-0 shrink-0 items-center gap-2 rounded-full bg-accent/[.12] py-1 pr-1 pl-3 text-[13px] font-medium whitespace-nowrap text-fg inset-ring inset-ring-accent/35 ${className}`}
    >
      {plugin ? <Puzzle size={14} className="shrink-0 text-[#64b5ff]" /> : <Lock size={14} className="shrink-0 text-[#64b5ff]" />}
      <span data-run-label data-full={full} className="max-w-[220px] truncate">
        {plugin ? (
          short ? (
            plugin
          ) : (
            <>
              {plugin} <span className="font-normal text-muted">is running</span>
            </>
          )
        ) : short ? (
          "Editing"
        ) : (
          `${name} is editing`
        )}
      </span>
      <button
        type="button"
        className="flex h-full shrink-0 items-center gap-1.5 rounded-full bg-white/10 px-2.5 text-[12px] font-semibold text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.16] active:brightness-90"
        title="Stop the AI, keep what it did so far, and edit yourself"
        onClick={() => void stopAiRun().then(() => useEditor.setState({ view: "editor", launcherOpen: false }))}
      >
        <Square size={11} strokeWidth={2.25} />
        Stop
      </button>
    </div>
  );
}
