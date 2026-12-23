import { Mic, TriangleAlert } from "lucide-react";
import { MIC_ADVICE } from "../../lib/soundPlace";
import { MAC } from "../../lib/system";
import type { MicWarning } from "../../lib/types";
import { reopenVoiceover, useMicLevel, useVoiceover } from "../../lib/voiceover";
import { Button, LockReason } from "../ui";

/** The whole advice. While the creator reads it is the tooltip of a line of fixed height, so the script never moves. */
const WARNINGS: Record<MicWarning, string> = {
  loud: "Too loud, your voice may distort. Move back from the microphone or turn its input level down.",
  quiet: "Too quiet. Move closer to the microphone or turn its input level up.",
  silent: MAC
    ? "Nuzky hears nothing. Check that the microphone is on and that Nuzky may use it in System Settings › Privacy & Security › Microphone."
    : "Nuzky hears nothing. Check that the microphone is on and that Nuzky may use it in the system's privacy settings.",
};

/** The meter spans -60 to 0 dBFS; the mark at -12 dBFS is where a voice's loudest moments should land. */
const share = (db: number) => Math.max(0, Math.min(1, (db + 60) / 60));
const MARK = share(-12);

/** The microphone's level, drawn on its own as it changes 20 times a second. */
function Meter({ reading }: { reading: boolean }) {
  const level = useMicLevel((s) => s.level);
  const loud = level?.warning === "loud";
  const low = level?.warning === "quiet" || level?.warning === "silent";
  return (
    <>
      <div
        role="meter"
        aria-label="Microphone level"
        aria-valuemin={-60}
        aria-valuemax={0}
        aria-valuenow={Math.round(level?.peakDb ?? -60)}
        aria-valuetext={level ? `${Math.round(level.peakDb)} dB` : "No sound yet"}
        title="Your voice's loudest moments should reach about the mark"
        className="relative mt-2 h-1.5 overflow-hidden rounded-full bg-white/[.08]"
      >
        <div
          data-meter-fill
          className={`absolute inset-y-0 left-0 rounded-full transition-[width] duration-75 ease-out ${loud ? "bg-danger" : low ? "bg-warn" : "bg-ok"}`}
          style={{ width: `${share(level?.peakDb ?? -60) * 100}%` }}
        />
        <div aria-hidden className="absolute -inset-y-px w-px bg-white/35" style={{ left: `${MARK * 100}%` }} />
      </div>
      {reading ? (
        <p data-mic-warning={level?.warning ?? undefined} role="status" title={level?.warning ? WARNINGS[level.warning] : undefined} className="mt-2 flex h-4 items-center gap-1.5 text-[12px] leading-4 text-fg">
          {level?.warning && (
            <>
              <TriangleAlert size={14} className={`shrink-0 ${loud ? "text-danger" : "text-warn"}`} />
              <span className="truncate">{MIC_ADVICE[level.warning]}</span>
            </>
          )}
        </p>
      ) : (
        level?.warning && (
          <p data-mic-warning={level.warning} role="status" className="mt-2 flex items-start gap-1.5 text-[12px] leading-4 text-fg">
            <TriangleAlert size={14} className={`mt-px shrink-0 ${loud ? "text-danger" : "text-warn"}`} />
            <span>{WARNINGS[level.warning]}</span>
          </p>
        )
      )}
    </>
  );
}

/** The microphone listened to with its meter, or why it did not open, with Try again. */
export function Microphone({ reading }: { reading: boolean }) {
  const { phase, microphone, error, asking } = useVoiceover();
  return (
    <>
      <div className="flex items-start gap-1.5 text-[12px] leading-4 text-muted">
        <Mic size={14} className="mt-px shrink-0" />
        <span className={asking ? "" : "truncate"} data-microphone>
          {microphone ?? (asking ? "Allow Nuzky to use the microphone in the window macOS shows" : phase === "opening" ? "Opening the microphone…" : "No microphone")}
        </span>
      </div>
      {error ? (
        <div className="mt-2 flex flex-col items-start gap-2">
          <p role="alert" data-mic-error className="flex items-start gap-1.5 text-[12px] leading-4 text-fg">
            <TriangleAlert size={14} className="mt-px shrink-0 text-danger" />
            <span>{error}</span>
          </p>
          <LockReason.Provider value={null}>
            <Button
              variant="plain"
              className="h-7 px-3 text-[12px]"
              onClick={() => void reopenVoiceover()}
            >
              Try again
            </Button>
          </LockReason.Provider>
        </div>
      ) : (
        <Meter reading={reading} />
      )}
    </>
  );
}
