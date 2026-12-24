import { useEffect, useRef } from "react";
import { Info, Square, TriangleAlert } from "lucide-react";
import { api } from "../../lib/api";
import { buttonsChanged, discardOwnVoice, downloadOwnVoice, makeOwnVoice, OWN_DOWNLOAD, ownVoiceKeys, recordOwnVoice, tooSoon, useOwnVoice } from "../../lib/ownVoice";
import { useEditor } from "../../lib/store";
import { useVoiceover } from "../../lib/voiceover";
import { formatBytes } from "../settings/parts";
import { useToastsAbove } from "../Toasts";
import { Button, LockReason } from "../ui";
import { Microphone } from "./Microphone";
import { Working } from "./ReadAloud";

/** The text to read, the sentence in which the person agrees first. While they read it is large, as a script is. */
function Text({ reading }: { reading: boolean }) {
  const text = useOwnVoice((s) => s.text);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (reading) ref.current?.focus({ preventScroll: true });
  }, [reading]);
  if (!text) return null;
  return (
    <div
      ref={ref}
      tabIndex={reading ? 0 : undefined}
      lang="en"
      aria-label="Text to read"
      data-own-voice-text
      data-voiceover-reading={reading || undefined}
      className={`rounded-lg text-fg outline-none focus-visible:outline-2 focus-visible:outline-accent ${reading ? "scroll-shown mt-4 min-h-0 flex-1 overflow-y-auto text-[19px] leading-[30px]" : "text-[15px] leading-[22px]"}`}
    >
      <p>{text.agrees}</p>
      <p className="mt-3">{text.reads}</p>
    </div>
  );
}

/**
 * A voice of the creator's own: they read a text into the microphone, which starts with a sentence in which they agree,
 * and Nuzky checks that they said it. It never touches the project, so it works while the AI edits too.
 */
export function OwnVoice() {
  const { setup, recording, starting, job, failed } = useOwnVoice();
  const { phase, microphone } = useVoiceover();
  const making = useEditor((s) => (job ? s.jobs[job] : undefined));
  const download = useEditor((s) => s.jobs[OWN_DOWNLOAD]);
  const downloading = download?.status === "running";
  const busy = starting || !!job;
  const missing = !!setup && setup.downloadMb > 0;
  const started = !!setup && missing && setup.modelMb > 0;

  useEffect(() => {
    if (!recording) return;
    window.addEventListener("keydown", ownVoiceKeys, true);
    return () => window.removeEventListener("keydown", ownVoiceKeys, true);
  }, [recording]);

  const footer = useRef<HTMLDivElement>(null);
  // The button pressed with the keyboard goes away with what it started; the focus goes on with the next one.
  const held = useRef(false);
  useEffect(() => {
    if (!recording && held.current && document.activeElement === document.body) footer.current?.querySelector<HTMLElement>("button")?.focus();
    buttonsChanged();
  }, [recording, busy, missing, downloading]);
  useToastsAbove(footer);

  const wait = phase === "opening" ? "Opening the microphone…" : !microphone ? "Nuzky could not open the microphone" : null;
  return (
    <LockReason.Provider value={null}>
      <div className="-mx-1 flex min-h-0 flex-1 flex-col px-1" data-own-voice>
        {recording ? (
          <>
            <Microphone reading />
            <Text reading />
          </>
        ) : (
          <div className="scroll-shown -mr-1 min-h-0 flex-1 overflow-y-auto pr-1">
            <p className="text-[13px] leading-[18px] text-fg">
              Read a short text in English, and Nuzky reads English aloud in a computer voice that sounds like you. The recording is not saved, and the voice stays on this computer.
            </p>
            {!missing && !busy && !setup?.notHere && (
              <div className="mt-4 shrink-0">
                <Microphone reading={false} />
              </div>
            )}
            <p className="mt-4 mb-2 text-[12px] leading-4 text-muted">
              {missing || busy || setup?.notHere ? "This is the text to read." : "Read this close to the microphone, in a quiet room."} The first sentence is your consent.
            </p>
            <Text reading={false} />
          </div>
        )}

        <div ref={footer} className="shrink-0 pt-3 pb-3.5" onClickCapture={(e) => {
            if (tooSoon()) return e.stopPropagation();
            held.current = !!footer.current?.contains(document.activeElement);
          }}>
          {failed && !recording && !busy && !downloading && (
            <p role="alert" data-own-voice-error className="mb-2 flex items-start gap-1.5 text-[12px] leading-4 text-fg">
              <TriangleAlert size={14} className="mt-px shrink-0 text-danger" />
              <span>{failed}</span>
            </p>
          )}
          {setup?.notHere ? (
            <p className="flex items-start gap-1.5 text-[12px] leading-4 text-fg" data-own-voice-not-here>
              <Info size={14} aria-hidden className="mt-px shrink-0 text-muted" />
              <span>{setup.notHere}</span>
            </p>
          ) : recording ? (
            <div className="flex gap-2">
              <Button variant="primary" pill className="h-9 flex-1 gap-2" onClick={() => void makeOwnVoice()} data-own-voice-stop>
                <Square size={12} fill="currentColor" />
                I read it all
                <kbd aria-hidden className="rounded-[5px] px-[5px] py-0.5 font-sans text-[11px] leading-[13px] font-medium text-white/85 shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)]">
                  Space
                </kbd>
              </Button>
              <Button variant="ghost" pill className="h-9 px-3" onClick={discardOwnVoice}>
                Discard
              </Button>
            </div>
          ) : busy ? (
            <Working phase={making?.phase ?? "Checking what you said"} note="It takes a minute or two. You can go on editing meanwhile." progress={making?.progress ?? 0} onStop={() => job && void api.cancelJob(job)} />
          ) : downloading ? (
            <Working phase={download.phase ?? "Downloading the voice model"} note="You can go on editing meanwhile." progress={download.progress} onStop={() => void api.cancelJob(OWN_DOWNLOAD)} />
          ) : missing ? (
            <>
              <p className="tabular mb-2 text-[12px] leading-4 text-muted">
                {started ? `${formatBytes((setup.sizeMb - setup.downloadMb) * 1e6)} of ${formatBytes(setup.sizeMb * 1e6)} is already here.` : "Making your voice needs a one-time download."} While it reads, it uses about {formatBytes(setup.memoryMb * 1e6)} of memory.
              </p>
              <Button variant="primary" pill className="tabular h-9 w-full" onClick={() => void downloadOwnVoice()} data-own-voice-download>
                {started ? "Continue download" : `Download ${formatBytes(setup.downloadMb * 1e6)}`}
              </Button>
            </>
          ) : (
            <Button variant="primary" pill className="h-9 w-full gap-2" disabled={!!wait} disabledReason={wait ?? undefined} onClick={() => void recordOwnVoice()} data-own-voice-record>
              <span aria-hidden className="h-2.5 w-2.5 rounded-full bg-danger shadow-[0_0_0_1.5px_rgb(255_255_255/.9)]" />
              Record
            </Button>
          )}
        </div>
      </div>
    </LockReason.Provider>
  );
}
