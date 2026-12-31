import { useEffect, useRef } from "react";
import { ArrowLeft, Square, X } from "lucide-react";
import { useEditor } from "../../lib/store";
import { videoEndReason } from "../../lib/soundPlace";
import { formatDuration, formatTime } from "../../lib/time";
import {
  cancelCountdown,
  closeVoiceover,
  setVoiceoverMode,
  startCountdown,
  stopVoiceover,
  useMicLevel,
  useVoiceover,
  voiceoverKeys,
} from "../../lib/voiceover";
import { leaveOwnVoice, useOwnVoice } from "../../lib/ownVoice";
import { useToastsAbove } from "../Toasts";
import { Button, IconButton, LockReason, Segmented, useLockReason } from "../ui";
import { Microphone } from "./Microphone";
import { OwnVoice } from "./OwnVoice";
import { ReadAloud } from "./ReadAloud";
import { ScriptField } from "./ScriptField";

/** How long the take is, as its clip on the timeline says it. */
function TakeLength() {
  const length = useMicLevel((s) => formatDuration(s.level?.recordedUs ?? 0));
  return <span className="tabular text-[13px] text-muted">{length}</span>;
}

/**
 * The script as the creator reads it while recording: larger, not editable, scrolled with the wheel or the arrow
 * keys, which have the keyboard from the start.
 */
function ReadingView() {
  const script = useEditor((s) => s.snap?.project.script ?? "");
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => ref.current?.focus({ preventScroll: true }), []);
  return (
    <div
      ref={ref}
      tabIndex={0}
      data-voiceover-reading
      aria-label="Script"
      className="scroll-shown mt-4 min-h-0 flex-1 overflow-y-auto rounded-lg text-[19px] leading-[30px] whitespace-pre-wrap text-fg outline-none focus-visible:outline-2 focus-visible:outline-accent"
    >
      {script || <span className="text-muted">No script. Say what you like while the video plays.</span>}
    </div>
  );
}

const MODES = [
  { id: "record" as const, label: "Record", title: "Say it yourself into the microphone" },
  { id: "read" as const, label: "Read aloud", title: "A voice on this computer reads your text" },
];

/** The voiceover in the library's place: the creator records their own voice, or a voice reads their text, also one made of their own. */
export function VoiceoverPanel() {
  const { phase, mode } = useVoiceover();
  const own = mode === "own";
  const sampling = useOwnVoice((s) => s.recording) && own;
  const recording = phase === "recording" || phase === "stopping" || sampling;
  const counting = phase === "countdown";
  const close = () => void closeVoiceover();
  return (
    <div
      className="flex min-h-0 flex-1 flex-col px-3.5"
      data-voiceover={mode}
      onKeyDown={(e) => {
        if (e.key === "Escape" && phase === "ready" && !sampling) {
          e.stopPropagation();
          if (own) leaveOwnVoice();
          else close();
        }
      }}
    >
      <div className="flex h-12 shrink-0 items-center gap-2">
        {recording ? (
          <>
            <span aria-hidden className="h-2 w-2 shrink-0 animate-pulse rounded-full bg-danger motion-reduce:animate-none" />
            <h2 className="text-[13px] font-semibold text-fg">Recording</h2>
            <TakeLength />
          </>
        ) : (
          <>
            {own && (
              <LockReason.Provider value={null}>
                <IconButton round label="Back to Read aloud" onClick={leaveOwnVoice} data-own-voice-back>
                  <ArrowLeft size={16} />
                </IconButton>
              </LockReason.Provider>
            )}
            <h2 className="text-[13px] font-semibold text-fg">{own ? "Your own voice" : "Voiceover"}</h2>
            <div className="flex-1" />
            <LockReason.Provider value={null}>
              <IconButton round label="Close voiceover" disabled={counting} onClick={close}>
                <X size={16} />
              </IconButton>
            </LockReason.Provider>
          </>
        )}
      </div>
      {!recording && !counting && !own && (
        <LockReason.Provider value={null}>
          <div className="mb-3 shrink-0">
            <Segmented label="Whose voice" options={MODES} value={mode} onChange={(id) => void setVoiceoverMode(id)} />
          </div>
        </LockReason.Provider>
      )}
      {own ? <OwnVoice /> : mode === "read" ? <ReadAloud /> : <Recorder />}
    </div>
  );
}

/**
 * Recording: the microphone and its meter, the script, and Record, which counts down
 * 3, 2, 1 and records from the playhead while the video plays without its sound. Stop puts the take on the
 * timeline where it started, as one undo step.
 */
