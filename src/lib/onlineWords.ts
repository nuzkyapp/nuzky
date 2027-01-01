/** What both apps say about transcribing with ElevenLabs. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import { formatDuration } from "./time";
import { languageName } from "./transcript";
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
  short.made ? "This transcript may have many wrong words" : `This ${device} is weak in ${languageName(short.language)}`;

/** Why ElevenLabs is worth it here: what this device gets wrong, as Nuzky measured, and ElevenLabs by its own numbers. */
export const offerText = (short: FallsShort, device: Device) =>
  `Nuzky gets about ${Math.round(short.wordsWrong)} of 100 ${languageName(short.language)} words wrong on this ${device}.${short.excellentThere ? " ElevenLabs says it gets 5 or fewer wrong." : ""}`;

export const WITHOUT_REASON = "ElevenLabs recognises speech on its own servers, in over 90 languages.";
export const SENT = "The sound of your recordings, never the picture or library music";
export const PAID = "Your ElevenLabs account, about $0.20 for an hour of sound, silence too";
export const FREE_ACCOUNT = "A free ElevenLabs account covers a few hours.";
export const STANDING = (where: string) => `From then on Nuzky transcribes there without asking again and always shows the price. Change it back any time under ${where}.`;

/** What a transcript costs now, for the line by the button that starts it. */
export const priceLine = ({ missing }: OnlineSpeech) =>
  missing.durationUs > 0 ? `${about(missing.price)} for ${formatDuration(missing.durationUs)} of sound` : "Already transcribed, so nothing is sent";

/** Nobody should think that stopping took back what was sent, or that it has to be paid for again. */
export const STOPPED = "Stopped. ElevenLabs already has the sound and charges for it. Transcribe again to get the words without paying twice.";
/** Whether a job in this phase has sent everything. */
export const isCharged = (phase: string | null | undefined) => !!phase?.startsWith("ElevenLabs is transcribing");
