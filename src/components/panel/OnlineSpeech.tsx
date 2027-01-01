import { X } from "lucide-react";
import { chooseElevenLabs, notNow, useOnlineSpeech } from "../../lib/onlineSpeech";
import { about, offerText, offerTitle, priceLine } from "../../lib/onlineWords";
import type { OnlineSpeech } from "../../lib/types";
import { ElevenLabsLogo } from "../ElevenLabsLogo";
import { Button, IconButton } from "../ui";

/** What ElevenLabs charges for the transcript that starts beside it. Words this computer got wrong before can be recognised
 * anew with `again`. */
export function OnlinePrice({ look, again, busy }: { look: OnlineSpeech | null; again: () => void; busy: boolean }) {
  if (!look?.on) return null;
  const old = look.missing.durationUs === 0 && look.again.durationUs > 0;
  const weak = old && !!look.short?.made;
  return (
    <p className="tabular flex min-w-0 flex-wrap items-center gap-x-1.5 text-[12px] leading-4 text-muted" data-online-price>
      <ElevenLabsLogo size={11} />
      <span className="min-w-0">{weak ? "These words are from this computer." : priceLine(look)}</span>
      {old && !busy && (
        <button type="button" onClick={again} className="font-medium text-accent hover:underline" data-online-again>
          Transcribe again, {about(look.again.price).toLowerCase()}
        </button>
      )}
    </p>
  );
}

/** Offers ElevenLabs where this computer gets many words wrong, until it is used or Not now is chosen. `again` recognises
 * anew what was already recognised here. */
export function OnlineOffer({ look, again, blocked }: { look: OnlineSpeech | null; again: () => void; blocked?: string | null }) {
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
        <Button className="h-7 text-[12px]" disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => void chooseElevenLabs(short.made ? again : null)}>
          <ElevenLabsLogo size={11} /> {short.made ? "Transcribe with ElevenLabs…" : "Use ElevenLabs…"}
        </Button>
      </span>
    </section>
  );
}