function Recorder() {
  const { phase, microphone, startUs, unsaved } = useVoiceover();
  const playhead = useEditor((s) => s.timeUs);
  const atVideoEnd = useEditor((s) => videoEndReason(s.snap?.project, s.timeUs));
  const lock = useLockReason();
  const recording = phase === "recording" || phase === "stopping";
  const counting = phase === "countdown";

  useEffect(() => {
    if (phase !== "countdown" && phase !== "recording") return;
    window.addEventListener("keydown", voiceoverKeys, true);
    return () => window.removeEventListener("keydown", voiceoverKeys, true);
  }, [phase]);

  // Toasts move above Record, Stop or Add while the voiceover shows, so an Undo toast never covers them.
  const footer = useRef<HTMLDivElement>(null);
  useToastsAbove(footer);

  const recordReason =
    lock ??
    (phase === "opening"
      ? "Opening the microphone…"
      : !microphone
        ? "Nuzky could not open the microphone"
        : unsaved
          ? "Add or discard the last voiceover first"
          : atVideoEnd);
  return (
    <>
      <div className={`-mx-3.5 -mt-1 flex min-h-0 flex-1 flex-col -mb-0.5 px-3.5 pt-1 pb-0.5 ${recording || counting ? "" : "scroll-shown [@media(max-height:820px)]:overflow-y-auto [@media(max-height:820px)]:[&_textarea]:min-h-[88px]"}`}>
        <Microphone reading={recording || counting} />

        {recording || counting ? <ReadingView /> : <ScriptField disabled={lock} />}
      </div>

      <div ref={footer} className="shrink-0 pt-3 pb-3.5">
        {unsaved && !recording ? (
          <>
            <p className="mb-2 text-[12px] leading-4 text-muted">
              {lock ? "Your take is not on the timeline yet. Add it once the AI is done editing." : "Your take is not on the timeline yet."}
            </p>
            <LockReason.Provider value={null}>
              <div className="flex gap-2">
                <Button variant="primary" pill className="h-9 flex-1" disabled={!!lock} disabledReason={lock ?? undefined} onClick={() => void stopVoiceover(true)}>
                  Add to timeline
                </Button>
                <Button variant="ghost" pill className="h-9 px-3" onClick={() => void stopVoiceover(false)}>
                  Discard
                </Button>
              </div>
            </LockReason.Provider>
          </>
        ) : recording ? (
          <LockReason.Provider value={null}>
            <div className="flex gap-2">
              <Button variant="primary" pill className="h-9 flex-1 gap-2" disabled={phase === "stopping"} disabledReason="Adding the voiceover…" onClick={() => void stopVoiceover(true)}>
                <Square size={12} fill="currentColor" />
                Stop
                <kbd aria-hidden className="rounded-[5px] px-[5px] py-0.5 font-sans text-[11px] leading-[13px] font-medium text-white/85 shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)]">
                  Space
                </kbd>
              </Button>
              <Button variant="ghost" pill className="h-9 px-3" disabled={phase === "stopping"} onClick={() => void stopVoiceover(false)}>
                Discard
              </Button>
            </div>
          </LockReason.Provider>
        ) : (
          <>
            <p className="mb-2 text-[12px] leading-4 text-muted">
              Starts at <span className="tabular">{formatTime(counting ? startUs : playhead)}</span>. The video plays without sound while you record.
            </p>
            {counting ? (
              <LockReason.Provider value={null}>
                <Button pill className="h-9 w-full" onClick={cancelCountdown}>
                  Cancel
                </Button>
              </LockReason.Provider>
            ) : (
              <Button variant="primary" pill className="h-9 w-full gap-2" disabled={!!recordReason} disabledReason={recordReason ?? undefined} onClick={startCountdown} data-record-voiceover>
                <span aria-hidden className="h-2.5 w-2.5 rounded-full bg-danger shadow-[0_0_0_1.5px_rgb(255_255_255/.9)]" />
                Record
              </Button>
            )}
          </>
        )}
      </div>
    </>
  );
}

/** 3, 2, 1 over the preview's frame before the take starts. */
export function VoiceoverCountdown() {
  const counting = useVoiceover((s) => s.phase === "countdown");
  const count = useVoiceover((s) => s.count);
  if (!counting) return null;
  return (
    <div data-voiceover-countdown role="status" aria-live="assertive" className="pointer-events-none absolute inset-0 z-20 flex flex-col items-center justify-center gap-3.5 bg-black/35">
      <div className="tabular flex h-[140px] w-[140px] items-center justify-center rounded-full bg-black/60 text-[76px] font-semibold text-fg">{count}</div>
      <p className="rounded-lg bg-black/60 px-2.5 py-1 text-[12px] text-fg">
        Recording in {count} s ·{" "}
        <kbd className="rounded-[5px] px-[5px] py-0.5 font-sans text-[11px] leading-[13px] font-medium text-fg/85 shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)]">Esc</kbd> cancels
      </p>
    </div>
  );
}
