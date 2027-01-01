/** What both apps say about transcribing with ElevenLabs. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import { formatDuration } from "./time";
import { countedIn, languageName } from "./transcript";
import type { FallsShort, OnlineSpeech } from "./types";

/** What stands for ElevenLabs where a speech model is named, as `MODEL` in crates/mcp/src/online_speech.rs. */
export const ELEVENLABS = "elevenlabs";

export type Device = "computer" | "phone";

/** A price in US dollars as the apps say it before something is made: "About 1¢", "About $3.10". */
export function about(dollars: number) {
  const cents = Math.max(1, Math.ceil(dollars * 100 - 1e-6));
  return cents < 100 ? `About ${cents}¢` : `About $${(cents / 100).toFixed(2)}`;
}

export const offerTitle = (short: FallsShort, device: Device) =>
  short.made ? "This transcript may have many wrong words" : `${short.better ? short.model : `This ${device}`} is weak in ${languageName(short.language)}`;

const wrong = (n: number) => Math.round(n);

/** Why ElevenLabs is worth it here: what the model used gets wrong and what a better one on this device would, as Nuzky
 * measured, and ElevenLabs by its own numbers. */
export function offerText({ model, language, wordsWrong, better, excellentThere }: FallsShort, device: Device) {
  const here = better ? "" : `, the best model this ${device} can run,`;
  return [
    `${model}${here} gets about ${wrong(wordsWrong)} of 100 ${languageName(language)} ${countedIn(language)} wrong.`,
    better && `${better.name} gets ${wrong(better.wordsWrong)}, but is much slower on this ${device}.`,
    excellentThere && "ElevenLabs says it gets 5 or fewer wrong.",
  ]
    .filter(Boolean)
    .join(" ");
}

export const WITHOUT_REASON = "ElevenLabs recognises speech on its own servers, in over 90 languages.";
export const SENT = "Only the sound of your recordings, never the picture or library music";
export const PAID = "Your ElevenLabs account, about $0.20 for an hour of sound. Silent parts count too.";
export const KEY = "Nuzky connects with an API key, a code you copy from your ElevenLabs account. A free account covers a few hours.";
export const REMADE = "Your captions are made again. Ones you changed by hand go back to what was said.";
export const STANDING = (button: string, where: string) => `Once you choose ${button}, Nuzky transcribes there without asking again and always shows the price. Change it back any time under ${where}.`;

/** What a transcript costs now, for the line by the button that starts it. */
export function priceLine({ missing, awaited }: OnlineSpeech): string {
  const sent = awaited.durationUs > 0;
  if (missing.durationUs > 0) return `${about(missing.price)} for ${formatDuration(missing.durationUs)} of sound${sent ? ", the rest is sent already" : ""}`;
  return sent ? `Sent already and charged once, ${about(awaited.price).toLowerCase()}` : "Already transcribed, so nothing is sent";
}

/** The words there are from this device, though ElevenLabs recognises speech now. */
export const isOld = ({ on, missing, again, awaited }: OnlineSpeech) => on && missing.durationUs === 0 && awaited.durationUs === 0 && again.durationUs > 0;
export const againLabel = ({ again }: OnlineSpeech) => `Transcribe with ElevenLabs, ${about(again.price).toLowerCase()}`;

/** Nobody should think that stopping took back what was sent, or that it has to be paid for again. */
export const STOPPED = "Stopped. ElevenLabs already has the sound it was sent and charges for it. Keep Nuzky open and start again to get those words at no extra cost.";
/** The phases of a job that ElevenLabs does, as crates/core/src/online_speech.rs names them, each followed by the price. */
const WAITING = "ElevenLabs transcribes";
const PHASES = [WAITING, "Preparing sound", "Sending sound"];
/** Whether a job in this phase has sent everything. */
export const isCharged = (phase: string | null | undefined) => !!phase?.startsWith(WAITING);
/** Whether ElevenLabs does a job in this phase, or gets its sound; the phase then names the price. */
export const isOnline = (phase: string | null | undefined) => PHASES.some((online) => phase?.startsWith(online));
