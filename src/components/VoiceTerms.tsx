import { useState } from "react";
import { Loader2, Play, Square } from "lucide-react";
import { toggleSample } from "../lib/readAloud";
import { useSounds } from "../lib/sounds";
import { MAC } from "../lib/system";
import type { VoiceInfo } from "../lib/types";
import { formatBytes } from "./settings/parts";
import { Button, IconButton } from "./ui";
import { BrowserFailed, openWebPage } from "./WebPage";

/** What the natural voices ask of the computer, said before anything is downloaded. */
export const naturalNeeds = (v: VoiceInfo) => {
  const size = formatBytes(v.memoryMb * 1e6).replace(".0", "");
  return MAC ? `While one reads, it uses about ${size} of memory, so close other large apps.` : `While one reads, it uses about ${size} of the graphics card's memory, so close games.`;
};

/** Has the voice say its sample, which comes with Nuzky, so it can be heard before it is downloaded. */
export function VoiceSample({ voice, named = false }: { voice: VoiceInfo; named?: boolean }) {
  const sample = useSounds((s) => (s.preview?.id === `voice:${voice.id}` ? s.preview : null));
  const label = sample ? `Stop the sample of ${voice.name}` : `Play a sample of ${voice.name}`;
  const icon = sample?.loading ? <Loader2 size={14} className="animate-spin" /> : sample ? <Square size={11} fill="currentColor" className={named ? undefined : "text-accent"} /> : <Play size={13} fill="currentColor" />;
  const toggle = () => toggleSample(voice);
  return named ? (
    <Button className="h-7 gap-1.5 self-start px-2.5 text-[12px]" aria-label={label} aria-pressed={!!sample} onClick={toggle} data-voice-sample>
      {icon} {sample ? "Stop" : `Hear ${voice.name}`}
    </Button>
  ) : (
    <IconButton label={label} aria-pressed={!!sample} onClick={toggle} className="-outline-offset-2" data-voice-sample>
      {icon}
    </IconButton>
  );
}

export function TermsLink({ children, onFailed }: { children: string; onFailed?: (url: string) => void }) {
  return (
    <button type="button" className="font-medium text-accent hover:underline" onClick={() => openWebPage("supertonicTerms", onFailed)}>
      {children}
    </button>
  );
}

/** What to know of a voice before it is downloaded: what to expect, how it sounds, and its terms. */
export function VoiceDetails({ voice }: { voice: VoiceInfo }) {
  const [failed, setFailed] = useState<string | null>(null);
  const { terms } = voice;
  return (
    <div className="mt-2 flex flex-col gap-3">
      {voice.natural && <p>{naturalNeeds(voice)}</p>}
      {voice.caution && <p>{voice.caution}</p>}
      <VoiceSample voice={voice} named />
      {terms && (
        <div className="text-[12px] leading-[18px]">
          <p className="font-medium text-fg">Terms of this voice</p>
          <p className="mt-0.5">{terms.duty} What it says is your responsibility.</p>
          <p className="mt-2">Never use it for:</p>
          <ul className="mt-0.5 list-disc pl-4 marker:text-muted">
            {terms.forbidden.map((use) => (
              <li key={use}>{use}</li>
            ))}
          </ul>
          <p className="mt-2">
            This is a summary. What counts is the <TermsLink onFailed={setFailed}>{`${terms.name} licence`}</TermsLink>.
          </p>
          {failed && <BrowserFailed url={failed} />}
        </div>
      )}
    </div>
  );
}
