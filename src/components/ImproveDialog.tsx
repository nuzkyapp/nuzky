import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { REPORT_EXAMPLE, answerTelemetry, useTelemetry } from "../lib/telemetry";
import { Button, Checkbox, trapTab } from "./ui";

const CHOICES = [
  {
    label: "Problems and usage",
    detail: "Crashes, errors and the features you use.",
    exact: "Crashes, errors, which features you use and how fast Nuzky runs. Never your videos, sound, captions or file names.",
  },
  {
    label: "AI conversations",
    detail: "What you write to the AI and what it answers.",
    exact:
      "What you write in the AI panel, what the AI answers, the tools it calls with their inputs and why an answer failed. These can quote what is said in your videos, caption and thumbnail text and web addresses.",
  },
] as const;

/**
 * The question after the update: what Nuzky may send its author, both unticked. Share
 * keeps what is ticked; Don't share, Esc and a click beside it keep both off, and it does not ask again by itself.
 */
export function ImproveDialog() {
  const open = useTelemetry((s) => s.open);
  const [ticked, setTicked] = useState<Record<string, boolean>>({});
  const [exact, setExact] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    if (!open) return void (d.open && d.close());
    if (d.open) return;
    d.showModal();
    // It opens unasked, so the dialog takes focus rather than a choice: a key typed meanwhile ticks nothing.
    d.focus();
  }, [open]);
  const dontShare = () => void answerTelemetry(null);
  const problems = !!ticked[CHOICES[0].label];
  const conversations = !!ticked[CHOICES[1].label];

  return (
    <dialog
      data-exit
      data-improve
      ref={dialog}
      tabIndex={-1}
      aria-labelledby="improve-title"
      aria-describedby="improve-text"
      onCancel={(e) => {
        e.preventDefault();
        dontShare();
      }}
      onPointerDown={(e) => {
        // A press on the backdrop lands on the dialog itself, outside its box.
        const b = e.currentTarget.getBoundingClientRect();
        if (e.target === e.currentTarget && (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom)) dontShare();
      }}
      onKeyDown={(e) => {
        // The editor's keys wait until it is answered; F8 still reaches the toasts.
        if (e.key !== "F8") e.stopPropagation();
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto max-h-[calc(100vh-48px)] w-[480px] overflow-hidden rounded-[20px] p-0 text-fg outline-none backdrop:bg-black/45 open:flex open:flex-col"
    >
      {open && (
        <>
          <div className="min-h-0 overflow-y-auto px-6 pt-6 pb-2">
            <h2 id="improve-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
              Can you help me make Nuzky better?
            </h2>
            <div id="improve-text" className="mt-2 flex flex-col gap-2 text-[13px]">
              <p className="text-fg/85">
                I build it alone and can only test it on my own computer.
              </p>
              <p className="text-[12px] text-muted">Tomáš Mach, author of Nuzky</p>
            </div>
            <div role="group" aria-label="What Nuzky may send" className="mt-4 flex flex-col rounded-xl bg-white/[.055] shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)]">
              {CHOICES.map((c, i) => (
                <div key={c.label} className="flex border-t border-white/[.06] px-3.5 py-3 first:border-t-0">
                  <Checkbox label={c.label} checked={!!ticked[c.label]} onChange={(on) => setTicked({ ...ticked, [c.label]: on })} describedBy={`improve-choice-${i}`}>
                    <span className="flex flex-col gap-0.5">
                      <span className="text-[13px] font-medium">{c.label}</span>
                      <span id={`improve-choice-${i}`} className="text-[12px] text-muted">
                        {c.detail}
                      </span>
                    </span>
                  </Checkbox>
                </div>
              ))}
            </div>
            <button
              type="button"
              aria-expanded={exact}
              onClick={() => setExact(!exact)}
              className="-mx-2 mt-2 flex h-8 items-center gap-1.5 rounded-md px-2 text-[13px] font-semibold transition-colors duration-[120ms] ease-out hover:bg-white/[.05]"
            >
              {exact ? <ChevronDown size={14} className="text-muted" /> : <ChevronRight size={14} className="text-muted" />}
              See exactly what is sent
            </button>
            {exact && (
              <div className="mt-1 flex flex-col gap-2 text-[12px] text-muted">
                {CHOICES.map((c) => (
                  <p key={c.label}>
                    <span className="font-medium text-fg">{c.label}: </span>
                    {c.exact}
                  </p>
                ))}
                <p>Never tied to your name, email or account. Settings › Privacy shows what was sent and turns it off.</p>
                <p>A problem report looks like this:</p>
                <pre className="whitespace-pre-wrap break-words rounded-[10px] bg-black/25 px-3 py-2.5 font-mono text-[11px] leading-[17px] text-fg/80 shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)]">
                  {REPORT_EXAMPLE.join("\n")}
                </pre>
              </div>
            )}
          </div>
          <div className="flex shrink-0 justify-end gap-2 px-6 pt-4 pb-6">
            <Button pill onClick={dontShare}>
              Don't share
            </Button>
            <Button
              pill
              variant="primary"
              disabled={!problems && !conversations}
              disabledReason="Tick what Nuzky may send first"
              onClick={() => void answerTelemetry({ problems, conversations })}
            >
              Share
            </Button>
          </div>
        </>
      )}
    </dialog>
  );
}
