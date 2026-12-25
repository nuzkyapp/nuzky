import { type ReactNode, useEffect, useState } from "react";
import { AlertTriangle, Check, Loader2 } from "lucide-react";
import { api, errorText } from "../../lib/api";
import { useEditor } from "../../lib/store";
import { MAC } from "../../lib/system";
import type { TerminalCommand } from "../../lib/types";
import { Command } from "../setup/agentConnect";
import { Button } from "../ui";
import { Group, Item } from "./parts";

const code = (text: string) => <code className="font-mono text-[11.5px] [overflow-wrap:anywhere]">{text}</code>;

const DETAIL: Record<TerminalCommand["state"], (path: ReactNode) => ReactNode> = {
  ready: (path) => <>Runs this Nuzky, from {path}</>,
  missing: () => "Edit and export from a terminal or a script",
  notOnPath: (path) => <>Added as {path}, where your terminal doesn't look yet. Log out and back in, or add that folder to your PATH.</>,
  anotherNuzky: (path) => <>Runs another copy of Nuzky, from {path}</>,
  anotherProgram: (path) => <>Another program has this name: {path}. Nuzky leaves it as it is.</>,
  byHand: () => "Flatpak keeps Nuzky from adding it. Run this once in a terminal:",
  inDiskImage: () => "Move Nuzky to Applications and open it from there to add it",
};

/** Settings › General, Terminal: whether `nuzky` in a terminal runs this copy, and one click that makes it so. */
export function TerminalSection() {
  const [command, setCommand] = useState<TerminalCommand | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.terminalCommand().then(setCommand, (e) => {
      setCommand(null);
      setError(errorText(e));
    });
  }, []);

  const change = async (on: boolean) => {
    setBusy(true);
    setError(null);
    try {
      const now = await api.setTerminalCommand(on);
      setCommand(now);
      if (now?.state === "ready") useEditor.getState().toast({ kind: "success", text: "Added. Open a new terminal and type nuzky." });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  // A build from source has none.
  if (command === null && !error) return null;
  return (
    <Group title="Terminal" id="terminal">
      <Item
        title={<>The {code("nuzky")} command</>}
        detail={
          command === undefined ? (
            "Looking for it…"
          ) : (
            command && (
              <span className="flex items-start gap-1">
                {command.state === "ready" && <Check size={12} strokeWidth={3} className="mt-[3px] shrink-0 text-ok" />}
                {(command.state === "anotherProgram" || command.state === "notOnPath") && <AlertTriangle size={12} className="mt-[3px] shrink-0 text-warn" />}
                <span className="min-w-0">{DETAIL[command.state](command.path && code(command.path))}</span>
              </span>
            )
          )
        }
      >
        {command && (command.addable || command.removable || command.state === "inDiskImage") && (
          <Button
            pill
            className="shrink-0"
            disabled={busy || command.state === "inDiskImage"}
            disabledReason={busy ? (MAC ? "Waiting for macOS, which may ask for your password…" : "One moment…") : "Nuzky runs from its disk image"}
            onClick={() => void change(!command.removable)}
          >
            {busy && <Loader2 size={12} className="animate-spin" />}
            {command.removable ? "Remove" : command.state === "anotherNuzky" ? "Use this Nuzky" : "Add"}
          </Button>
        )}
      </Item>
      {command?.byHand && (
        <div className="px-3.5 pb-3">
          <Command parts={command.byHand} />
        </div>
      )}
      {error && (
        <p className="flex items-start gap-1.5 border-t border-white/[.06] px-3.5 py-2.5 text-[12px] text-fg" role="alert">
          <AlertTriangle size={14} className="mt-px shrink-0 text-danger" />
          {error}
        </p>
      )}
    </Group>
  );
}
