import { X } from "lucide-react";
import { chooseElevenLabs, notNow, useOnlineSpeech } from "../../lib/onlineSpeech";
import { againLabel, isOld, isOnline, offerText, offerTitle, priceLine } from "../../lib/onlineWords";
import type { JobEvent, OnlineSpeech } from "../../lib/types";
import { ElevenLabsLogo } from "../ElevenLabsLogo";
import { Button, IconButton } from "../ui";

/** What ElevenLabs charges for the transcript that starts beside it. Words that are from this computer can be recognised
 * anew with `again`. */
export function OnlinePrice({ look, again, job }: { look: OnlineSpeech | null; again: () => void; job: JobEvent | undefined }) {
  if (!look?.on || isOnline(job?.phase)) return null;
  if (isOld(look) && !job)
    return (
      <div className="flex flex-col gap-1.5" data-online-price>
        <p className="text-[12px] leading-4 text-muted">These words are from this computer.</p>
        <Button className="tabular h-7 text-[12px]" onClick={again} data-online-again>
          <ElevenLabsLogo size={11} /> {againLabel(look)}
        </Button>
      </div>
    );
  return (
    <p className="tabular flex min-w-0 items-center gap-1.5 text-[12px] leading-4 text-muted" data-online-price>
      <ElevenLabsLogo size={11} /> {priceLine(look)}
    </p>
  );
}

/** Offers ElevenLabs where this computer gets many words wrong, until it is used or Not now is chosen. `again` recognises
 * anew what was already recognised here, and `remakes` the captions then. */
export function OnlineOffer({ look, again, remakes = false, clipIds = null }: { look: OnlineSpeech | null; again: () => void; remakes?: boolean; clipIds?: string[] | null }) {
  const closed = useOnlineSpeech((s) => s.closed);
  const short = look?.short;
  if (!short || look.on || closed.includes(short.language)) return null;
  return (
    <section aria-label={offerTitle(short, "computer")} data-online-offer className="relative flex flex-col gap-1 rounded-[10px] bg-white/[.05] p-3 shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)]">
      <h3 className="pr-7 text-[13px] font-semibold leading-[18px] text-fg">{offerTitle(short, "computer")}</h3>
      <p className="text-[12px] leading-4 text-muted [@media(max-height:820px)]:hidden">{offerText(short, "computer")}</p>
      <IconButton label="Not now" className="absolute top-1.5 right-1.5 h-7 w-7" onClick={() => notNow(short.language)}>
        <X size={14} />
      </IconButton>
      <span className="mt-1.5 flex">
        <Button className="h-7 text-[12px]" onClick={() => void chooseElevenLabs(short.made ? again : null, remakes, clipIds)}>
          <ElevenLabsLogo size={11} /> {short.made ? (look.agreed ? againLabel(look) : "Transcribe with ElevenLabs…") : look.agreed ? "Use ElevenLabs" : "Use ElevenLabs…"}
        </Button>
      </span>
    </section>
  );
}
