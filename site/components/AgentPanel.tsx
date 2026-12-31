import { ArrowUp, Check, ChevronDown, ChevronRight, CircleCheck, Clapperboard, Film, GripVertical, Image as ImageIcon, LoaderCircle, LocateFixed, MessagesSquare, Plus, Square, SquarePen, Undo2, Users, X } from "lucide-react";
import { OpenAILogo } from "./Logos";

export type Exchange = {
  ask: string;
  /** The chips that went with the message. */
  context?: string;
  reply: string;
  /** Each tool call as the app titles it, with what it shows beside it: how many times, or which file. */
  steps: [string, string?][];
  /** The run the agent opened: its name, which the top bar shows while it edits and the card after, and what changed,
      as the app sums it up from the project before and after. */
  run?: { title: string; changes: string[]; recap?: boolean };
  /** An export runs after its run has ended, so it gets no card, and the agent says where the file is. */
  outro?: string;
};

export const exchanges: Exchange[] = [
  {
    ask: "Cut the ums and long pauses, then add captions in the Spotlight style.",
    reply: "On it. I'll transcribe first, then cut.",
    steps: [["Transcribing"], ["Finding filler words"], ["Cutting by the transcript"], ["Adding captions"]],
    run: {
      title: "Cut the ums",
      changes: ["Shortened the video from 31.2 s to 24.6 s", "Cut out 20 passages, 6.6 s in total", "Added 9 captions"],
      recap: true,
    },
  },
  {
    ask: "The intro drags. Start on the first thing I say.",
    context: "IMG_2041.MOV · Playhead 00:00.00",
    reply: "Trimming the quiet start of the first clip.",
    steps: [["Read the transcript"], ["Editing", "1 change"]],
    run: { title: "Tighten the start", changes: ["Shortened the video from 24.6 s to 22.2 s", "Cut out 1 passage, 2.4 s in total"], recap: true },
  },
  {
    ask: "Put Sunrise under the whole video, quietly.",
    reply: "Adding it under everything at −18 dB, with a fade at the end.",
    steps: [["Importing media", "Sunrise.m4a"], ["Editing", "3 changes"]],
    run: { title: "Add music", changes: ["Added Sunrise.m4a on an audio track"] },
  },
  {
    ask: "The caption at 0:07 should say “ridge”, not “bridge”.",
    context: "Playhead 00:07.20",
    reply: "Fixing the word in the transcript.",
    steps: [["Read the transcript"], ["Correcting words"]],
    run: { title: "Fix a caption", changes: ["Corrected 1 word"] },
  },
  {
    ask: "Looks good. Export it for Reels.",
    reply: "Exporting 1080 × 1920 at 30 fps.",
    steps: [["Exporting", "morning-run.mp4"]],
    outro: "Done. It's in Movies as morning-run.mp4, 22 s and 9.8 MB.",
  },
];

/** Stages of one exchange: 0 asked, 1 replied, 2 + k running step k, `doneStage` finished. */
export const doneStage = (x: Exchange) => 2 + x.steps.length;

const appear = "animate-[fade-up_240ms_ease-out]";
const pill = "flex w-fit shrink-0 items-center rounded-full text-[12px]";
const cardPill = `${pill} h-6 bg-white/[0.07] px-[9px] font-medium`;

/** `past`: an earlier exchange, so its steps are folded and later runs keep its Undo off, as in the app. */
export function Run({ x, stage, past = false }: { x: Exchange; stage: number; past?: boolean }) {
  const running = stage - 2;
  const done = stage >= doneStage(x);
  return (
    <>
      <div className={`flex shrink-0 flex-col items-end gap-[5px] ${appear}`}>
        <p className="max-w-[88%] rounded-[14px] rounded-br-[4px] bg-raised px-3 py-[9px] text-[13px] leading-[20px]">{x.ask}</p>
        {x.context && <span className="text-[11px] font-medium tabular-nums text-[#8e8e96]">{x.context}</span>}
      </div>
      {stage >= 1 && <p className={`shrink-0 text-[13px] leading-[20px] text-fg/[0.94] ${appear}`}>{x.reply}</p>}
      {stage >= 2 &&
        (past || (done && x.outro) ? (
          <span className="-ml-1 flex shrink-0 items-center gap-1 px-1 py-0.5 text-[12px] text-[#8e8e96]">
            <ChevronRight className="size-3.5" />
            {x.steps.length === 1 ? "1 step" : `${x.steps.length} steps`}
          </span>
        ) : (
          <div className={`shrink-0 border-y border-white/[0.06] py-1.5 ${appear}`}>
            {x.steps.slice(0, running + 1).map(([t, d], j) => (
              <div key={t} className={`flex h-[26px] items-center gap-2 text-[12px] ${appear}`}>
                {j < running ? <Check className="size-3.5 text-ok" /> : <LoaderCircle className="size-3.5 animate-[spin_1.6s_linear_infinite] text-accent" />}
                <span className={`flex-1 ${j < running ? "text-[#d4d4da]" : "font-medium"}`}>{t}</span>
                {d && <span className="tabular-nums text-[#8e8e96]">{d}</span>}
              </div>
            ))}
          </div>
        ))}
      {done && x.outro && <p className={`shrink-0 text-[13px] leading-[20px] text-fg/[0.94] ${appear}`}>{x.outro}</p>}
      {done && x.run && (
        <div className={`flex shrink-0 flex-col gap-2 rounded-[10px] border border-white/[0.04] bg-white/[0.04] p-3 ${appear}`}>
          <div className="flex items-center gap-2">
            <CircleCheck className="size-[15px] shrink-0 text-ok" />
            <span className="flex-1 truncate text-[13px] font-semibold">{x.run.title}</span>
            <span className={`${cardPill} gap-[5px] ${past ? "opacity-40" : ""}`}>
              <Undo2 className="size-3 text-[#d4d4da]" />
              Undo
            </span>
          </div>
          <div className="flex flex-col gap-1">
            {x.run.changes.map((text) => (
              <span key={text} className="py-0.5 pl-[23px] text-[12px] leading-[15px] text-[#d4d4da]">
                {text}
              </span>
            ))}
          </div>
          {x.run.recap && (
            <span className={`ml-[23px] mt-0.5 gap-1.5 ${cardPill}`}>
              <Clapperboard className="size-[13px] text-[#d4d4da]" />
              Export recap…
            </span>
          )}
        </div>
      )}
    </>
  );
}

