import { useEffect, useRef, useState } from "react";
import { api, errorText, plainError } from "../lib/api";
import { usePreview } from "../lib/preview";
import { useSpeech } from "../lib/speech";
import { languageName } from "../lib/transcript";
import { useEditor } from "../lib/store";
import type { ModelKind, ModelQuestion } from "../lib/types";
import { Button, trapTab } from "./ui";

const ofSize = (mb: number | null) => (mb === null ? "" : ` of ${mb} MB`);

export const MODEL_QUESTION: Record<ModelKind, { title: string; text: (mb: number | null, spoken?: string) => string }> = {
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
};

/** The label of the download of the face and person models an agent asked for (src-tauri/src/model_question.rs). */
export const AGENT_VISION_MODELS = "Face and person models";

const QUESTION = { speech: "speechModelQuestion", vision: "visionModelQuestion", scene: "sceneModelQuestion" } as const;
const question = (kind: ModelKind) => QUESTION[kind];
/** The job of the download the user agreed to, as src-tauri/src/model_question.rs names it. */
const DOWNLOAD = { vision: ["visionModelJob", "vision-models"], scene: ["sceneModelJob", "scene-model"] } as const;

/** Answers what an agent's job waits for; for the speech model, Download gets `model`. */
export function answerModelQuestion(kind: ModelKind, download: boolean, model?: string) {
  const asked = useEditor.getState()[question(kind)];
  if (!asked) return;
  const job = kind !== "speech" && download ? { [DOWNLOAD[kind][0]]: `${DOWNLOAD[kind][1]}:${asked.id}` } : {};
  useEditor.setState({ [question(kind)]: null, ...job });
  api.answerModelQuestion(asked.id, download, model).catch((e) => useEditor.getState().toast({ kind: "error", text: plainError(errorText(e)) }));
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

/** Asks whether to download a model an agent needs; the agent waits for the answer. The editor's AI panel asks for the face and person models and the scene model itself while it is on screen. */
export function ModelQuestionDialog({ kind }: { kind: ModelKind }) {
  // The editor stays behind the home screen with its panel, and the full screen preview hides the panel.
  const full = usePreview((s) => s.full);
  const pending = useEditor((s) => (kind !== "speech" && s.aiChats > 0 && s.view === "editor" && !full ? null : s[question(kind)]));
  const speech = useSpeechQuestion(kind === "speech" ? pending : null);
  const asked: (ModelQuestion & { spoken?: string }) | null = kind === "speech" ? speech : pending;
  // What it asked stays while it closes, so it fades out whole.
  const [shown, setShown] = useState(asked);
  if (asked && asked !== shown) setShown(asked);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    // Closing, also when the agent no longer waits, gives focus back to where it was.
    if (!asked) return void (d.open && d.close());
    if (d.open) return;
    d.showModal();
    // It opens unasked, so the dialog takes focus rather than a button: a Space typed meanwhile starts nothing.
    d.focus();
  }, [asked]);
  const answer = (download: boolean) => void answerModelQuestion(kind, download, speech?.model);
  return (
    <dialog
      data-exit
      ref={dialog}
      tabIndex={-1}
      aria-labelledby={`${kind}-model-title`}
      aria-describedby={`${kind}-model-text`}
      onCancel={(e) => {
        e.preventDefault();
        answer(false);
      }}
      onKeyDown={(e) => {
        // The editor's keys (Space plays, Delete removes) wait until it is answered.
        e.stopPropagation();
        if (e.key === "Enter" && e.target === e.currentTarget) answer(true);
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto w-[440px] rounded-[20px] p-6 text-fg outline-none backdrop:bg-black/45"
    >
      {shown && (
        <>
          <h2 id={`${kind}-model-title`} className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
            {MODEL_QUESTION[kind].title}
          </h2>
          <p id={`${kind}-model-text`} className="mt-2 text-[13px] text-fg/85">
            {MODEL_QUESTION[kind].text(shown.sizeMb, shown.spoken)}
          </p>
          <div className="mt-6 flex justify-end gap-2">
            <Button pill onClick={() => answer(false)}>
              Not now
            </Button>
            <Button pill variant="primary" onClick={() => answer(true)}>
              Download
            </Button>
          </div>
        </>
      )}
    </dialog>
  );
}
