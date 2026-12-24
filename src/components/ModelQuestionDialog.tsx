import { useEffect, useRef, useState } from "react";
import { api, errorText, plainError } from "../lib/api";
import { usePreview } from "../lib/preview";
import { useSpeech } from "../lib/speech";
import { languageName } from "../lib/transcript";
import { aboutTime, answerEnhance, useEnhance } from "../lib/enhance";
import { answerSplitSound, useSplitSound } from "../lib/splitSound";
import { useEditor } from "../lib/store";
import { answerVoice, useReadAloud } from "../lib/readAloud";
import type { ModelKind, ModelQuestion, VoiceInfo } from "../lib/types";
import { formatBytes } from "./settings/parts";
import { Button, Checkbox, trapTab } from "./ui";
import { VoiceDetails } from "./VoiceTerms";

const ofSize = (mb: number | null) => (mb === null ? "" : ` of ${formatBytes(mb * 1e6)}`);

export const questionTitle = (kind: ModelKind, asked: ModelQuestion | null) => (asked?.voice?.natural ? "Download the natural voices?" : asked?.voice ? `Download the voice ${asked.voice.name}?` : MODEL_QUESTION[kind].title);

/** What an agent's question says: of a voice, whose it is and what it is to read. */
const questionText = (kind: ModelKind, asked: ModelQuestion & { spoken?: string }) =>
  asked.voice
    ? `The AI wants ${asked.voice.name} to read a commentary in ${asked.voice.speaks.split(" (")[0]}. The voice speaks on this computer, a one-time download${ofSize(asked.sizeMb)}. Once it is downloaded, the AI goes on by itself; with Not now, it goes on without a voice.`
    : MODEL_QUESTION[kind].text(asked.sizeMb, asked.spoken);

const MODEL_QUESTION: Record<ModelKind, { title: string; text: (mb: number | null, spoken?: string) => string }> = {
  speech: {
    title: "Download the speech model?",
    text: (mb, spoken) =>
      `The AI needs to know what is said in your video. Nuzky recognises speech on this computer with a speech model, a one-time download${ofSize(mb)}${spoken ? ` for ${spoken} speech` : ""}. Once it is downloaded, the AI goes on by itself; with Not now, it goes on without a transcript.`,
  },
  vision: {
    title: "Download the face and person models?",
    text: (mb) =>
      `The AI needs them to find faces and cut out the person, for covers, reframing and backgrounds. They run on this computer, a one-time download${ofSize(mb)}. Once they are downloaded, the AI goes on by itself; with Not now, it goes on without them.`,
  },
  scene: {
    title: "Download the scene model?",
    text: (mb) =>
      `The AI needs it to see what is in your clips and to follow what you name in them. It runs on this computer, a one-time download${ofSize(mb)}. Once it is downloaded, the AI goes on by itself; with Not now, it goes on without it.`,
  },
  separation: {
    title: "Download the voice separation model?",
    text: (mb) =>
      `The AI needs it to split the voice from the music or noise behind it. It runs on this computer, a one-time download${ofSize(mb)}. Once it is downloaded, the AI goes on by itself; with Not now, it goes on without it.`,
  },
  enhance: {
    title: "Download the enhancing model?",
    text: (mb) =>
      `The AI needs it to make small or old footage sharper and larger. It runs on this computer, a one-time download${ofSize(mb)}. Once it is downloaded, the AI goes on by itself; with Not now, it goes on without it.`,
  },
  object: {
    title: "Download the object model?",
    text: (mb) =>
      `The AI needs it to cut an object out of your clip. It runs on this computer, a one-time download${ofSize(mb)}. Once it is downloaded, the AI goes on by itself; with Not now, it goes on without it.`,
  },
  voice: {
    title: "Download a voice?",
    text: (mb) =>
      `The AI needs it to read a commentary aloud. The voice speaks on this computer, a one-time download${ofSize(mb)}. Once it is downloaded, the AI goes on by itself; with Not now, it goes on without it.`,
  },
};

/** The label of the download of the face and person models an agent asked for (src-tauri/src/model_question.rs). */
export const AGENT_VISION_MODELS = "Face and person models";

