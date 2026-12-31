import { useState } from "react";
import { AlertCircle, ExternalLink, Loader2 } from "lucide-react";
import { plainError } from "../lib/api";
import { connectElevenLabs, useElevenLabs } from "../lib/elevenlabs";
import { Button, LockReason } from "./ui";
import { BrowserFailed, openWebPage } from "./WebPage";

/** Where the user's ElevenLabs API key is pasted. It is checked before it is kept, and what is typed stays when it is refused. */
export function ElevenLabsKey({ onConnected }: { onConnected?: () => void }) {
  const connecting = useElevenLabs((s) => s.connecting);
  const error = useElevenLabs((s) => s.error);
  const [key, setKey] = useState("");
  const [browserFailed, setBrowserFailed] = useState<string | null>(null);
  return (
    // A key changes no project, so an agent's run does not lock it.
    <LockReason.Provider value={null}>
      <form
        className="flex flex-col gap-2 text-[12px] leading-4"
        onSubmit={async (e) => {
          e.preventDefault();
          if (key.trim() && (await connectElevenLabs(key.trim()))) onConnected?.();
        }}
      >
        <div className="flex gap-2">
          <input
            type="password"
            value={key}
            onChange={(e) => {
              setKey(e.target.value);
              useElevenLabs.setState({ error: null });
            }}
            onKeyDown={(e) => {
              // Typing must not reach the editor's shortcuts; Escape on an empty field still does.
              if (e.key !== "Escape") e.stopPropagation();
            }}
            placeholder="Paste your API key"
            aria-label="ElevenLabs API key"
            aria-invalid={!!error || undefined}
            autoComplete="off"
            spellCheck={false}
            data-elevenlabs-key
            className={`h-7 min-w-0 flex-1 rounded-[6px] border bg-white/[.055] px-2 text-[12px] text-fg outline-none placeholder:text-muted focus:border-accent ${error ? "border-danger" : "border-white/[.08]"}`}
          />
          <Button type="submit" className="h-7 text-[12px]" disabled={!key.trim() || connecting} disabledReason={connecting ? "Checking the key…" : "Paste your API key first"}>
            {connecting && <Loader2 size={12} className="animate-spin" />}
            Connect
          </Button>
        </div>
        {error && (
          <p role="alert" className="flex items-start gap-1.5 text-fg">
            <AlertCircle size={14} className="mt-px shrink-0 text-danger" />
            <span className="min-w-0 select-text">{plainError(error)}</span>
          </p>
        )}
        <button type="button" onClick={() => openWebPage("elevenLabsKeys", setBrowserFailed)} className="flex items-center gap-1 self-start font-medium text-accent hover:underline">
          Get a key <ExternalLink size={12} />
        </button>
        {browserFailed && <BrowserFailed url={browserFailed} />}
      </form>
    </LockReason.Provider>
  );
}
