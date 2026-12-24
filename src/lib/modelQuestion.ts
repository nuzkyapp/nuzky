import type { ModelKind } from "./types";

/** What each model is called, and why an agent needs it and where it runs. */
export const MODELS: Record<ModelKind, { name: string; need: string }> = {
  speech: { name: "the speech model", need: "The AI needs to know what is said in your video. Nuzky recognises speech on this computer with a speech model" },
  vision: { name: "the face and person models", need: "The AI needs them to find faces and cut out the person, for covers, reframing and backgrounds. They run on this computer" },
  scene: { name: "the scene model", need: "The AI needs it to see what is in your clips and to follow what you name in them. It runs on this computer" },
  separation: { name: "the voice separation model", need: "The AI needs it to split the voice from the music or noise behind it. It runs on this computer" },
  enhance: { name: "the enhancing model", need: "The AI needs it to make small or old footage sharper and larger. It runs on this computer" },
  object: { name: "the object model", need: "The AI needs it to cut an object out of your clip. It runs on this computer" },
  voice: { name: "a voice", need: "The AI needs it to read a commentary aloud. The voice speaks on this computer" },
};

/** Why the agent needs the model, for the AI panel's card, whose button says the size. */
export const questionNeed = (kind: ModelKind) => `${MODELS[kind].need}, a one-time download.`;
