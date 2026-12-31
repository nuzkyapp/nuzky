import type { ModelKind } from "./types";

/** What each model is called, and why an agent needs it. */
export const MODELS: Record<ModelKind, { name: string; need: string }> = {
  speech: { name: "the speech model", need: "The AI needs it to know what is said in your video" },
  vision: { name: "the face and person models", need: "The AI needs them to find faces and cut out the person" },
  scene: { name: "the scene model", need: "The AI needs it to see what is in your clips" },
  separation: { name: "the voice separation model", need: "The AI needs it to split the voice from the sound behind it" },
  enhance: { name: "the enhancing model", need: "The AI needs it to make footage sharper and larger" },
  object: { name: "the object model", need: "The AI needs it to cut an object out of your clip" },
  voice: { name: "a voice", need: "The AI needs it to read a commentary aloud" },
};

/** Why the agent needs the model, for the AI panel's card, whose button says the size. */
export const questionNeed = (kind: ModelKind) => `${MODELS[kind].need}. Runs on this computer after a one-time download.`;
