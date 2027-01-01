import { useShallow } from "zustand/react/shallow";
import { useEffect, useState, type SelectHTMLAttributes } from "react";
import { AlertCircle, ChevronDown, Loader2, X } from "lucide-react";
import { api, errorText, plainError } from "../../lib/api";
import { useSettings } from "../../lib/settings";
import { chooseElevenLabs, pickModel } from "../../lib/onlineSpeech";
import { ELEVENLABS, isOnline } from "../../lib/onlineWords";
import { setSpeechLanguage, useSpeech } from "../../lib/speech";
import { SPEECH_LANGUAGES, SPEECH_MODEL_IDS } from "../../lib/transcript";
import { useEditor } from "../../lib/store";
import type { JobEvent, OnlineSpeech, SpeechModel } from "../../lib/types";
import { Button, Field, ProgressBar } from "../ui";
import { LogsButton } from "../Feedback";
import { accountPage } from "../WebPage";

/**
 * A native select drawn as a white 9 % field with a chevron, like the font picker. WebKitGTK cuts a chosen option that
 * does not fit without an ellipsis, so one that may not fit comes in `shown`, which is drawn over the select's own.
 */
export function Select({ shown, ...props }: SelectHTMLAttributes<HTMLSelectElement> & { shown?: string }) {
  return (
    <span className="relative flex has-[:disabled]:opacity-40">
      <select
        {...props}
        className={`h-8 min-w-0 flex-1 appearance-none rounded-lg bg-white/[.09] pr-8 pl-2.5 text-[13px] shadow-[inset_0_0_0_1px_rgb(255_255_255/.06),inset_0_1px_0_rgb(255_255_255/.06)] transition-colors duration-[120ms] ease-out enabled:hover:bg-white/[.13] disabled:cursor-not-allowed ${shown ? "text-transparent [&>option]:text-fg" : "text-fg"}`}
      />
      {shown && (
        <span aria-hidden className="pointer-events-none absolute inset-y-0 right-8 left-2.5 truncate text-[13px] leading-8 text-fg">
          {shown}
        </span>
      )}
      <ChevronDown size={14} aria-hidden className="pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2 text-muted" />
    </span>
  );
}

const isSpeech = (j: JobEvent) => j.kind === "captions" || j.kind === "transcript";

/**
 * The running recognition job (captions and transcripts share one slot) and the last one of `kind`. Only
 * these two, so the progress of an export or another job does not re-render the tab using them.
 */
export function useSpeechJobs(kind: JobEvent["kind"]) {
  return useEditor(
    useShallow((s) => {
      const all = Object.values(s.jobs);
      return { running: all.find((j) => isSpeech(j) && j.status === "running"), last: all.filter((j) => j.kind === kind).pop() };
    }),
  );
}

const modelText = (m: SpeechModel) => `${m.label} (${m.sizeMb} MB)${m.downloaded ? "" : " · download"}`;

const ONLINE_TEXT = "ElevenLabs · online";

/** Spoken language and who recognises it, shared by Captions and Transcript. */
export function SpeechFields({ disabled, online }: { disabled: boolean; online: OnlineSpeech | null }) {
  const model = useSpeech((s) => s.model);
  const language = useSpeech((s) => s.language);
  const slow = useSpeech((s) => s.slow);
  const [models, setModels] = useState<SpeechModel[]>([]);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const { running } = useSpeechJobs("captions");
  const settings = useSettings((s) => s.open);
  // Refreshed when a job starts and ends and after Settings, so a model downloaded or removed there says so.
  useEffect(() => {
    api.speechModels().then(
      (list) => {
        setModels(list);
        setModelsError(null);
      },
      (e) => setModelsError(plainError(errorText(e))),
    );
  }, [running?.id, settings]);
  const chosen = models.find((m) => m.id === model);
  const on = !!online?.on;
  return (
    <>
      <Field label="Spoken language">
        <Select value={language} disabled={disabled} onChange={(e) => setSpeechLanguage(e.target.value)}>
          {SPEECH_LANGUAGES.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </Select>
      </Field>
      <Field label="Accuracy" hint={!on && slow && model === SPEECH_MODEL_IDS[SPEECH_MODEL_IDS.length - 1] ? "Takes longer on this computer, which has no graphics card strong enough for it." : undefined}>
        {modelsError && models.length === 0 ? (
          <span className="flex gap-1.5 text-[12px] text-danger" role="alert">
            <AlertCircle size={14} className="mt-px shrink-0" />
            Could not load the models: {modelsError}
          </span>
        ) : (
          <Select
            value={on ? ELEVENLABS : model}
            disabled={disabled}
            shown={on ? ONLINE_TEXT : chosen && modelText(chosen)}
            title={on ? ONLINE_TEXT : chosen && modelText(chosen)}
            onChange={(e) => void (e.target.value === ELEVENLABS ? chooseElevenLabs() : pickModel(e.target.value))}
          >
            {models.map((m) => (
              <option key={m.id} value={m.id}>
                {modelText(m)}
              </option>
            ))}
            {(on || models.length > 0) && <option value={ELEVENLABS}>{ONLINE_TEXT}</option>}
          </Select>
        )}
      </Field>
    </>
  );
}

/** Progress of a running recognition job, with Cancel. */
export function SpeechJobCard({ job }: { job: JobEvent }) {
  const online = isOnline(job.phase);
  // No fill, so the empty part of the progress track stays visible.
  return (
    <div className="flex flex-col gap-2 rounded-[10px] border border-white/[.08] py-2 pr-1.5 pl-3" role="status">
      <div className="flex items-center gap-2 text-[12px]">
        <Loader2 size={13} className="shrink-0 animate-spin text-accent" />
        <span className={`min-w-0 flex-1 text-fg ${online ? "" : "truncate"}`}>{online ? job.phase : `${job.label} · ${job.phase ?? "Starting"}`}</span>
        {job.progress > 0 && <span className="tabular text-muted">{Math.round(job.progress * 100)}%</span>}
        <Button variant="ghost" className="h-7 px-2" onClick={() => api.cancelJob(job.id)}>
          <X size={14} /> Cancel
        </Button>
      </div>
      <ProgressBar value={job.progress} label={job.label} className="mr-1.5" />
    </div>
  );
}

/** Failures that say all there is to know, so the log has nothing to add. */
const ACCOUNT_SAYS = /\b(OFFLINE|ANSWER_LOST|RATE_LIMITED|ELEVENLABS_\w+)\b/;

/** Why the last run failed; the button above it runs it again. */
export function JobError({ job }: { job: JobEvent | undefined }) {
  if (job?.status !== "failed") return null;
  const page = accountPage(job.message);
  return (
    <div className="flex gap-1.5 text-[12px] text-danger" role="alert">
      <AlertCircle size={14} className="mt-px shrink-0" />
      <div className="flex min-w-0 flex-1 flex-col items-start gap-1">
        <p>{plainError(job.message ?? "")}</p>
        {page ? (
          <Button className="h-7 text-[12px]" onClick={page.run}>
            {page.label}
          </Button>
        ) : (
          !job.message?.includes("MODEL_WEAK") && !ACCOUNT_SAYS.test(job.message ?? "") && <LogsButton />
        )}
      </div>
    </div>
  );
}
