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
  const models = [...new Set(voices?.map((v) => v.model))];
  return (
    <Group title="Voices" id="voices" note="They read your text aloud in Voiceover. Speech already on a timeline stays when its voice is removed.">
      {unavailable && <p className="px-3.5 py-2.5 text-[12px] text-fg">{unavailable}</p>}
      {models.map((model) => (
        <VoiceRow key={model} voices={voices!.filter((v) => v.model === model)} />
      ))}
    </Group>
  );
}

/** One model with the voices that share it. */
function VoiceRow({ voices }: { voices: VoiceInfo[] }) {
  const [voice] = voices;
  const names = LIST.format(voices.map((v) => v.name));
  // Any of them may be the one that downloads what they share.
  const job = useEditor((s) => voices.map((v) => s.jobs[voiceJob(v.id)]).find((j) => j?.status === "running"));
  const running = !!job;
  const notDownloaded = useReadAloud((s) => voices.map((v) => s.notDownloaded[v.id]).find(Boolean));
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
  const refused = !here && !started ? voice.notHere : null;
  const error = running ? null : (kept ?? (here ? null : notDownloaded));
  return (
    <div className="flex flex-col gap-2 border-t border-white/[.06] px-3.5 py-2.5 first:border-t-0">
      <div className="flex min-h-[24px] items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-[13px] font-medium text-fg">{names}</span>
          <span className="tabular text-[12px] text-muted">
            {voice.natural && "Natural, "}
            {LIST.format([...new Set(voices.map((v) => v.speaks.split(" (")[0]))])} · {whole}
            {state}
          </span>
        </div>
        {voices.length === 1 && <VoiceSample voice={voice} />}
        {running ? (
          <Button className="h-7 text-[12px]" aria-label={`Stop downloading ${names}`} onClick={() => void api.cancelJob(job.id)}>
            Stop
          </Button>
        ) : (
          <>
            {!here && voice.optional && !voice.notHere && (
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
      {refused && <p className="text-[12px] leading-4 text-muted">{refused}</p>}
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
