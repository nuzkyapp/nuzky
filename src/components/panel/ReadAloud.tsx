import { useEffect, useRef, useState } from "react";
import { Loader2, Mic, Play, Plus, Square, TriangleAlert } from "lucide-react";
import { api } from "../../lib/api";
import { openOwnVoice } from "../../lib/ownVoice";
import { addBlocker, addSpeech, askForVoice, draft, listen, loadVoices, pickVoice, selectedSpeech, setCaptions, stopSpeech, useReadAloud, voiceJob } from "../../lib/readAloud";
import { stopPreview, useSounds } from "../../lib/sounds";
import { useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import type { NoVoice, VoiceInfo } from "../../lib/types";
import { formatBytes } from "../settings/parts";
import { useToastsAbove } from "../Toasts";
import { Button, Checkbox, LockReason, ProgressBar, useLockReason } from "../ui";
import { TermsLink, VoiceSample } from "../VoiceTerms";
import { Select } from "./SpeechControls";
import { SCRIPT, ScriptField } from "./ScriptField";

/** The heading of a voice in the list. */
const group = (v: VoiceInfo) => (v.own ? "Your own" : v.speaks);
const option = (v: VoiceInfo) => [v.name, v.speaks, v.optional && v.downloadMb > 0 && formatBytes(v.sizeMb * 1e6)].filter(Boolean).join(" · ");

/** The voice to read with, by language, its sample, and what to know of one that is not as good or has terms. */
function VoicePicker({ voices, value, onChange }: { voices: VoiceInfo[]; value: string; onChange: (id: string) => void }) {
  const voice = voices.find((v) => v.id === value);
  const groups = [...new Set(voices.map(group))];
  return (
    <div className="shrink-0">
      <label htmlFor="read-aloud-voice" className="mb-1.5 block text-[12px] leading-4 text-muted">
        Voice
      </label>
      <div className="flex items-center gap-1.5">
        <div className="min-w-0 flex-1">
          <Select id="read-aloud-voice" data-read-aloud-voice aria-describedby={voice?.caution ? "read-aloud-caution" : undefined} value={value} onChange={(e) => onChange(e.target.value)}>
            {!voice && <option value={value}>A voice this Nuzky does not have</option>}
            {groups.map((name) => (
              <optgroup key={name} label={name}>
                {voices
                  .filter((v) => group(v) === name)
                  .map((v) => (
                    <option key={v.id} value={v.id}>
                      {option(v)}
                    </option>
                  ))}
              </optgroup>
            ))}
          </Select>
        </div>
        {voice && !(voice.own && voice.downloadMb > 0) && <VoiceSample voice={voice} />}
      </div>
      {voice?.caution && (
        <p id="read-aloud-caution" className="mt-2 text-[12px] leading-4 text-muted">
          {voice.caution}
        </p>
      )}
      {voice?.own && <p className="mt-2 text-[12px] leading-4 text-fg">Where you publish it, say that a computer made the voice.</p>}
      {voice?.terms && voice.downloadMb === 0 && (
        <p className="mt-2 text-[12px] leading-4 text-fg">
          {voice.terms.duty} <TermsLink>Licence</TermsLink>
        </p>
      )}
      <Button variant="ghost" className="mt-1.5 -ml-1.5 h-7 px-1.5 text-[12px]" onClick={() => void openOwnVoice()} data-own-voice-open>
        <Mic size={13} /> {voices.some((v) => v.own) ? "Make another voice of your own" : "Make a voice of your own"}
      </Button>
    </div>
  );
}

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
  const job = useEditor((s) => s.jobs[voiceJob(voice.id)]);
  if (job?.status === "running") return <Working phase={job.phase ?? `Downloading the voice ${voice.name}`} note="You can go on editing meanwhile." progress={job.progress} onStop={() => void api.cancelJob(job.id)} />;
  const started = voice.downloadMb < voice.sizeMb;
  const whole = formatBytes(voice.sizeMb * 1e6);
  return (
    <LockReason.Provider value={null}>
      <p className="tabular mb-2 text-[12px] leading-4 text-muted">
        {started ? `${formatBytes((voice.sizeMb - voice.downloadMb) * 1e6)} of ${whole} downloaded.` : `A one-time download of ${whole}.`}
      </p>
      <Button variant="primary" pill className="h-9 w-full" onClick={() => askForVoice(voice)} data-get-voice>
        {started ? "Continue download" : voice.own ? "Download the voice model" : `Download ${voice.name}…`}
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
  const running = useEditor((s) => (job ? s.jobs[job.id] : undefined));
  const playing = useSounds((s) => (s.preview?.id === "speech" ? s.preview : null));
  const lock = useLockReason();
  useEffect(() => void loadVoices(), []);

  const edited = selectedSpeech(project, selection);
  const change = edited ? (drafts[edited.clip.id] ?? edited.speech) : null;
  const text = change?.text ?? project?.script ?? "";
  const voiceId = change?.voice ?? picked;
  const voice = voices?.find((v) => v.id === voiceId);
  const follows = useCaptioned(edited?.clip.id);
  const unspoken = useNoVoice(text, voice?.id);
  const wanted = !!voice?.optional && voice.downloadMb > 0;
  const error = wanted ? notDownloaded[voiceId] : failed;
  const downloading = useEditor((s) => s.jobs[voiceJob(voiceId)]?.status === "running");
  const pick = (id: string) => (edited ? draft(edited.clip.id, edited.speech, { voice: id }) : pickVoice(id));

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

  const noVoice = voice ? (unspoken?.why ?? null) : "Pick a voice first";
  const blocker = noVoice ?? addBlocker(project, playhead, text, edited ? !!drafts[edited.clip.id] || (captions && !follows) : null);
  const add = () => {
    if (!blocker && !lock && !job && !wanted) void addSpeech(edited && { id: edited.clip.id, text }, voiceId, captions && !follows);
  };
  return (
    <div
      className="-mx-1 -mt-1 flex min-h-0 flex-1 flex-col overflow-y-auto px-1 pt-1"
      onKeyDown={(e) => {
        if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey)) return;
        e.preventDefault();
        e.stopPropagation();
        add();
      }}
    >
      <div className="flex flex-1 shrink-0 flex-col [&_textarea]:min-h-[88px]">
      <LockReason.Provider value={null}>
        <VoicePicker voices={voices} value={voiceId} onChange={pick} />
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
        <ScriptField disabled={lock} label="Text" placeholder={`Paste or write in ${voice?.speaks.split(" (")[0].replace(" and ", " or ") ?? "English"} what the voice should say`} />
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
                {voices
                  .filter((v) => unspoken.instead.includes(v.id))
                  .map((v) => (
                    <Button key={v.id} className="h-7 px-2.5 text-[12px]" onClick={() => pick(v.id)}>
                      Use {v.name}
                      {v.downloadMb > 0 && ` · ${formatBytes(v.sizeMb * 1e6)}`}
                    </Button>
                  ))}
              </div>
            </LockReason.Provider>
          </div>
        )}
        {job ? (
          <Working phase={running?.phase ?? "Reading aloud"} progress={running?.progress ?? 0} onStop={stopSpeech} />
        ) : wanted ? (
          <GetVoice voice={voice} />
        ) : (
          <>
            {!follows && <Checkbox label="Add captions" checked={captions} onChange={setCaptions} />}
            <p className={`mb-2 text-[12px] leading-4 text-muted ${follows ? "" : "mt-2"}`}>
              {follows ? "The captions of this speech change too." : <>{edited ? "The new speech starts" : "Starts"} at <span className="tabular">{formatTime(edited?.clip.startUs ?? playhead)}</span>.</>}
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
