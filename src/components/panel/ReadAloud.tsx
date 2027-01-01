import { useEffect, useRef, useState } from "react";
import { Loader2, Play, Plus, Square, TriangleAlert } from "lucide-react";
import { api } from "../../lib/api";
import { about, useElevenLabs } from "../../lib/elevenlabs";
import { addBlocker, addSpeech, askForVoice, draft, listen, loadVoices, pickVoice, selectedSpeech, setCaptions, stopSpeech, useReadAloud, voiceDownload } from "../../lib/readAloud";
import { stopPreview, useSounds } from "../../lib/sounds";
import { useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import type { NoVoice, VoiceInfo } from "../../lib/types";
import { formatBytes } from "../settings/parts";
import { useToastsAbove } from "../Toasts";
import { Button, Checkbox, LockReason, ProgressBar, useLockReason } from "../ui";
import { SCRIPT, ScriptField } from "./ScriptField";
import { naturalNeeds } from "../VoiceTerms";
import { VoicePicker, type Listed } from "./VoicePicker";

/** Why the voice may not read the text, asked once the creator stops typing for a moment. */
function useNoVoice(text: string, voice: string | undefined) {
  const [refused, setRefused] = useState<(NoVoice & { voice: string }) | null>(null);
  useEffect(() => {
    if (!voice) return;
    let live = true;
    const wait = setTimeout(() => {
      api.noVoiceFor(text, voice).then(
        (no) => live && setRefused(no && { ...no, voice }),
        () => live && setRefused(null),
      );
    }, 250);
    return () => {
      live = false;
      clearTimeout(wait);
    };
  }, [text, voice]);
  return text.trim() && refused?.voice === voice ? refused : null;
}

/** How far the work is, with Stop, in the place of the buttons. */
export function Working({ phase, note, progress, onStop }: { phase: string; note?: string; progress: number; onStop: () => void }) {
  return (
    <LockReason.Provider value={null}>
      <div role="status" data-speech-job>
        <p className="mb-2 flex justify-between gap-2 text-[12px] leading-4 text-muted">
          <span className="truncate">{phase}…</span>
          <span className="tabular">{progress > 0 ? `${Math.round(progress * 100)}%` : ""}</span>
        </p>
        <ProgressBar value={progress} label={phase} />
        {note && <p className="mt-2 text-[12px] leading-4 text-muted">{note}</p>}
        <Button pill className="mt-3 h-9 w-full" onClick={onStop}>
          Stop
        </Button>
      </div>
    </LockReason.Provider>
  );
}

/** What an optional voice that is not on this computer needs: its size and Download, in the place of the buttons. */
function GetVoice({ voice }: { voice: VoiceInfo }) {
  const voices = useReadAloud((s) => s.voices);
  const job = useEditor((s) => voiceDownload(s.jobs, voices, voice));
  if (job) return <Working phase={voice.natural ? "Downloading the natural voices" : (job.phase ?? `Downloading the voice ${voice.name}`)} note="You can go on editing." progress={job.progress} onStop={() => void api.cancelJob(job.id)} />;
  const { started } = voice;
  const whole = formatBytes(voice.sizeMb * 1e6);
  return (
    <LockReason.Provider value={null}>
      <p className="tabular mb-2 text-[12px] leading-4 text-muted">
        {started ? `${formatBytes((voice.sizeMb - voice.downloadMb) * 1e6)} of ${whole} downloaded.` : `A one-time download of ${formatBytes(voice.downloadMb * 1e6)}.`} {voice.natural && naturalNeeds(voice)}
      </p>
      <Button variant="primary" pill className="h-9 w-full" onClick={() => askForVoice(voice)} data-get-voice>
        {started ? "Continue download" : voice.own ? "Download the voice model" : voice.natural ? "Download natural voices…" : `Download ${voice.name}…`}
      </Button>
    </LockReason.Provider>
  );
}

/** Whether captions say what the clip says and change with it, asked again after every edit. */
function useCaptioned(clipId: string | undefined) {
  const revision = useEditor((s) => s.snap?.revision);
  const [captioned, setCaptioned] = useState<string | null>(null);
  useEffect(() => {
    if (!clipId) return;
    let live = true;
    api.speechCaptioned(clipId).then(
      (yes) => live && setCaptioned(yes ? clipId : null),
      () => live && setCaptioned(null),
    );
    return () => {
      live = false;
    };
  }, [clipId, revision]);
  return !!clipId && captioned === clipId;
}

/**
 * A voice reads the creator's text on this computer: a new speech goes on the timeline at the playhead, and with a
 * speech selected there, its text and voice are changed and it is read again in its place.
 */
export function ReadAloud() {
  const { voices, unavailable, captions, job, failed, drafts, notDownloaded } = useReadAloud();
  const picked = useReadAloud((s) => s.voice);
  const project = useEditor((s) => s.snap?.project);
  const selection = useEditor((s) => s.selection);
  const playhead = useEditor((s) => s.timeUs);
  const account = useElevenLabs((s) => s.account);
  const running = useEditor((s) => (job ? s.jobs[job.id] : undefined));
  const playing = useSounds((s) => (s.preview?.id === "speech" ? s.preview : null));
  const lock = useLockReason();
  useEffect(() => void loadVoices(), []);

  const edited = selectedSpeech(project, selection);
  const change = edited ? (drafts[edited.clip.id] ?? edited.speech) : null;
  const text = change?.text ?? project?.script ?? "";
  const voiceId = change?.voice ?? picked;
  const voice = voices?.find((v) => v.id === voiceId);
  // The language whose voices were asked for under a text no picked voice speaks.
  const [listed, setListed] = useState<Listed | null>(null);
  const follows = useCaptioned(edited?.clip.id);
  const unspoken = useNoVoice(text, voice?.id);
  const wanted = !!voice?.optional && voice.downloadMb > 0 && !voice.notHere;
  const error = wanted ? notDownloaded[voice.model] : failed;
  const downloading = useEditor((s) => !!voiceDownload(s.jobs, voices, voice));
  const [shown, setShown] = useState("English");
  const pick = (id: string) => {
    setListed(null);
    if (edited) draft(edited.clip.id, edited.speech, { voice: id });
    else pickVoice(id);
  };

  useEffect(() => useReadAloud.setState({ failed: null }), [text, edited?.clip.id]);

  const footer = useRef<HTMLDivElement>(null);
  // The button pressed with the keyboard goes away when the work starts, and Stop when it ends; the focus goes on with them.
  const held = useRef(false);
  useEffect(() => {
    if (held.current && document.activeElement === document.body) footer.current?.querySelector<HTMLElement>("button")?.focus();
  }, [job, playing, wanted, downloading]);

  // As in recording, toasts stay above the buttons.
  useToastsAbove(footer, !unavailable && !!voices);

  if (unavailable)
    return (
      <p role="alert" className="flex items-start gap-1.5 text-[12px] leading-4 text-fg">
        <TriangleAlert size={14} className="mt-px shrink-0 text-danger" />
        <span>{unavailable}</span>
      </p>
    );
  if (!voices) return null;

  const noVoice = voice ? (voice.notHere ?? unspoken?.why ?? null) : "Pick a voice first";
  const thousand = account?.prices.speechThousandCharacters;
  const price = thousand && text.trim() ? about(([...text.trim()].length / 1000) * thousand) : null;
  const others = voices.filter((v) => unspoken?.instead.includes(v.id));
  const showVoices = (of: VoiceInfo) => setListed({ language: of.language, times: (listed?.times ?? 0) + 1 });
  const blocker = noVoice ?? addBlocker(project, playhead, text, edited ? !!drafts[edited.clip.id] || (captions && !follows) : null);
  const add = () => {
    if (!blocker && !lock && !job && !wanted) void addSpeech(edited && { id: edited.clip.id, text }, voiceId, captions && !follows);
  };
  return (
    <div
      className="flex min-h-0 flex-1 flex-col"
      onKeyDown={(e) => {
        if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey)) return;
        e.preventDefault();
        e.stopPropagation();
        add();
      }}
    >
      {/* The scrollbar lies in the panel's own margin, so nothing moves aside for it. */}
      <div className="scroll-shown -mx-3.5 flex min-h-0 flex-1 flex-col overflow-y-scroll pr-1 pb-1 pl-3.5 [&_textarea]:min-h-[88px]">
      <LockReason.Provider value={null}>
        <VoicePicker key={edited?.clip.id ?? "new"} voices={voices} value={voiceId} listed={listed} onChange={pick} onShown={setShown} />
      </LockReason.Provider>
      {edited && change ? (
        <>
          <div className="mt-3 mb-1 flex h-6 shrink-0 items-center gap-2">
            <label htmlFor="speech-text" className="min-w-0 flex-1 truncate text-[12px] leading-4 text-muted">
              Text of the speech at <span className="tabular">{formatTime(edited.clip.startUs)}</span>
            </label>
            <LockReason.Provider value={null}>
              <Button variant="ghost" className="h-6 px-1.5 text-[12px]" title="Write another speech for the playhead" onClick={() => useEditor.getState().select([])} data-new-speech>
                <Plus size={13} /> New
              </Button>
            </LockReason.Provider>
          </div>
          <textarea
            id="speech-text"
            data-speech-text
            key={edited.clip.id}
            value={change.text}
            disabled={!!lock}
            title={lock ?? undefined}
            spellCheck
            onChange={(e) => draft(edited.clip.id, edited.speech, { text: e.target.value })}
            className={SCRIPT}
          />
        </>
      ) : (
        <ScriptField disabled={lock} label="Text" placeholder={`Paste or write in ${voice?.speaks.split(" (")[0] ?? shown} what the voice should say`} />
      )}
      </div>

      <div ref={footer} className="shrink-0 pt-3 pb-3.5" onClickCapture={() => (held.current = !!footer.current?.contains(document.activeElement))}>
        {error && !job && !(wanted && downloading) && (
          <p role="alert" data-speech-error className="mb-2 flex items-start gap-1.5 text-[12px] leading-4 text-fg">
            <TriangleAlert size={14} className="mt-px shrink-0 text-danger" />
            <span>{error}</span>
          </p>
        )}
        {unspoken && !error && !job && (
          <div role="status" data-no-voice className="mb-3 flex flex-col gap-2">
            <p className="flex items-start gap-1.5 text-[12px] leading-4 text-fg">
              <TriangleAlert size={14} className="mt-px shrink-0 text-warn" />
              <span>
                {unspoken.why} {!unspoken.instead.length && "You can say it yourself with Record."}
              </span>
            </p>
            <LockReason.Provider value={null}>
              <div className="flex flex-wrap gap-1.5 empty:hidden">
                {others.length > 2 && (
                  <Button className="h-7 px-2.5 text-[12px]" onClick={() => showVoices(others[0])} data-other-voices>
                    See the {others[0].speaks.split(" (")[0]} voices
                  </Button>
                )}
                {others.length <= 2 &&
                  others.map((v) => (
                    <Button key={v.id} className="h-7 px-2.5 text-[12px]" onClick={() => pick(v.id)}>
                      {v.elevenlabs && voice?.elevenlabs ? `Read it in ${v.speaks}` : `Use ${v.name}`}
                      {v.downloadMb > 0 && ` · ${formatBytes(v.sizeMb * 1e6)}`}
                    </Button>
                  ))}
              </div>
            </LockReason.Provider>
          </div>
        )}
        {job ? (
          <Working phase={running?.phase ?? "Reading aloud"} note={voice?.natural ? `About ${Math.max(1, Math.round(text.trim().length / 14))} s of speech, which takes about as long to make` : undefined} progress={running?.progress ?? 0} onStop={stopSpeech} />
        ) : wanted ? (
          <GetVoice voice={voice} />
        ) : (
          <>
            {!follows && voice && <Checkbox label="Add captions" checked={captions} onChange={setCaptions} />}
            <p className={`mb-2 text-[12px] leading-4 text-muted ${follows ? "" : "mt-2"}`}>
              {!voice ? "Pick a voice above to have your text read." : follows ? "The captions of this speech change too." : <>{edited ? "The new speech starts" : "Starts"} at <span className="tabular">{formatTime(edited?.clip.startUs ?? playhead)}</span>.</>}
              {voice?.elevenlabs && price && ` ${price}, charged once.`}
              {!unspoken && !!voice?.downloadMb && ` The first time, the voice is downloaded (${voice.downloadMb} MB).`}
            </p>
            <div className="flex gap-2">
              <LockReason.Provider value={null}>
                {playing ? (
                  <Button pill className="h-9 gap-1.5 px-3.5" onClick={stopPreview}>
                    {playing.loading ? <Loader2 size={13} className="animate-spin" /> : <Square size={11} fill="currentColor" />} Stop
                  </Button>
                ) : (
                  <Button pill className="h-9 gap-1.5 px-3.5" disabled={!!noVoice || !text.trim()} disabledReason={noVoice ?? "Write what the voice should say first"} onClick={() => void listen(edited ? text : null, voiceId)} data-listen>
                    <Play size={12} fill="currentColor" /> Listen
                  </Button>
                )}
              </LockReason.Provider>
              <Button variant="primary" pill className="h-9 flex-1" disabled={!!lock || !!blocker} disabledReason={lock ?? blocker ?? undefined} onClick={add} data-add-speech>
                {edited ? "Read again" : "Add to timeline"}
              </Button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
