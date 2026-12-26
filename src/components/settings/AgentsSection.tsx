import { type ReactNode, useEffect, useRef, useState } from "react";
import { AlertTriangle, Check } from "lucide-react";
import { api, errorText } from "../../lib/api";
import { copyText } from "../../lib/clipboard";
import { useEditor } from "../../lib/store";
import { useSandbox } from "../../lib/system";
import type { AgentAccess, AgentConnection, AgentKind, AgentSetup } from "../../lib/types";
import { CLAY } from "../../lib/agentCursor";
import { AgentMark, KIND_AGENT } from "../ai/AgentMark";
import { BrandIcon } from "../BrandIcons";
import { Command } from "../setup/agentConnect";
import { AiLock, Button, Checkbox, Switch } from "../ui";

const STATE_TEXT: Record<AgentConnection["state"], string> = {
  connected: "Connected",
  other: "Set up for another copy of Nuzky or turned off",
  missing: "Not connected",
  unreadable: "Its settings file could not be read",
  hidden: "Flatpak hides its settings from Nuzky",
};

const COPIES: { setup: AgentSetup; label: string; name: string; mark?: ReactNode }[] = [
  { setup: "claude", label: "Claude Desktop", name: "Claude Desktop", mark: <BrandIcon brand="claude" size={13} color={CLAY} /> },
  { setup: "cursor", label: "Cursor", name: "Cursor", mark: <BrandIcon brand="cursor" size={13} /> },
  { setup: "opencode", label: "OpenCode", name: "OpenCode", mark: <BrandIcon brand="opencode" size={13} /> },
  { setup: "other", label: "Other agent", name: "your agent" },
];

