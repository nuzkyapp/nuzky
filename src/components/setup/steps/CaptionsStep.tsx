import { useEffect, useState } from "react";
import { AlertTriangle, Check, Loader2 } from "lucide-react";
import { api, errorText, plainError } from "../../../lib/api";
import { useSetup } from "../../../lib/setup";
import { followModel, setSpeechLanguage, setSpeechModel, useSpeech } from "../../../lib/speech";
import { SPEECH_LANGUAGES, languageName } from "../../../lib/transcript";
import { useEditor } from "../../../lib/store";
import type { SpeechModel, SpeechSetup } from "../../../lib/types";
import { JobError, Select } from "../../panel/SpeechControls";
import { AiLock, Button, Field, LockReason, ProgressBar, useLockReason } from "../../ui";
import { StepActions, useInSettings } from "../StepActions";

const JOB = "speech-model:setup";
const STOP = "Stop downloading the speech model";

/** What the last Download asked for, so Try again and Resume download only offer to go on with that. */
let asked: { model: string; language: string } | null = null;

const LIST = new Intl.ListFormat("en", { type: "conjunction" });

type Facts = SpeechSetup["models"][number];

const readSetup = async (language: string) => ({ ...(await api.speechSetup(language)), spoken: language });

/** How many words the model gets wrong in `language` and how much quicker than Most accurate it is, as Nuzky measured. */
const note = ({ wordsWrong, quicker }: Facts) => [wordsWrong !== null && `${Math.round(wordsWrong)}% of words wrong`, quicker && `${quicker}× quicker`].filter(Boolean).join(" · ");

/** The same with room for whole phrases, in Settings. */
const wholeNote = ({ wordsWrong, quicker }: Facts, language: string) =>
  [wordsWrong !== null && `${Math.round(wordsWrong)}% of words wrong in ${languageName(language)}`, quicker && `${quicker}× quicker than Most accurate`].filter(Boolean).join(" · ");

/** The languages the model is good in. */
const goodIn = ({ goodIn }: Facts) =>
  goodIn.length === SPEECH_LANGUAGES.length - 1 ? "Good in every language here" : `Good in ${LIST.format(goodIn.map(languageName))}`;

/**
 * Captions model: the spoken language, the model, and Download for everything the first transcript needs. In Settings
 * (`manage`) a downloaded model also offers Remove.
 */
export function CaptionsStep({ manage = false }: { manage?: boolean }) {
  return (
    <AiLock>
      <Step manage={manage} />
    </AiLock>
  );
}

