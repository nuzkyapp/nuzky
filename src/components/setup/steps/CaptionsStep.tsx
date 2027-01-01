import { useEffect, useState } from "react";
import { AlertTriangle, Check } from "lucide-react";
import { api, errorText, plainError } from "../../../lib/api";
import { useSetup } from "../../../lib/setup";
import { chooseElevenLabs, pickModel, useOnlineLook } from "../../../lib/onlineSpeech";
import { followModel, setSpeechLanguage, useSpeech } from "../../../lib/speech";
import { ELEVENLABS } from "../../../lib/onlineWords";
import { RETIRED_MODEL, SPEECH_LANGUAGES, SPEECH_MODEL_IDS, languageName } from "../../../lib/transcript";
import { useEditor } from "../../../lib/store";
import type { OnlineSpeech, SpeechModel, SpeechSetup } from "../../../lib/types";
import { ElevenLabsLogo } from "../../ElevenLabsLogo";
import { JobError, Select } from "../../panel/SpeechControls";
import { AiLock, Button, Field, useLockReason } from "../../ui";
import { StepActions, StepDownload, useDownloadFocus, useInSettings } from "../StepActions";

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

/** What recognising without a strong graphics card means for the language: a quicker model, or a wait where that one fails. */
const slowly = ({ gpu, recommended }: SpeechSetup, language: string) =>
  recommended === SPEECH_MODEL_IDS[SPEECH_MODEL_IDS.length - 1]
    ? `Balanced gets too many words wrong in ${language}. Most accurate takes longer on this computer, ${gpu ? "whose graphics card has little memory for it" : "which has no graphics card for it"}.`
    : gpu
      ? "This computer's graphics card has little memory for the largest model."
      : "Balanced is much quicker on this computer.";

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

const CARD = "flex cursor-pointer items-start gap-2.5 rounded-xl px-3 py-2 transition-colors duration-[120ms] ease-out has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-40";
const cardLook = (on: boolean) =>
  on ? "bg-white/[.08] shadow-[inset_0_0_0_1.5px_var(--color-accent)]" : "bg-white/[.055] shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)] has-[:enabled]:hover:bg-white/[.08]";

function Dot({ on, value, blocked, onPick }: { on: boolean; value: string; blocked: boolean; onPick: () => void }) {
  return (
    <span className="relative mt-0.5 inline-flex">
      <input type="radio" name="captions-model" value={value} checked={on} disabled={blocked} onChange={onPick} className="peer absolute inset-0 m-0 h-full w-full cursor-[inherit] opacity-0" />
      <span
        aria-hidden
        className={`size-4 rounded-full border transition-colors duration-[120ms] ease-out peer-focus-visible:outline-2 peer-focus-visible:outline-offset-1 peer-focus-visible:outline-accent ${
          on ? "border-[5px] border-accent-strong bg-white" : "border-white/25 bg-white/[.07]"
        }`}
      />
    </span>
  );
}