/** Agents outside Nuzky, in Settings › AI: one click writes Nuzky into Claude Code's, Codex's or Antigravity CLI's own settings, a copy serves any other agent, and Agent access decides whether they may edit. */
export function AgentsSection() {
  const [rows, setRows] = useState<AgentConnection[] | null>(null);
  const [access, setAccess] = useState<AgentAccess | null>(null);
  // Read when the pane shows, so a copy happens within the click: WebKit copies only from something the user did.
  const [setups, setSetups] = useState<Record<AgentSetup, string> | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<AgentKind | null>(null);
  const allowPrograms = useSandbox((s) => s.allowPrograms);
  const section = useRef<HTMLDivElement>(null);

  useEffect(() => {
    api.agentConnections().then(setRows, (e) => setError(errorText(e)));
    api.agentAccess().then(setAccess, (e) => setError(errorText(e)));
    Promise.all(COPIES.map((c) => api.agentSetup(c.setup))).then(
      (texts) => setSetups(Object.fromEntries(COPIES.map((c, i) => [c.setup, texts[i]])) as Record<AgentSetup, string>),
      (e) => setError(errorText(e)),
    );
  }, []);

  // A connected agent's button goes away, so focus moves on to the next Connect, else to Agent access.
  const refocus = useRef(false);
  useEffect(() => {
    if (!refocus.current) return;
    refocus.current = false;
    (section.current?.querySelector<HTMLElement>("[data-autofocus]") ?? section.current?.querySelector<HTMLElement>("[role=switch]"))?.focus();
  }, [rows]);

  const connect = async (row: AgentConnection) => {
    setBusy(row.agent);
    setError(null);
    try {
      const done = await api.connectAgent(row.agent);
      refocus.current = !!section.current?.contains(document.activeElement);
      setRows((all) => all?.map((r) => (r.agent === done.agent ? done : r)) ?? null);
      // Connecting turns Agent access on, now and at every launch.
      setAccess(await api.agentAccess());
      const old = done.backups.length > 1 ? " Your old settings are backed up next to them." : done.backups.length ? ` Your old settings are in ${done.backups[0]}.` : "";
      useEditor.getState().toast({ kind: "success", text: `${done.name} is connected. Restart ${done.name}, then ask it to edit your video.${old}` });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const changeAccess = async (on: boolean, atLaunch: boolean) => {
    setError(null);
    try {
      setAccess(await api.setAgentAccess(on, atLaunch));
    } catch (e) {
      setError(errorText(e));
    }
  };

  const copy = async (name: string, text: string) => {
    setError(null);
    try {
      await copyText(text, "The clipboard is not available here.");
      const next = !access?.on ? " Turn on Agent access so it can edit." : !access.atLaunch ? " Check Turn on when Nuzky starts so it can edit after a restart too." : "";
      useEditor.getState().toast({ kind: "success", text: `Copied the setup for ${name}.${next}` });
    } catch (e) {
      setError(errorText(e));
    }
  };

  // The copy comes first, within the click WebKit wants it in.
  const connectByHand = async (row: AgentConnection, text: string) => {
    setError(null);
    try {
      await copyText(text, "The clipboard is not available here.");
      setAccess(await api.setAgentAccess(true, true));
      useEditor.getState().toast({ kind: "success", text: row.agent === "antigravity" ? `Copied the setup. It says where to put it. Then restart ${row.name}.` : `Copied. Run it in a terminal, then restart ${row.name} and ask it to edit your video.` });
    } catch (e) {
      setError(errorText(e));
    }
  };

  const hidden = rows?.some((r) => r.state === "hidden");
  const first = rows?.find((r) => r.state !== "connected" && r.state !== "unreadable");
  return (
    <div ref={section} className="flex flex-col gap-3">
      <div className="flex flex-col rounded-[10px] border border-white/[.05] bg-white/[.024] [&_.btn]:h-7 [&_.btn]:px-3 [&_.btn]:text-[12px] [&_.btn]:font-semibold [&_.btn:not(.btn-prominent)]:shadow-none">
        {access && (
          <AiLock>
            <div role="group" aria-label="Agent access" data-setting="agent-access" className="flex flex-col gap-2.5 px-3.5 py-3">
              <div className="flex items-center gap-3">
                <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span className="text-[13px] font-semibold text-fg">Agent access</span>
                  <span className={`text-[12px] ${access.on ? "text-fg" : "text-muted"}`}>
                    {access.on ? "Agents outside Nuzky can edit the open project" : "Off. Agents outside Nuzky can't edit"}
                  </span>
                </div>
                <Switch label="Agent access" checked={access.on} onChange={(on) => void changeAccess(on, access.atLaunch)} />
              </div>
              <Checkbox label="Turn on when Nuzky starts" checked={access.atLaunch} onChange={(atLaunch) => void changeAccess(access.on, atLaunch)} />
            </div>
          </AiLock>
        )}
        {rows === null && !error && <p className="border-t border-white/[.05] px-3.5 py-3 text-[12px] text-muted">Reading the agents' settings…</p>}
        {rows?.map((row) => (
          <div key={row.agent} role="group" aria-label={row.name} className="flex min-h-[60px] items-center gap-3 border-t border-white/[.05] px-3.5 py-2.5">
            <AgentMark agent={KIND_AGENT[row.agent]} size={20} />
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="text-[13px] font-semibold text-fg">{row.name}</span>
              <span className={`flex min-w-0 items-center gap-1 text-[12px] ${row.state === "connected" && access?.on ? "text-fg" : "text-muted"}`} title={row.problem ?? row.path}>
                {row.state === "connected" && access?.on && <Check size={13} className="shrink-0 text-ok" />}
                {row.state === "unreadable" && <AlertTriangle size={13} className="shrink-0 text-warn" />}
                <span className="shrink-0">{row.state === "connected" && access && !access.on ? "Connected. Agent access is off" : STATE_TEXT[row.state]}</span>
                {row.state !== "hidden" && <span className="min-w-0 truncate text-muted">· {row.path}</span>}
              </span>
            </div>
            {/* A connected agent needs nothing more here; "Connected" says so. */}
            {row.byHand ? (
              <Button pill data-autofocus={row === first || undefined} onClick={() => void connectByHand(row, row.byHand!)}>
                {row.agent === "antigravity" ? "Copy setup" : "Copy command"}
              </Button>
            ) : row.state !== "connected" && (
              <Button
                pill
                data-autofocus={row === first || undefined}
                disabled={row.state === "unreadable" || busy !== null}
                disabledReason={row.state === "unreadable" ? `Fix ${row.path} first; Nuzky does not change a file it cannot read` : "Connecting…"}
                onClick={() => void connect(row)}
              >
                {row.state === "other" ? "Reconnect" : "Connect"}
              </Button>
            )}
          </div>
        ))}
      </div>
      <div role="group" aria-labelledby="connect-copy" className="mt-1 flex flex-col gap-2">
        <span id="connect-copy" className="text-[12px] text-muted">
          Copy the setup for another agent
        </span>
        <div className="flex flex-wrap gap-2">
          {COPIES.map((c) => (
            <Button key={c.setup} pill disabled={!setups} disabledReason="Reading this app's location…" onClick={() => setups && void copy(c.name, setups[c.setup])}>
              {c.mark}
              {c.label}
            </Button>
          ))}
        </div>
      </div>
      {error && (
        <p className="flex items-start gap-1.5 text-[12px] text-fg" role="alert">
          <AlertTriangle size={14} className="mt-px shrink-0 text-danger" />
          {error}
        </p>
      )}
      {hidden ? (
        <p className="text-[12px] text-muted">The command adds Nuzky to the agent's own settings, in place of another Nuzky there. Copying it also turns on Agent access.</p>
      ) : (
        <p className="text-[12px] text-muted">Connect backs up the agent's settings and adds only Nuzky. For Gemini, it also lets Antigravity CLI use Nuzky's tools without asking.</p>
      )}
      {allowPrograms && (
        <div>
          <p className="text-[12px] leading-[18px] text-muted">To use these agents in Nuzky's own AI panel too, let Nuzky start programs outside Flatpak: run this in a terminal, then quit and open Nuzky again.</p>
          <Command parts={allowPrograms.split(" ")} />
        </div>
      )}
    </div>
  );
}