const QUESTION = { speech: "speechModelQuestion", vision: "visionModelQuestion", scene: "sceneModelQuestion", separation: "separationModelQuestion", enhance: "enhanceModelQuestion", object: "objectModelQuestion", voice: "voiceModelQuestion" } as const;
const question = (kind: ModelKind) => QUESTION[kind];
/** The job of the download the user agreed to, as src-tauri/src/model_question.rs names it. */
const DOWNLOAD = { vision: ["visionModelJob", "vision-models"], scene: ["sceneModelJob", "scene-model"], separation: ["separationModelJob", "separation-model"], enhance: ["enhanceModelJob", "enhance-model"], object: ["objectModelJob", "object-model"], voice: ["voiceModelJob", "voice-model"] } as const;

/** Answers what an agent's job waits for; for the speech model, Download gets `model`. */
export async function answerModelQuestion(kind: ModelKind, download: boolean, model?: string) {
  const asked = useEditor.getState()[question(kind)];
  if (!asked) return;
  const job = kind !== "speech" && download ? { [DOWNLOAD[kind][0]]: `${DOWNLOAD[kind][1]}:${asked.voice?.id ?? asked.id}` } : {};
  try {
    if (download && asked.voice?.terms) await api.agreeToVoiceTerms(asked.voice.id);
    useEditor.setState({ [question(kind)]: null, ...job });
    await api.answerModelQuestion(asked.id, download, model);
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) });
  }
}

/**
 * The speech model question with the model its Download gets, the one Captions and Transcript use, and the size of all
 * the first transcript downloads in the spoken language it names: that model, the voice detector and the language's word
 * timing model, which the transcript gets itself for the language it hears. Null until known.
 */
function useSpeechQuestion(question: ModelQuestion | null) {
  const [known, setKnown] = useState<(ModelQuestion & { model: string; spoken?: string }) | null>(null);
  useEffect(() => {
    if (!question) return;
    const { model, language } = useSpeech.getState();
    let live = true;
    api.speechSetup(language).then(
      (s) => {
        const sizeMb = (s.models.find((m) => m.id === model)?.missingMb ?? 0) + s.voiceDetectorMissingMb + s.wordTimingMissingMb;
        const spoken = language === "auto" ? undefined : languageName(language);
        if (live) setKnown({ ...question, model, sizeMb, spoken });
      },
      () => live && setKnown({ ...question, model }),
    );
    return () => {
      live = false;
    };
  }, [question]);
  return known && known.id === question?.id ? known : null;
}

/** Asks whether to download a model an agent needs; the agent waits for the answer. The editor's AI panel asks for the others than the speech model itself while it is on screen, but for a voice whose terms would not fit there. */
export function ModelQuestionDialog({ kind }: { kind: ModelKind }) {
  // The editor stays behind the home screen with its panel, and the full screen preview hides the panel.
  const full = usePreview((s) => s.full);
  const pending = useEditor((s) => (kind !== "speech" && s.aiChats > 0 && s.view === "editor" && !full && !s[question(kind)]?.voice?.terms ? null : s[question(kind)]));
  const speech = useSpeechQuestion(kind === "speech" ? pending : null);
  const asked: (ModelQuestion & { spoken?: string }) | null = kind === "speech" ? speech : pending;
  const answer = (download: boolean) => void answerModelQuestion(kind, download, speech?.model);
  return <DownloadDialog name={kind} asked={asked && { key: asked.id, title: questionTitle(kind, asked), text: questionText(kind, asked), voice: asked.voice }} onAnswer={answer} />;
}

/** Asks before an optional voice is downloaded, from the voiceover panel or Settings. */
export function VoiceDialog() {
  const asking = useReadAloud((s) => s.asking);
  const text = asking && {
    key: asking.id,
    voice: asking,
    title: asking.natural ? "Download the natural voices?" : `Download the voice ${asking.name}?`,
    text: `${asking.natural ? `${asking.name} and the other natural voices read` : `${asking.name} reads ${asking.speaks}`} on this computer, so your text stays here. It is a one-time download of ${formatBytes(asking.downloadMb * 1e6)}, and Settings › Models removes ${asking.natural ? "them" : "it"} again.`,
  };
  return <DownloadDialog name="choose-voice" asked={text} onAnswer={answerVoice} />;
}