function Step({ manage }: { manage: boolean }) {
  const quiet = useInSettings();
  const lock = useLockReason();
  const language = useSpeech((s) => s.language);
  const model = useSpeech((s) => s.model);
  const job = useEditor((s) => s.jobs[JOB]);
  // Every speech model download, also an agent's, can change what is downloaded.
  const downloads = useEditor((s) =>
    Object.values(s.jobs)
      .filter((j) => j.kind === "speech-model")
      .map((j) => j.status)
      .join(),
  );
  const done = useSetup((s) => s.states.captions === "done");
  const [models, setModels] = useState<SpeechModel[] | null>(null);
  // With the language it was read for, so while another is read no number stands beside the wrong one.
  const [setup, setSetup] = useState<(SpeechSetup & { spoken: string }) | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [removed, setRemoved] = useState<string | null>(null);
  const running = job?.status === "running";

  // An answer for a language changed meanwhile would put its numbers back.
  const keep = (read: SpeechSetup & { spoken: string }) => {
    if (read.spoken === useSpeech.getState().language) setSetup(read);
  };

  // Again when a download starts and ends, so the cards say what is downloaded and what is left.
  useEffect(() => {
    let live = true;
    Promise.all([api.speechModels(), readSetup(language)]).then(
      ([models, setup]) => {
        if (!live) return;
        setModels(models);
        setSetup(setup);
        void followModel();
      },
      (e) => live && setError(plainError(errorText(e))),
    );
    return () => {
      live = false;
    };
  }, [language, downloads]);

  const downloaded = !!models?.find((m) => m.id === model)?.downloaded;
  useEffect(() => {
    if (downloaded && !done) useSetup.getState().finishStep("captions");
  }, [downloaded, done]);

  // Starting, stopping or ending a download removes the button that was pressed; the focus goes to what took its place.
  useEffect(() => {
    if (document.activeElement !== document.body) return;
    document.querySelector<HTMLElement>(running ? `#setup-panel button[aria-label="${STOP}"]` : "#setup-panel footer button:not([data-sample])")?.focus();
  }, [running, job?.status]);

  if (!models || !setup)
    return error ? (
      <p className="mt-3 flex gap-1.5 text-[12px] text-danger" role="alert">
        <AlertTriangle size={14} className="mt-px shrink-0" />
        Could not read the models: {error}
      </p>
    ) : null;

  const askedNow = asked?.model === model && asked.language === language;
  const again = job && askedNow ? job.status : null;
  const busy = running ? "Wait for the download to finish" : null;
  const name = languageName(language);
  const picked = models.find((m) => m.id === model);
  const parts = (
    [
      [`the ${picked?.label ?? ""} model`, setup.models.find((m) => m.id === model)?.missingMb ?? 0, picked?.sizeMb ?? 0],
      [`the ${name} word timing model`, setup.wordTimingMissingMb, setup.wordTimingMb ?? 0],
      ["the voice detector", setup.voiceDetectorMissingMb, 0],
    ] as const
  ).filter(([, left]) => left > 0);
  const missing = parts.reduce((sum, [, left]) => sum + left, 0);
  const contents = LIST.format(parts.map(([what, left, size]) => `${left < size ? "the rest of " : ""}${what} (${left} MB)`));
  const label = (id: string) => models.find((m) => m.id === id)?.label ?? id;
  const chosen =
    setup.picked !== null && model !== setup.automatic
      ? `You picked this model; pick ${label(setup.automatic)} to let Nuzky choose again. Transcripts and captions you already have stay as they are until you choose Transcribe again.`
      : model === setup.recommended
        ? "Nuzky chose this model for this computer and language."
        : "Nuzky uses the most accurate model you have downloaded.";
  const pick = async (id: string) => {
    setRemoved(null);
    await setSpeechModel(id);
    keep(await readSetup(language).catch(() => setup));
  };
  const remove = async (m: SpeechModel) => {
    setError(null);
    setRemoved(null);
    try {
      setModels(await api.removeSpeechModel(m.id));
      asked = null;
      const left = await readSetup(language);
      keep(left);
      await followModel();
      const next = left.models.find((l) => l.id === left.automatic);
      const now = m.id !== model ? "" : next?.missingMb === 0 ? ` Captions now use ${label(left.automatic)}.` : ` The next captions download ${label(left.automatic)} first.`;
      setRemoved(`${m.label} is removed.${now}`);
      document.querySelector<HTMLElement>(`input[name=captions-model][value="${m.id}"]`)?.focus();
    } catch (e) {
      asked = { model, language };
      setError(plainError(errorText(e)));
    }
  };
  const returnToCard = async () => {
    setError(null);
    try {
      await api.useSpeechCard();
      keep(await readSetup(language));
      document.querySelector<HTMLElement>("input[name=captions-model]:checked")?.focus();
    } catch (e) {
      asked = { model, language };
      setError(plainError(errorText(e)));
    }
  };
  const download = () => {
    asked = { model, language };
    setError(null);
    api.startSpeechSetup(model, language).catch((e) => setError(plainError(errorText(e))));
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="-mx-1 flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-1 pt-3">
        <Field
          label="Spoken language"
          hint={
            language === "auto"
              ? "Word times are measured in Czech and English; pick one to download its word timing model now."
              : setup.wordTimingMb === null
                ? `Word times in ${name} are estimates, so a cut between words can land slightly off.`
                : `${name} has a word timing model, so cuts land between words.`
          }
        >
          <Select value={language} disabled={!!(lock ?? busy)} title={lock ?? busy ?? undefined} onChange={(e) => {
              setRemoved(null);
              setSpeechLanguage(e.target.value);
            }}>
            {SPEECH_LANGUAGES.map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </Select>
        </Field>
        <div role="radiogroup" aria-label="Model" className="flex flex-col gap-1.5">
          {models.map((m) => {
            const on = m.id === model;
            const facts = setup.models.find((s) => s.id === m.id)!;
            const partial = !m.downloaded && facts.missingMb < m.sizeMb;
            const removable = manage && (m.downloaded || partial);
            return (
              <div key={m.id} className="relative">
                <label
                  title={lock ?? busy ?? undefined}
                  className={`flex cursor-pointer items-start gap-2.5 rounded-xl px-3 py-2 transition-colors duration-[120ms] ease-out has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-40 ${
                    on ? "bg-white/[.08] shadow-[inset_0_0_0_1.5px_var(--color-accent)]" : "bg-white/[.055] shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)] has-[:enabled]:hover:bg-white/[.08]"
                  }`}
                >
                  <span className="relative mt-0.5 inline-flex">
                    <input
                      type="radio"
                      name="captions-model"
                      value={m.id}
                      checked={on}
                      disabled={!!(lock ?? busy)}
                      onChange={() => void pick(m.id)}
                      className="peer absolute inset-0 m-0 h-full w-full cursor-[inherit] opacity-0"
                    />
                    <span
                      aria-hidden
                      className={`size-4 rounded-full border transition-colors duration-[120ms] ease-out peer-focus-visible:outline-2 peer-focus-visible:outline-offset-1 peer-focus-visible:outline-accent ${
                        on ? "border-[5px] border-accent-strong bg-white" : "border-white/25 bg-white/[.07]"
                      }`}
                    />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="flex items-baseline gap-2 leading-5">
                      <span className="text-[13px] font-medium text-fg">{m.label}</span>
                      {m.id === setup.recommended && <span className="text-[12px] font-medium text-fg/70">Recommended</span>}
                      <span className="tabular ml-auto text-[12px] text-muted">{m.sizeMb} MB</span>
                    </span>
                    {manage && <span className="tabular mb-0.5 block text-[12px] leading-4 text-fg/85 empty:hidden">{wholeNote(facts, setup.spoken)}</span>}
                    <span className="flex items-center gap-2 text-[12px] leading-4 text-muted">
                      <span className="tabular min-w-0 flex-1">{manage ? goodIn(facts) : note(facts)}</span>
                      {m.downloaded ? (
                        <span className="flex shrink-0 items-center gap-1 text-fg">
                          <Check size={12} strokeWidth={3} className="text-ok" /> Downloaded
                        </span>
                      ) : (
                        <span className="tabular shrink-0">{partial ? `${m.sizeMb - facts.missingMb} MB downloaded` : "Not downloaded"}</span>
                      )}
                      {removable && <span className="w-[68px] shrink-0" />}
                    </span>
                  </span>
                </label>
                {removable && (
                  <Button
                    variant="ghost"
                    disabled={!!busy}
                    disabledReason={busy ?? undefined}
                    aria-label={`Remove the ${m.label} model, ${m.sizeMb - facts.missingMb} MB`}
                    onClick={() => void remove(m)}
                    className="absolute right-2 bottom-1 h-6 px-2 text-[12px] text-accent! hover:text-accent!"
                  >
                    Remove
                  </Button>
                )}
              </div>
            );
          })}
        </div>
        {manage && <p className="text-[12px] text-muted">{chosen}</p>}
        {setup.cardFailed ? (
          <div className="flex items-center gap-3">
            <p className="min-w-0 flex-1 text-[12px] text-muted">
              The graphics card closed Nuzky while it recognised speech, so the processor does it now and smaller models are much quicker. Update the graphics driver before you use the card again.
            </p>
            <Button disabled={!!(lock ?? busy)} disabledReason={lock ?? busy ?? undefined} onClick={() => void returnToCard()} className="shrink-0">
              Use the graphics card
            </Button>
          </div>
        ) : (
          <p className="text-[12px] text-muted">
            {!setup.gpu
              ? "This computer recognises speech on its processor, so smaller models are much quicker."
              : setup.smallCard
                ? "This computer recognises speech on its graphics card, which has little memory for the largest model."
                : "This computer recognises speech on its graphics card."}
          </p>
        )}
      </div>
      {running ? (
        <LockReason.Provider value={null}>
          <div className="mt-3 flex flex-col gap-1.5" role="status">
            <div className="flex items-center gap-2 text-[12px]">
              <Loader2 size={13} className="shrink-0 animate-spin text-accent" />
              <span className="min-w-0 flex-1 truncate text-fg">{job.phase ?? "Starting"}</span>
              {job.progress > 0 && <span className="tabular text-muted">{Math.round(job.progress * 100)}%</span>}
              <Button variant="ghost" className="h-7 px-2" aria-label={STOP} onClick={() => void api.cancelJob(JOB)}>
                Stop
              </Button>
            </div>
            <ProgressBar value={job.progress} label="Downloading the speech model" />
          </div>
        </LockReason.Provider>
      ) : error && askedNow ? (
        <p className="mt-3 flex gap-1.5 text-[12px] text-fg" role="alert">
          <AlertTriangle size={14} className="mt-px shrink-0 text-warn" />
          {error}
        </p>
      ) : again === "failed" ? (
        <div className="mt-3">
          <JobError job={job} />
        </div>
      ) : again === "cancelled" ? (
        <p className="mt-3 text-[12px] text-muted" role="status">
          Stopped. Resume download goes on where it stopped.
        </p>
      ) : removed ? (
        <p className="mt-3 text-[12px] text-fg" role="status">
          {removed}
        </p>
      ) : missing > 0 ? (
        <p className="tabular mt-3 text-[12px] text-muted">Download gets {contents}.</p>
      ) : null}
      {/* A stop while the last file was checked leaves nothing to fetch, only to install. */}
      {!running && (missing > 0 || !downloaded) && (
        <StepActions>
          <Button pill variant={done || quiet ? "secondary" : "primary"} onClick={download}>
            {again === "failed" ? "Try again" : again === "cancelled" ? "Resume download" : missing > 0 ? `Download ${missing} MB` : "Download"}
          </Button>
        </StepActions>
      )}
    </div>
  );
}