/** ElevenLabs as one of the choices: it runs there, needs no download and charges the user's account. */
function OnlineChoice({ online, language, blocked, manage }: { online: OnlineSpeech | null; language: string; blocked: string | null; manage: boolean }) {
  const good = online?.excellentIn === language;
  return (
    <label title={blocked ?? undefined} className={`${CARD} ${cardLook(!!online?.on)}`} data-online-choice>
      <Dot on={!!online?.on} value={ELEVENLABS} blocked={!!blocked || !online} onPick={() => void chooseElevenLabs()} />
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-1.5 leading-5">
          <ElevenLabsLogo size={11} />
          <span className="text-[13px] font-medium text-fg">ElevenLabs</span>
          <span className="tabular ml-auto text-[12px] text-muted">$0.20 an hour</span>
        </span>
        {good && <span className={`block text-[12px] leading-4 ${manage ? "mb-0.5 text-fg/85" : "text-muted"}`}>5% or fewer words wrong in {languageName(language)}, by its own tests</span>}
        <span className="flex gap-2 text-[12px] leading-4 text-muted">
          <span className="min-w-0 flex-1">Gets the sound of your recordings, charges your account</span>
          <span className="shrink-0">No download</span>
        </span>
      </span>
    </label>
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
  const online = useOnlineLook();
  const on = !!online?.on;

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
    if ((downloaded || on) && !done) useSetup.getState().finishStep("captions");
  }, [downloaded, on, done]);

  useDownloadFocus(running, STOP, job?.status);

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
  // With Detect automatically it is the computer's language, which the first download gets ready for.
  const name = languageName(setup.language);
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
      ? `You picked this model. Pick ${label(setup.automatic)} to let Nuzky choose again.`
      : model === setup.recommended
        ? null
        : "Nuzky uses the most accurate model you have downloaded.";
  const pick = async (id: string) => {
    setRemoved(null);
    await pickModel(id);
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
  const removeRetired = async () => {
    setError(null);
    try {
      await api.removeSpeechModel(RETIRED_MODEL);
      keep(await readSetup(language));
      setRemoved("The file of Fast is deleted.");
      document.querySelector<HTMLElement>("input[name=captions-model]:checked")?.focus();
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
            setup.language === "auto"
              ? "Cuts between words are the most exact in Czech and English."
              : language === "auto"
                ? `Nuzky hears what each video is spoken in, and goes with ${name} when it can't tell.`
                : setup.wordTimingMb === null
                  ? `In ${name}, a cut between words can land slightly off.`
                  : undefined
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
            const chosen = !on && m.id === model;
            const facts = setup.models.find((s) => s.id === m.id)!;
            const partial = !m.downloaded && facts.missingMb < m.sizeMb;
            const removable = manage && (m.downloaded || partial);
            return (
              <div key={m.id} className="relative">
                <label
                  title={lock ?? busy ?? undefined}
                  className={`${CARD} ${cardLook(chosen)}`}
                >
                  <Dot on={chosen} value={m.id} blocked={!!(lock ?? busy)} onPick={() => void pick(m.id)} />
                  <span className="min-w-0 flex-1">
                    <span className="flex items-baseline gap-2 leading-5">
                      <span className="text-[13px] font-medium text-fg">{m.label}</span>
                      {m.id === setup.recommended && <span className="text-[12px] font-medium text-fg/70">Recommended</span>}
                      <span className="tabular ml-auto text-[12px] text-muted">{m.sizeMb} MB</span>
                    </span>
                    {manage && <span className="tabular mb-0.5 block text-[12px] leading-4 text-fg/85 empty:hidden">{wholeNote(facts, setup.language)}</span>}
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
          <OnlineChoice online={online} language={setup.language} blocked={lock ?? busy} manage={manage} />
        </div>
        {manage && !on && chosen && <p className="text-[12px] text-muted">{chosen}</p>}
        {manage && setup.retiredMb !== null && (
          <div className="flex items-center gap-3" data-retired-model>
            <p className="tabular min-w-0 flex-1 text-[12px] text-muted">Nuzky no longer uses the model Fast. Its file takes {setup.retiredMb} MB.</p>
            <Button disabled={!!(lock ?? busy)} disabledReason={lock ?? busy ?? undefined} onClick={() => void removeRetired()} className="shrink-0">
              Delete the file
            </Button>
          </div>
        )}
        {setup.cardFailed ? (
          <div className="flex items-center gap-3">
            <p className="min-w-0 flex-1 text-[12px] text-muted">
              The graphics card closed Nuzky, so the slower processor recognises speech now. Update its driver before you use the card again.
            </p>
            <Button disabled={!!(lock ?? busy)} disabledReason={lock ?? busy ?? undefined} onClick={() => void returnToCard()} className="shrink-0">
              Use the graphics card
            </Button>
          </div>
        ) : (
          (!setup.gpu || setup.smallCard) && (
            <p className="text-[12px] text-muted">{slowly(setup, name)}</p>
          )
        )}
      </div>
      {running ? (
        <StepDownload className="mt-3" text={job.phase ?? "Starting"} label="Downloading the speech model" progress={job.progress} stop={STOP} onStop={() => void api.cancelJob(JOB)} />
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
      ) : missing > 0 && !on ? (
        <p className="tabular mt-3 text-[12px] text-muted">Download gets {contents}.</p>
      ) : null}
      {/* A stop while the last file was checked leaves nothing to fetch, only to install. */}
      {!running && !on && (missing > 0 || !downloaded) && (
        <StepActions>
          <Button pill variant={done || quiet ? "secondary" : "primary"} onClick={download}>
            {again === "failed" ? "Try again" : again === "cancelled" ? "Resume download" : missing > 0 ? `Download ${missing} MB` : "Download"}
          </Button>
        </StepActions>
      )}
    </div>
  );
}