/** Asks for the model of Split voice and background the first time the user splits a sound. */
export function SplitSoundDialog() {
  const asking = useSplitSound((s) => s.asking);
  const text = asking && {
    key: asking.clipIds.join(),
    title: "Download the voice separation model?",
    text: `Nuzky finds the voice with it on this computer, so your sound stays here. It is a one-time download of ${asking.sizeMb} MB. The sound splits as soon as it is downloaded.`,
  };
  return <DownloadDialog name="split-sound" asked={text} onAnswer={answerSplitSound} />;
}

/** Asks for the model of Enhance the first time the user turns it on. */
export function EnhanceModelDialog() {
  const asking = useEnhance((s) => s.asking);
  const text = asking && {
    key: asking.clipIds.join(),
    title: "Download the enhancing model?",
    text: `Nuzky sharpens and enlarges with it on this computer, so your footage stays here. It is a one-time download of ${asking.sizeMb} MB. Enhancing starts as soon as it is downloaded${asking.seconds > 0 ? ` and takes about ${aboutTime(asking.seconds)}` : ""}.`,
  };
  return <DownloadDialog name="enhance-clip" asked={text} onAnswer={answerEnhance} />;
}

/** What a dialog asks to download; of a voice also what to know of it first. */
type Asked = { key: string; title: string; text: string; voice?: VoiceInfo | null };

/** A question whether to download a model, open while `asked` says one. One with terms waits until they are agreed to. */
function DownloadDialog({ name, asked, onAnswer }: { name: string; asked: Asked | null; onAnswer: (download: boolean) => void }) {
  // What it asked stays while it closes, so it fades out whole.
  const [shown, setShown] = useState(asked);
  if (asked && (asked.key !== shown?.key || asked.text !== shown.text)) setShown(asked);
  const dialog = useRef<HTMLDialogElement>(null);
  const open = !!asked;
  const [agreed, setAgreed] = useState(false);
  const blocked = shown?.voice?.terms && !agreed ? "Agree to the terms of this voice first" : null;
  // Another opening asks anew.
  useEffect(() => setAgreed(false), [open, asked?.key]);
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    // Closing, also when the agent no longer waits, gives focus back to where it was.
    if (!open) return void (d.open && d.close());
    if (d.open) return;
    d.showModal();
    // An agent's opens unasked, so the dialog takes focus rather than a button: a Space typed meanwhile starts nothing.
    d.focus();
  }, [open]);
  return (
    <dialog
      data-exit
      ref={dialog}
      tabIndex={-1}
      aria-labelledby={`${name}-model-title`}
      aria-describedby={`${name}-model-text`}
      onCancel={(e) => {
        e.preventDefault();
        onAnswer(false);
      }}
      onKeyDown={(e) => {
        // The editor's keys (Space plays, Delete removes) wait until it is answered.
        e.stopPropagation();
        if (e.key === "Enter" && e.target === e.currentTarget) {
          // Closing gives the focus back at once, and the same Enter would press the button it returns to.
          e.preventDefault();
          if (!blocked) onAnswer(true);
        }
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto max-h-[calc(100vh-48px)] w-[440px] flex-col rounded-[20px] p-6 text-fg open:flex outline-none backdrop:bg-black/45"
    >
      {shown && (
        <>
          <h2 id={`${name}-model-title`} className="shrink-0 text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
            {shown.title}
          </h2>
          <div className="-mx-6 min-h-0 overflow-y-auto px-6 text-[13px] text-fg/85">
            <p id={`${name}-model-text`} className="mt-2">
              {shown.text}
            </p>
            {shown.voice && <VoiceDetails voice={shown.voice} />}
          </div>
          {shown.voice?.terms && (
            <div className="mt-3 shrink-0">
              <Checkbox label="I agree to these terms" checked={agreed} onChange={setAgreed} />
            </div>
          )}
          <div className="mt-6 flex shrink-0 justify-end gap-2">
            <Button pill onClick={() => onAnswer(false)}>
              Not now
            </Button>
            <Button pill variant="primary" disabled={!!blocked} disabledReason={blocked ?? undefined} onClick={() => onAnswer(true)}>
              Download
            </Button>
          </div>
        </>
      )}
    </dialog>
  );
}
