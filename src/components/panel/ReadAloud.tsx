import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Loader2, Play, Plus, Square, TriangleAlert } from "lucide-react";
import { api } from "../../lib/api";
import { addBlocker, addSpeech, draft, listen, loadVoices, pickVoice, selectedSpeech, setCaptions, stopSpeech, toggleSample, useReadAloud } from "../../lib/readAloud";
import { stopPreview, useSounds } from "../../lib/sounds";
import { useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import type { VoiceInfo } from "../../lib/types";
import { Button, Checkbox, IconButton, LockReason, ProgressBar, useLockReason } from "../ui";
import { Select } from "./SpeechControls";
import { SCRIPT, ScriptField } from "./ScriptField";

/** The voice to read with, by language, and a sentence it says to be heard before there is a text. */
function VoicePicker({ voices, value, onChange }: { voices: VoiceInfo[]; value: string; onChange: (id: string) => void }) {
  const sample = useSounds((s) => (s.preview?.id === `voice:${value}` ? s.preview : null));
  const voice = voices.find((v) => v.id === value);
  const languages = [...new Set(voices.map((v) => v.speaks))];
  const reading = useReadAloud((s) => !!s.job);
  const first = voice?.downloadMb ? `, after a download of ${voice.downloadMb} MB` : "";
  const label = sample ? "Stop the sample" : reading ? "Play a sample: wait until the voice has read" : `Play a sample of ${voice?.name ?? "the voice"}${first}`;
  return (
    <div className="shrink-0">
      <label htmlFor="read-aloud-voice" className="mb-1.5 block text-[12px] leading-4 text-muted">
        Voice
      </label>
      <div className="flex items-center gap-1.5">
        <div className="min-w-0 flex-1">
          <Select id="read-aloud-voice" data-read-aloud-voice value={value} onChange={(e) => onChange(e.target.value)}>
            {!voice && <option value={value}>A voice this Nuzky does not have</option>}
            {languages.map((speaks) => (
              <optgroup key={speaks} label={speaks}>
                {voices
                  .filter((v) => v.speaks === speaks)
                  .map((v) => (
                    <option key={v.id} value={v.id}>
                      {v.name} · {speaks}
                    </option>
                  ))}
              </optgroup>
            ))}
          </Select>
        </div>
        <IconButton label={label} aria-pressed={!!sample} disabled={!voice || (reading && !sample)} onClick={() => voice && toggleSample(voice)} data-voice-sample>
          {sample?.loading ? <Loader2 size={15} className="animate-spin" /> : sample ? <Square size={12} fill="currentColor" /> : <Play size={14} fill="currentColor" />}
        </IconButton>
      </div>
    </div>
  );
}

/** Why no voice may read the text, asked once the creator stops typing for a moment. */
function useNoVoice(text: string) {
  const [refused, setRefused] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const wait = setTimeout(() => {
      api.noVoiceFor(text).then(
        (why) => live && setRefused(why),
        () => live && setRefused(null),
      );
    }, 250);
    return () => {
      live = false;
      clearTimeout(wait);
    };
  }, [text]);
  return text.trim() ? refused : null;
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
  const { voices, unavailable, captions, job, failed, drafts } = useReadAloud();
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
  const unspoken = useNoVoice(text);

  useEffect(() => useReadAloud.setState({ failed: null }), [text, edited?.clip.id]);

  const footer = useRef<HTMLDivElement>(null);
  // The button pressed with the keyboard goes away when the work starts, and Stop when it ends; the focus goes on with them.
  const held = useRef(false);
  useEffect(() => {
    if (held.current && document.activeElement === document.body) footer.current?.querySelector<HTMLElement>("button")?.focus();
  }, [job, playing]);

  // As in recording, toasts stay above the buttons.
  useLayoutEffect(() => {
    useEditor.setState({ toastLift: footer.current?.offsetHeight ?? 0 });
  }, [job, failed, unspoken, edited?.clip.id, voice?.downloadMb]);
  useEffect(() => () => useEditor.setState({ toastLift: 0 }), []);

  if (unavailable)
    return (
      <p role="alert" className="flex items-start gap-1.5 text-[12px] leading-4 text-fg">
        <TriangleAlert size={14} className="mt-px shrink-0 text-danger" />
        <span>{unavailable}</span>
      </p>
    );
  if (!voices) return null;

  const noVoice = voice ? unspoken : "Pick a voice first";
  const blocker = noVoice ?? addBlocker(project, playhead, text, edited ? !!drafts[edited.clip.id] || (captions && !follows) : null);
  const add = () => {
    if (!blocker && !lock && !job) void addSpeech(edited && { id: edited.clip.id, text }, voiceId, captions && !follows);
  };
  const percent = running && running.progress > 0 ? `${Math.round(running.progress * 100)}%` : "";
  const phase = running?.phase ?? "Reading aloud";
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
      <LockReason.Provider value={null}>
        <VoicePicker voices={voices} value={voiceId} onChange={(id) => (edited ? draft(edited.clip.id, edited.speech, { voice: id }) : pickVoice(id))} />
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
        <ScriptField disabled={lock} label="Text" placeholder="Paste or write in English what the voice should say" />
      )}

      <div ref={footer} className="shrink-0 pt-3 pb-3.5" onClickCapture={() => (held.current = !!footer.current?.contains(document.activeElement))}>
        {failed && !job && (
          <p role="alert" data-speech-error className="mb-2 flex items-start gap-1.5 text-[12px] leading-4 text-fg">
            <TriangleAlert size={14} className="mt-px shrink-0 text-danger" />
            <span>{failed}</span>
          </p>
        )}
        {unspoken && !failed && !job && (
          <p role="status" data-no-voice className="mb-2 flex items-start gap-1.5 text-[12px] leading-4 text-fg">
            <TriangleAlert size={14} className="mt-px shrink-0 text-warn" />
            <span>{unspoken} You can say it yourself with Record.</span>
          </p>
        )}
        {job ? (
          <LockReason.Provider value={null}>
            <div role="status" data-speech-job>
              <p className="mb-2 flex justify-between gap-2 text-[12px] leading-4 text-muted">
                <span className="truncate">{phase}…</span>
                <span className="tabular">{percent}</span>
              </p>
              <ProgressBar value={running?.progress ?? 0} label={phase} />
              <Button pill className="mt-3 h-9 w-full" onClick={stopSpeech}>
                Stop
              </Button>
            </div>
          </LockReason.Provider>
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
