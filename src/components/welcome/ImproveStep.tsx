import { useState } from "react";
import { AlertCircle, ChevronRight, X } from "lucide-react";
import { REPORT_EXAMPLE, keepTelemetry, useTelemetry } from "../../lib/telemetry";
import { Big, BigSwitch, Question } from "./parts";
import type { StepProps } from "./Welcome";

/** The report as it would arrive, word for word. */
function Report({ close }: { close?: () => void }) {
  const [title, ...lines] = REPORT_EXAMPLE;
  return (
    <div data-in data-report className="relative flex flex-col gap-3 rounded-[4px] bg-white px-5 py-[18px] text-[#060607]">
      <p className="text-[13px] leading-4 text-[#5c5c63]">All I would get after a failed export:</p>
      <p className="font-mono text-[20px] leading-6 font-bold tracking-[-.4px]">{title}</p>
      <div className="font-mono text-[12px] leading-[1.6] font-medium break-words">
        {lines.map((line) => (
          <p key={line}>{line}</p>
        ))}
      </div>
      {close && (
        <button type="button" aria-label="Close the report" onClick={close} className="absolute top-3 right-3 flex size-7 items-center justify-center rounded-full text-[#5c5c63] hover:bg-black/[.07]">
          <X size={16} />
        </button>
      )}
    </div>
  );
}

/** What Nuzky may send, with the same example and the same two choices as the question in ImproveDialog. The switches show what is allowed now; the main button says what they say. */
export function ImproveStep({ l, next, choose }: StepProps) {
  const status = useTelemetry((s) => s.status);
  const error = useTelemetry((s) => s.error);
  const [problems, setProblems] = useState(!!status?.problems);
  const [conversations, setConversations] = useState(!!status?.conversations);
  const [report, setReport] = useState(false);
  const [saving, setSaving] = useState(false);
  const flip = (which: "problems" | "conversations", on: boolean) => {
    const now = { problems, conversations, [which]: on };
    setProblems(now.problems);
    setConversations(now.conversations);
    choose(now);
  };
  const keep = async (choice: { problems: boolean; conversations: boolean }) => {
    const same = status?.asked && status.problems === choice.problems && status.conversations === choice.conversations;
    if (!same) {
      setSaving(true);
      const kept = await keepTelemetry(choice);
      setSaving(false);
      if (!kept) return;
    }
    choose(null);
    next();
  };
  const what = problems && conversations ? "both" : problems ? "problems" : conversations ? "conversations" : null;
  const showsReport = l.roomy || report;
  const choices = [
    { id: "problems" as const, name: "Problems and usage", on: problems, text: "Crashes, errors and which features you use. Never your videos, sound, captions or file names." },
    { id: "conversations" as const, name: "AI conversations", on: conversations, text: "What you write in the AI panel and what the AI answers." },
  ];
  return (
    <>
      {!(report && !l.roomy) && (
        <div className={`flex flex-col ${l.compact ? "gap-2" : "gap-2.5"}`}>
          <Question title={<>Can you help me make{l.compact ? <br /> : " "}Nuzky better?</>} compact={l.compact} width={420}>
            I build Nuzky alone in my free time and can only test it on my own videos and my own computer.
          </Question>
          <p data-in className="text-[15px] leading-[18px] text-muted">
            <span className="font-semibold text-fg">Tomáš Mach</span>, author of Nuzky
          </p>
        </div>
      )}
      {showsReport ? (
        <Report close={l.roomy ? undefined : () => setReport(false)} />
      ) : (
        <button type="button" data-in onClick={() => setReport(true)} className="flex h-11 shrink-0 items-center gap-3 rounded-[12px] bg-white/[.05] px-4 text-left hover:bg-white/[.08]">
          <span className="flex-1 text-[14px] font-semibold text-fg">See exactly what is sent</span>
          <ChevronRight size={16} className="text-muted" />
        </button>
      )}
      <div className={`flex flex-col ${l.compact ? "gap-4" : "gap-5"}`}>
        <div role="group" aria-label="What Nuzky may send" className={`flex flex-col ${l.compact ? "gap-3" : "gap-3.5"}`}>
          {choices.map(({ id, name, on, text }) => (
            <div key={id} data-in className="flex items-center gap-6">
              <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
                <span className="text-[14px] leading-[17px] font-semibold text-fg">{name}</span>
                <span id={`welcome-${id}`} className="text-[13px] leading-[1.4] text-muted">
                  {text}
                </span>
              </div>
              <BigSwitch label={name} checked={on} onChange={(v) => flip(id, v)} describedBy={`welcome-${id}`} />
            </div>
          ))}
        </div>
        {error ? (
          <p role="alert" className="flex items-start gap-1.5 text-[13px] leading-4 text-fg">
            <AlertCircle size={15} className="shrink-0 text-danger" />
            {error}
          </p>
        ) : (
          <p data-in className="text-[13px] leading-4 text-muted">
            Never tied to your name or account. Change it any time in Settings, Privacy.
          </p>
        )}
        <div data-in className="flex gap-2.5">
          <Big
            variant="primary"
            className="flex-1"
            disabled={!what || saving}
            disabledReason={saving ? "Saving your choice…" : "Turn on what Nuzky may send first"}
            onClick={() => void keep({ problems, conversations })}
          >
            {what ? `Share ${what}` : "Share"}
          </Big>
          <Big className="flex-1" disabled={saving} disabledReason="Saving your choice…" onClick={() => void keep({ problems: false, conversations: false })}>
            Don't share
          </Big>
        </div>
      </div>
    </>
  );
}
