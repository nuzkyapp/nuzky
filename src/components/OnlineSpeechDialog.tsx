import { useEffect, useRef, useState } from "react";
import { AlertTriangle } from "lucide-react";
import { loadElevenLabs, useElevenLabs } from "../lib/elevenlabs";
import { agree, askAnew, closeAsking, useOnlineSpeech } from "../lib/onlineSpeech";
import { KEY, PAID, REMADE, SENT, STANDING, WITHOUT_REASON, about, offerText } from "../lib/onlineWords";
import { formatDuration } from "../lib/time";
import { ElevenLabsKey } from "./ElevenLabsKey";
import { ElevenLabsLogo } from "./ElevenLabsLogo";
import { Button, trapTab } from "./ui";

/** Says why ElevenLabs would transcribe, what it gets and what that costs, before anything is sent there. */
export function OnlineSpeechDialog() {
  const { asking, saving, error } = useOnlineSpeech();
  const account = useElevenLabs((s) => s.account);
  const [shown, setShown] = useState(asking);
  if (asking && asking !== shown) setShown(asking);
  const dialog = useRef<HTMLDialogElement>(null);
  const open = !!asking;
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    if (!open) return void (d.open && d.close());
    if (d.open) return;
    void loadElevenLabs();
    d.showModal();
    d.focus();
  }, [open]);
  const cost = shown && (shown.again ? shown.look.again : shown.look.missing);
  const button = shown?.again ? "Transcribe again" : "Use ElevenLabs";
  const row = "flex items-baseline gap-4";
  return (
    <dialog
      data-exit
      ref={dialog}
      tabIndex={-1}
      aria-labelledby="online-speech-title"
      onCancel={(e) => {
        e.preventDefault();
        closeAsking();
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto max-h-[calc(100vh-48px)] w-[440px] flex-col rounded-[20px] p-6 text-fg open:flex outline-none backdrop:bg-black/45"
    >
      {shown && (
        <>
          <h2 id="online-speech-title" className="flex shrink-0 items-center gap-2 text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
            <ElevenLabsLogo size={15} /> Transcribe with ElevenLabs?
          </h2>
          <div className="-mx-6 min-h-0 overflow-y-auto px-6 text-[13px] leading-[18px] text-fg/85">
            <p className="mt-2">{shown.look.short ? offerText(shown.look.short, "computer") : WITHOUT_REASON}</p>
            <dl className="mt-4 flex flex-col gap-2 [&_dt]:w-[72px] [&_dt]:shrink-0 [&_dt]:text-muted [&_dd]:text-fg">
              <div className={row}>
                <dt>Sent</dt>
                <dd>{SENT}</dd>
              </div>
              <div className={row}>
                <dt>Paid by</dt>
                <dd>{PAID}</dd>
              </div>
            </dl>
            {cost && cost.durationUs > 0 && (
              <div className="mt-3 flex min-h-8 items-center justify-between gap-4 border-t border-white/[.07] pt-3" data-online-price>
                <span className="tabular text-muted">{formatDuration(cost.durationUs)} of sound in this video</span>
                <span className="tabular font-semibold text-fg">{about(cost.price)}</span>
              </div>
            )}
            {shown.again && shown.remakes && <p className="mt-3">{REMADE}</p>}
            {account === null && (
              <div className="mt-4">
                <p className="mb-2 text-[12px] leading-[18px] text-muted">{KEY}</p>
                <ElevenLabsKey onConnected={() => void askAnew()} />
              </div>
            )}
            <p className="mt-3 text-[12px] leading-[18px] text-muted">{STANDING(button, "Accuracy")}</p>
            {error && (
              <p role="alert" className="mt-3 flex items-start gap-1.5 text-[12px] leading-[18px] text-fg">
                <AlertTriangle size={14} className="mt-0.5 shrink-0 text-warn" />
                <span className="min-w-0 select-text">{error}</span>
              </p>
            )}
          </div>
          <div className="mt-6 flex shrink-0 justify-end gap-2">
            <Button pill onClick={closeAsking}>
              Cancel
            </Button>
            <Button
              pill
              variant="primary"
              disabled={!account || saving}
              disabledReason={account === null ? "Connect ElevenLabs first" : "Checking your account…"}
              onClick={() => void agree()}
              data-online-agree
            >
              {button}
            </Button>
          </div>
        </>
      )}
    </dialog>
  );
}