function Chip({ i: I, children }: { i: typeof Film; children: React.ReactNode }) {
  return (
    <span className="flex h-[22px] items-center gap-[5px] rounded-md bg-white/[0.08] px-[7px] text-[12px] font-medium tabular-nums text-[#d4d4da]">
      <I className="size-[11px] text-muted" />
      {children}
      <X className="size-[11px] text-[#8e8e96]" />
    </span>
  );
}

// The app's AI panel (src/components/ai/AiPanel.tsx), signed in with ChatGPT.
export function AgentPanel({
  className = "",
  draft = "",
  working,
  children,
}: {
  className?: string;
  /** Text being typed into the composer. */
  draft?: string;
  /** While the agent works, how long it has been at it: "0:03". */
  working?: string;
  children: React.ReactNode;
}) {
  return (
    <div className={`flex flex-col overflow-hidden rounded-[20px] bg-panel text-left ring-1 ring-inset ring-white/[0.07] ${className}`}>
      <div className="flex h-12 shrink-0 items-center gap-2 border-b border-white/[0.07] pl-2 pr-3.5">
        <GripVertical className="size-[15px] text-subtle" />
        <span className="flex flex-1 items-center gap-[7px] text-[13px] font-semibold">
          <span className="flex size-[18px] items-center justify-center rounded-[5px] bg-white/10">
            <OpenAILogo className="size-3" />
          </span>
          ChatGPT <ChevronDown className="size-[13px] text-[#8e8e96]" />
        </span>
        <span className="flex gap-3.5 text-muted">
          <MessagesSquare className="size-[15px]" />
          <SquarePen className="size-[15px]" />
          <X className="size-[15px]" />
        </span>
      </div>
      {/* New messages land at the bottom and push the older ones up and out under a soft fade. */}
      <div className="flex min-h-0 flex-1 flex-col justify-end gap-3.5 overflow-hidden px-4 pb-2 pt-4 [mask-image:linear-gradient(to_bottom,transparent,black_64px)]">{children}</div>
      <div className="px-3 pb-3 pt-1">
        <p className="mb-1.5 flex items-center gap-1.5 px-1 text-[12px] text-muted">
          <OpenAILogo className="size-3" />
          Using ChatGPT plan <span aria-hidden>·</span> <span className="text-accent">Manage usage</span>
        </p>
        <div className="flex flex-col gap-2.5 rounded-xl border border-white/[0.08] bg-white/[0.055] pb-2 pl-3 pr-2.5 pt-2.5">
          <div className="flex flex-wrap gap-1.5">
            <Chip i={Film}>IMG_2041.MOV</Chip>
            <Chip i={LocateFixed}>00:00.00</Chip>
          </div>
          <span className="min-h-[19px] text-[13px] leading-[19px]">
            {draft ? (
              <>
                {draft}
                <span className="ml-px inline-block h-[15px] w-px translate-y-[3px] bg-fg" />
              </>
            ) : (
              <span className="text-[#7c7c84]">{working ? "Tell ChatGPT more while it works…" : "Ask for another change…"}</span>
            )}
          </span>
          <div className="flex h-7 items-center gap-3 pl-1 text-muted">
            <Plus className="size-[15px]" />
            <ImageIcon className="size-[15px]" />
            {working ? (
              <>
                <span className="ml-auto flex items-center gap-1.5 text-[12px] font-medium tabular-nums text-[#8e8e96]">
                  <LoaderCircle className="size-[13px] animate-[spin_1.6s_linear_infinite]" />
                  Working · {working}
                </span>
                <span className={`${pill} h-7 gap-1.5 bg-white/[0.09] px-[11px] font-semibold text-fg`}>
                  <Square className="size-2.5" strokeWidth={2.5} />
                  Stop
                </span>
              </>
            ) : (
              <>
                {/* The model the account lists first, at the effort picked in the menu, and how many agents share the work. */}
                <span className="-ml-1 flex h-7 items-center gap-1.5 text-[12px] text-[#d4d4da]">
                  GPT 6.1 Sol <span className="text-subtle">·</span> High
                  <ChevronDown className="size-[13px] text-[#8e8e96]" />
                </span>
                <span className="flex items-center gap-1 text-[12px] text-fg/85">
                  <Users className="size-3.5" />1
                </span>
                <span className={`ml-auto flex size-7 shrink-0 items-center justify-center rounded-full transition-colors ${draft ? "bg-accent-strong text-white" : "bg-white/[0.08] text-[#8e8e96]"}`}>
                  <ArrowUp className="size-[15px]" />
                </span>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
