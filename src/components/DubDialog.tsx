import { useEffect, useRef } from "react";
import { AlertTriangle } from "lucide-react";
import { closeDub, dubInto, openDub, speaksIn, startDub, useDub } from "../lib/dub";
import { about, loadElevenLabs, useElevenLabs } from "../lib/elevenlabs";
import { formatDuration } from "../lib/time";
import { languageName } from "../lib/transcript";
import { ElevenLabsKey } from "./ElevenLabsKey";
import { Select } from "./panel/SpeechControls";
import { Button, Checkbox, Segmented, trapTab } from "./ui";

/** Asks into which language the video is dubbed, and says what is sent and what it costs before anything is. */
export function DubDialog() {
  const { open, plan, to, sameVoice, also, error, starting } = useDub();
  const account = useElevenLabs((s) => s.account);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    if (!open) return void (d.open && d.close());
    if (d.open) return;
    void loadElevenLabs();
    d.showModal();
    d.focus();
  }, [open]);
  const name = plan?.languages.find(([code]) => code === to)?.[1] ?? "";
  const silent = !!plan && !plan.speaks && also.length === 0;
  const ready = !!plan && !!account && !starting && !silent;
  const musicStays = !!plan && (plan.musicStays || plan.unknown.some(([id]) => !also.includes(id)));
  const row = "flex min-h-8 items-center justify-between gap-4";
  return (
    <dialog
      data-exit
      ref={dialog}
      tabIndex={-1}
      aria-labelledby="dub-title"
      onCancel={(e) => {
        e.preventDefault();
        closeDub();
      }}
      onKeyDown={(e) => {
        // The editor's keys (Space plays, Delete removes) wait until it is answered.
        e.stopPropagation();
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto max-h-[calc(100vh-48px)] w-[440px] flex-col rounded-[20px] p-6 text-fg open:flex outline-none backdrop:bg-black/45"
    >
      <h2 id="dub-title" className="shrink-0 text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
        Dub this video
      </h2>
      <div className="-mx-6 min-h-0 overflow-y-auto px-6 text-[13px] text-fg/85">
        <p className="mt-2">
          The same video speaks another language, on a timeline of its own. This one stays as it is{musicStays ? ", and so does the music." : "."}
        </p>
        {plan && account && (
          <>
            <div className="mt-4 flex flex-col gap-2">
              <div className={row}>
                <span className="text-muted">From</span>
                <span className="text-fg">{plan.from ? languageName(plan.from) : "Found by ElevenLabs"}</span>
              </div>
              <label className={row}>
                <span className="text-muted">Into</span>
                <span className="w-[190px]">
                  <Select value={to} onChange={(e) => dubInto(e.target.value)} data-dub-language>
                    {plan.languages
                      .filter(([code]) => code !== plan.from)
                      .map(([code, label]) => (
                        <option key={code} value={code}>
                          {label}
                        </option>
                      ))}
                  </Select>
                </span>
              </label>
              <div className={row}>
                <span className="text-muted">Voice</span>
                <span className="w-[190px]">
                  <Segmented
                    label="Voice"
                    value={sameVoice ? "same" : "other"}
                    onChange={(id) => useDub.setState({ sameVoice: id === "same" })}
                    options={[
                      { id: "same", label: "The same", title: "ElevenLabs copies the voice of everyone who speaks" },
                      { id: "other", label: "Another", title: "A voice from ElevenLabs reads instead" },
                    ]}
                  />
                </span>
              </div>
              {plan.unknown.map(([id, name]) => (
                <Checkbox key={id} label={`Somebody speaks in ${name}, so dub it too`} checked={also.includes(id)} onChange={(speaks) => speaksIn(id, speaks)} />
              ))}
            </div>
            <div className={`${row} mt-3 border-t border-white/[.07] pt-3`} data-dub-price>
              <span className="tabular text-muted">{formatDuration(plan.durationUs)} of video</span>
              <span className="tabular font-semibold text-fg">{about(plan.price)}</span>
            </div>
            <p className="mt-2 text-[12px] leading-[18px] text-muted">
              The speech{sameVoice ? ", and with it the voice to copy," : ""} is sent to ElevenLabs, which charges your account. The picture stays here. Dub only voices you may use, and leave the speech uncut until the dub is done.
            </p>
          </>
        )}
        {account === null && (
          <div className="mt-4">
            <p className="mb-2 text-[12px] leading-[18px] text-muted">Dubbing runs on your ElevenLabs account. Paste its API key first.</p>
            <ElevenLabsKey onConnected={() => void openDub()} />
          </div>
        )}
        {error && (
          <p role="alert" className="mt-3 flex items-start gap-1.5 text-[12px] leading-[18px] text-fg">
            <AlertTriangle size={14} className="mt-0.5 shrink-0 text-warn" />
            <span className="min-w-0 select-text">{error}</span>
          </p>
        )}
      </div>
      <div className="mt-6 flex shrink-0 justify-end gap-2">
        <Button pill onClick={closeDub}>
          Cancel
        </Button>
        <Button pill variant="primary" disabled={!ready} disabledReason={account === null ? "Connect ElevenLabs first" : silent ? "Check the file somebody speaks in first" : "Checking what there is to dub…"} onClick={() => void startDub()} data-dub-start>
          Dub into {name || "another language"}
        </Button>
      </div>
    </dialog>
  );
}
