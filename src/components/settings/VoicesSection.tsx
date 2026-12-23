import { useEffect, useState } from "react";
import { AlertTriangle } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { askForVoice, loadVoices, useReadAloud, voiceJob } from "../../lib/readAloud";
import { useEditor } from "../../lib/store";
import type { VoiceInfo } from "../../lib/types";
import { Button, ProgressBar } from "../ui";
import { VoiceSample } from "../VoiceTerms";
import { formatBytes, Group } from "./parts";

const LIST = new Intl.ListFormat("en", { type: "conjunction" });

/** Settings › Models › Voices: the voices of Read aloud, what each takes on the disk, and removing it. */
export function VoicesSection() {
  const voices = useReadAloud((s) => s.voices);
  const unavailable = useReadAloud((s) => s.unavailable);
  useEffect(() => void loadVoices(), []);
  if (!voices && !unavailable) return null;
  const own = voices?.filter((v) => v.own) ?? [];
  const others = voices?.filter((v) => !v.own) ?? [];
  const models = [...new Set(others.map((v) => v.model))];
  return (
    <Group title="Voices" id="voices" note="They read your text aloud in Voiceover. Speech already on a timeline stays when its voice is removed.">
      {unavailable && <p className="px-3.5 py-2.5 text-[12px] text-fg">{unavailable}</p>}
      {models.map((model) => (
        <VoiceRow key={model} voices={others.filter((v) => v.model === model)} speaksOwn={own.some((v) => v.model === model)} />
      ))}
      {own.map((voice) => (
        <OwnVoiceRow key={voice.id} voice={voice} />
      ))}
    </Group>
  );
}

/** A voice the person made of their own. It cannot come back once it is deleted, so a second click confirms it. */
function OwnVoiceRow({ voice }: { voice: VoiceInfo }) {
  // Null until asked once: the focus goes back to Delete… only after Keep.
  const [asking, setAsking] = useState<boolean | null>(null);
  const [kept, setKept] = useState<string | null>(null);
  const remove = async () => {
    setKept(null);
    try {
      useReadAloud.setState({ voices: await api.removeVoice(voice.id) });
      void loadVoices();
    } catch (e) {
      setKept(plainError(errorText(e)));
      setAsking(false);
    }
  };
  return (
    <div className="flex flex-col gap-2 border-t border-white/[.06] px-3.5 py-2.5 first:border-t-0" data-own-voice-row={voice.id}>
      <div className="flex min-h-[24px] items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-[13px] font-medium text-fg">{voice.name}</span>
          <span className="text-[12px] text-muted">{asking ? "Delete it for good? Speech already in your projects stays." : `Your own voice · ${voice.speaks}`}</span>
        </div>
        {asking ? (
          <>
            <Button className="h-7 text-[12px]" autoFocus onClick={() => setAsking(false)}>
              Keep
            </Button>
            <Button variant="danger" className="h-7 text-[12px]" aria-label={`Delete ${voice.name} for good`} onClick={() => void remove()}>
              Delete
            </Button>
          </>
        ) : (
          <>
            {voice.downloadMb === 0 && <VoiceSample voice={voice} />}
            <Button className="h-7 text-[12px]" aria-label={`Delete ${voice.name}`} autoFocus={asking === false} onClick={() => setAsking(true)}>
              Delete…
            </Button>
          </>
        )}
      </div>
      {kept && (
        <p role="alert" className="flex gap-1.5 text-[12px] text-fg">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          {kept}
        </p>
      )}
    </div>
  );
}

/** One model with the voices that share it; `speaksOwn` when the person's own voices speak with it too. */
function VoiceRow({ voices, speaksOwn }: { voices: VoiceInfo[]; speaksOwn: boolean }) {
  const [voice] = voices;
  const names = LIST.format(voices.map((v) => v.name));
  const job = useEditor((s) => s.jobs[voiceJob(voice.id)]);
  const running = job?.status === "running";
  const notDownloaded = useReadAloud((s) => s.notDownloaded[voice.id]);
  const [kept, setKept] = useState<string | null>(null);
  const here = voices.some((v) => v.downloadMb === 0);
  const started = !here && voice.downloadMb < voice.sizeMb;
  const [got, whole] = [voice.sizeMb - voice.downloadMb, voice.sizeMb].map((mb) => formatBytes(mb * 1e6));
  const state = here ? "" : started ? `, ${got} downloaded` : voice.optional ? ", not downloaded" : ", downloaded when one first reads";
  const remove = async () => {
    setKept(null);
    try {
      useReadAloud.setState({ voices: await api.removeVoice(voice.id) });
    } catch (e) {
      setKept(plainError(errorText(e)));
    }
  };
  const error = running ? null : (kept ?? (here ? null : notDownloaded));
  return (
    <div className="flex flex-col gap-2 border-t border-white/[.06] px-3.5 py-2.5 first:border-t-0">
      <div className="flex min-h-[24px] items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-[13px] font-medium text-fg">{names}</span>
          <span className="tabular text-[12px] text-muted">
            {voice.speaks.split(" (")[0]} · {whole}
            {state}
            {speaksOwn && " · your own voices need it too"}
          </span>
        </div>
        {voices.length === 1 && <VoiceSample voice={voice} />}
        {running ? (
          <Button className="h-7 text-[12px]" aria-label={`Stop downloading ${names}`} onClick={() => void api.cancelJob(job.id)}>
            Stop
          </Button>
        ) : (
          <>
            {!here && voice.optional && (
              <Button className="h-7 text-[12px]" aria-label={`${started ? "Continue downloading" : "Download"} ${names}`} onClick={() => (setKept(null), askForVoice(voice))}>
                {started ? "Continue" : "Download…"}
              </Button>
            )}
            {(here || started) && (
              <Button className="h-7 text-[12px]" aria-label={`Remove ${names}, ${whole}`} onClick={() => void remove()}>
                Remove
              </Button>
            )}
          </>
        )}
      </div>
      {running && <ProgressBar value={job.progress} label={`Downloading ${names}`} />}
      {error && (
        <p role="alert" className="flex gap-1.5 text-[12px] text-fg">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          {error}
        </p>
      )}
    </div>
  );
}
