import { Eye, Lock, Puzzle, Square, X } from "lucide-react";
import { stop, stopMember, useAgent } from "../lib/agent";
import { closeLooks, teamShown, useLooks } from "../lib/agentVersions";
import { who } from "../lib/agentCursor";
import { AT_WORK } from "../lib/agentTeam";
import { PLUGIN_RUN, stopAiRun, useEditor } from "../lib/store";
import { labelWidth } from "../lib/textWidth";

const LABEL_MAX = 220;

const SHELL = "flex min-w-0 shrink-0 items-center gap-2 rounded-full bg-accent/[.12] py-1 pr-1 pl-3 text-[13px] font-medium whitespace-nowrap text-fg inset-ring inset-ring-accent/35";
const ACTION = "flex h-full shrink-0 items-center gap-1.5 rounded-full bg-white/10 px-2.5 text-[12px] font-semibold text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.16] active:brightness-90";

/** While a version of the AI's is on the timeline in place of the project, which one, and the way back. */
function VersionCapsule({ name, className, short }: { name: string; className: string; short: boolean }) {
  return (
    <div data-spot="run-bar" role="status" title={`The timeline and the preview show ${name}. Your project is as it was.`} className={`${SHELL} ${className}`}>
      <Eye size={14} className="shrink-0 text-accent-light" />
      <span data-run-label data-full={Math.min(LABEL_MAX, labelWidth(`Version ${name}`, 500, 13))} className="max-w-[220px] truncate">
        {!short && <span className="font-normal text-muted">Version </span>}
        {name}
      </span>
      <button type="button" className={ACTION} title="Keep the project as it is (Esc). The versions stay in the chat." onClick={closeLooks}>
        <X size={12} />
        Close
      </button>
    </div>
  );
}

/** While an agent or a plugin edits, who it is and Stop, which keeps what it did so far and hands the project back. */
export function AiRunCapsule({ className = "h-8", short = false }: { className?: string; short?: boolean }) {
  const run = useEditor((s) => (s.lockShown ? s.aiRun : null));
  const client = useEditor((s) => s.snap?.openRunAgent ?? null);
  const watching = useEditor((s) => s.watching);
  const version = useEditor((s) => s.comparing?.version);
  const look = useLooks((s) => s.looks.find((l) => l.version === version)?.name);
  const members = useAgent((s) => (watching === null ? null : teamShown(s.items, true, true)?.members));
  const atWork = members?.flatMap((m, i) => (AT_WORK.has(m.state) ? [i] : [])) ?? [];
  // Stop stops the agent the bar names: the one on show, or the last one left. Once the one on show has ended, it is all the others.
  const named = watching !== null && atWork.includes(watching) ? watching : atWork.length === 1 ? atWork[0] : null;
  const several = named === null && atWork.length > 1;
  const agent = useAgent(() => who(client).name.replace(/^Claude Code$/, "Claude"));
  const name = named === null ? agent : members![named].name;
  if (look) return <VersionCapsule name={look} className={className} short={short} />;
  if (!run) return null;
  const plugin = run.startsWith(PLUGIN_RUN) ? run.slice(PLUGIN_RUN.length) : null;
  const full = Math.min(LABEL_MAX, plugin ? labelWidth(plugin, 500, 13) + labelWidth(" is running", 400, 13) : labelWidth(`${name} is editing`, 500, 13));
  return (
    <div
      data-spot="run-bar"
      role="status"
      title={plugin ? (short ? `${plugin} is running` : undefined) : `${name} is editing: ${run}`}
      className={`${SHELL} ${className}`}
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
          named === null ? "Editing" : name
        ) : (
          `${name} is editing`
        )}
      </span>
      <button
        type="button"
        className={ACTION}
        title={several ? "Stop all agents. What they did so far stays." : atWork.length > 1 ? `Stop ${name}. What it did so far stays, and the others go on.` : "Stop the AI, keep what it did so far, and edit yourself"}
        onClick={() => {
          if (named !== null && atWork.length > 1) stopMember(named);
          else void (members ? stop() : stopAiRun()).then(() => useEditor.setState({ view: "editor", launcherOpen: false }));
        }}
      >
        <Square size={11} strokeWidth={2.25} />
        {several ? "Stop all" : "Stop"}
      </button>
    </div>
  );
}
