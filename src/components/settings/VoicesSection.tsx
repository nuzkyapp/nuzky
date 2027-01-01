import { useEffect, useState } from "react";
import { AlertTriangle } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { askForVoice, loadVoices, useReadAloud, voiceJob } from "../../lib/readAloud";
import { loadOwnSetup, OWN_DOWNLOAD, useOwnVoice } from "../../lib/ownVoice";
import { useEditor } from "../../lib/store";
import { useElevenLabs } from "../../lib/elevenlabs";
import { openSettings } from "../../lib/settings";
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
  const others = voices?.filter((v) => !v.own && !v.elevenlabs) ?? [];
  const models = [...new Set(others.map((v) => v.model))];
  return (
    <Group title="Voices" id="voices" note="They read your text aloud in Voiceover.">
      {unavailable && <p className="px-3.5 py-2.5 text-[12px] text-fg">{unavailable}</p>}
      {models.map((model) => (
        <VoiceRow key={model} voices={others.filter((v) => v.model === model)} />
      ))}
      {own.map((voice) => (
        <OwnVoiceRow key={voice.id} voice={voice} />
      ))}
      <OwnModelRow />
    </Group>
  );
}

/** The model people's own voices speak with, once any of it is here. */
function OwnModelRow() {
  const setup = useOwnVoice((s) => s.setup);
  const downloading = useEditor((s) => s.jobs[OWN_DOWNLOAD]?.status === "running");
  const [kept, setKept] = useState<string | null>(null);
  useEffect(() => void loadOwnSetup(), []);
  if (!setup?.modelMb) return null;
  const remove = async () => {
    setKept(null);
    try {
      await api.removeOwnVoiceModel();
      await Promise.all([loadOwnSetup(), loadVoices()]);
    } catch (e) {
      setKept(plainError(errorText(e)));
    }
  };
  const size = formatBytes(setup.modelMb * 1e6);
  return (
    <div className="flex flex-col gap-2 border-t border-white/[.06] px-3.5 py-2.5 first:border-t-0" data-own-voice-model>
      <div className="flex min-h-[24px] items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-[13px] font-medium text-fg">Model for your own voice</span>
          <span className="tabular text-[12px] text-muted">English · {size}. Without it, voices you made stay but cannot read.</span>
        </div>
        {downloading ? (
          <Button className="h-7 text-[12px]" aria-label="Stop downloading the model for your own voice" onClick={() => void api.cancelJob(OWN_DOWNLOAD)}>
            Stop
          </Button>
        ) : (
          <Button className="h-7 text-[12px]" aria-label={`Remove the model for your own voice, ${size}`} onClick={() => void remove()}>
            Remove
          </Button>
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

/** One model with the voices that share it. */
function VoiceRow({ voices }: { voices: VoiceInfo[] }) {
  const [voice] = voices;
  const names = voice.natural ? "Natural voices" : LIST.format(voices.map((v) => v.name));
  const languages = [...new Set(voices.map((v) => v.speaks.split(" (")[0]))];
  // Any of them may be the one that downloads what they share.
  const job = useEditor((s) => voices.map((v) => s.jobs[voiceJob(v.id)]).find((j) => j?.status === "running"));
  const running = !!job;
  const notDownloaded = useReadAloud((s) => s.notDownloaded[voice.model]);
  const [kept, setKept] = useState<string | null>(null);
  const here = voices.some((v) => v.downloadMb === 0);
  const started = !here && voice.started;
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
  const account = useElevenLabs((s) => s.account);
  const refused = !here && !started ? voice.notHere : null;
  const error = running ? null : (kept ?? (here ? null : notDownloaded));
  return (
    <div className="flex flex-col gap-2 border-t border-white/[.06] px-3.5 py-2.5 first:border-t-0">
      <div className="flex min-h-[24px] items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-[13px] font-medium text-fg">{names}</span>
          <span className="tabular text-[12px] text-muted">
            {voice.natural ? `${voices.length} voices in ${languages.length} languages` : LIST.format(languages)} · {whole}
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
      {refused && (
        <p className="text-[12px] leading-4 text-muted">
          {refused}{" "}
          {voice.natural && !account && (
            <button type="button" className="font-medium text-accent hover:underline" onClick={() => openSettings("ai", "elevenlabs")} data-voices-elevenlabs>
              Use voices from ElevenLabs
            </button>
          )}
        </p>
      )}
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
