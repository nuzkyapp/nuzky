import { useState } from "react";
import { Loader2, Play, Square } from "lucide-react";
import { toggleSample } from "../lib/readAloud";
import { stopPreview, useSounds } from "../lib/sounds";
import type { VoiceInfo } from "../lib/types";
import { Button, Checkbox, IconButton } from "./ui";
import { BrowserFailed, openWebPage } from "./WebPage";

/** Has the voice say its sample, which comes with Nuzky, so it can be heard before it is downloaded. */
export function VoiceSample({ voice, named = false }: { voice: VoiceInfo; named?: boolean }) {
  const sample = useSounds((s) => (s.preview?.id === `voice:${voice.id}` ? s.preview : null));
  const label = sample ? `Stop the sample of ${voice.name}` : `Play a sample of ${voice.name}`;
  const icon = sample?.loading ? <Loader2 size={14} className="animate-spin" /> : sample ? <Square size={11} fill="currentColor" /> : <Play size={13} fill="currentColor" />;
  const toggle = () => (sample ? stopPreview() : toggleSample(voice));
  return named ? (
    <Button className="h-7 gap-1.5 self-start px-2.5 text-[12px]" aria-label={label} aria-pressed={!!sample} onClick={toggle} data-voice-sample>
      {icon} {sample ? "Stop" : `Hear ${voice.name}`}
    </Button>
  ) : (
    <IconButton label={label} aria-pressed={!!sample} onClick={toggle} data-voice-sample>
      {icon}
    </IconButton>
  );
}

export function TermsLink({ voice, onFailed }: { voice: VoiceInfo; onFailed?: (url: string) => void }) {
  return (
    <button type="button" className="font-medium text-accent hover:underline" onClick={() => openWebPage("supertonicTerms", onFailed)}>
      {voice.terms?.name} licence
    </button>
  );
}

/** What to know of a voice before it is downloaded: how it sounds, what to expect, and the terms to agree to. */
export function VoiceTerms({ voice, agreed = false, onAgree }: { voice: VoiceInfo; agreed?: boolean; onAgree?: (agreed: boolean) => void }) {
  const [failed, setFailed] = useState<string | null>(null);
  const { terms } = voice;
  return (
    <div className="mt-3 flex flex-col gap-3 text-[12px] leading-[18px] text-fg/85">
      <VoiceSample voice={voice} named />
      {voice.caution && <p>{voice.caution}</p>}
      {terms && (
        <>
          <div>
            <p className="font-medium text-fg">Terms of this voice</p>
            <p className="mt-0.5">{terms.duty} What it says is your responsibility.</p>
            <p className="mt-2">Never use it for:</p>
            <ul className="mt-0.5 list-disc pl-4 marker:text-muted">
              {terms.forbidden.map((use) => (
                <li key={use}>{use}</li>
              ))}
            </ul>
            <p className="mt-2">
              This is a summary. What counts is the <TermsLink voice={voice} onFailed={setFailed} />.
            </p>
          </div>
          {failed && <BrowserFailed url={failed} />}
          {onAgree && <Checkbox label="I agree to these terms" checked={agreed} onChange={onAgree} />}
        </>
      )}
    </div>
  );
}

export const AGREE_FIRST = "Agree to the terms of this voice first";
