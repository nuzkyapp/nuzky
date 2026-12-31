import { useEffect, useState } from "react";
import { Check, ExternalLink, Loader2 } from "lucide-react";
import { disconnectElevenLabs, loadElevenLabs, useElevenLabs } from "../../lib/elevenlabs";
import { ElevenLabsKey } from "../ElevenLabsKey";
import { ElevenLabsLogo } from "../ElevenLabsLogo";
import { BrowserFailed, openWebPage } from "../WebPage";
import { Button } from "../ui";

/** The ElevenLabs account in Settings › AI: its API key, the credits left and Disconnect. */
export function ElevenLabsSection() {
  const account = useElevenLabs((s) => s.account);
  const [browserFailed, setBrowserFailed] = useState<string | null>(null);
  useEffect(() => void loadElevenLabs(), []);
  const credits = account?.credits;
  return (
    <div className="flex flex-col gap-3 rounded-[10px] border border-white/[.05] bg-white/[.024] px-3.5 py-3">
      <div className="flex items-center gap-3">
        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-white text-black">
          <ElevenLabsLogo size={18} />
        </span>
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-[13px] font-semibold text-fg">ElevenLabs</span>
          {account ? (
            <span className="tabular flex items-center gap-1 text-[12px] text-muted">
              <Check size={13} className="shrink-0 text-ok" />
              {credits ? `${Math.max(0, credits.limit - credits.used).toLocaleString("en-US")} of ${credits.limit.toLocaleString("en-US")} credits left` : `Connected with the key ${account.hint}`}
            </span>
          ) : account === undefined ? (
            <span role="status" className="flex items-center gap-1.5 text-[12px] text-muted">
              <Loader2 size={12} className="animate-spin" /> Checking…
            </span>
          ) : (
            <span className="text-[12px] text-muted">Sounds and music made on your ElevenLabs account, which it charges for each one.</span>
          )}
        </div>
        {account && (
          <Button pill variant="ghost" title={`Removes the key ${account.hint} from this computer`} onClick={() => void disconnectElevenLabs()}>
            Disconnect
          </Button>
        )}
      </div>
      {account === null && <ElevenLabsKey />}
      {credits && (
        <button type="button" onClick={() => openWebPage("elevenLabsCredits", setBrowserFailed)} className="flex items-center gap-1 self-start text-[12px] font-medium text-accent hover:underline">
          Manage credits <ExternalLink size={12} />
        </button>
      )}
      {browserFailed && <BrowserFailed url={browserFailed} />}
    </div>
  );
}
