import { create } from "zustand";
import { api, errorText } from "./api";
import { loadVoices, refreshOnlineVoices } from "./readAloud";
import type { ElevenLabsAccount } from "./types";

/** The user's ElevenLabs account; `undefined` until it was looked for, null when none is connected. */
export const useElevenLabs = create<{ account: ElevenLabsAccount | null | undefined; connecting: boolean; error: string | null }>(() => ({
  account: undefined,
  connecting: false,
  error: null,
}));

let looks = 0;

/** Looks up the account and its credits again. A key ElevenLabs no longer takes says so. */
export async function loadElevenLabs() {
  const look = ++looks;
  try {
    const account = await api.elevenLabsAccount();
    if (look === looks) useElevenLabs.setState({ account, error: null });
  } catch (e) {
    if (look === looks) useElevenLabs.setState({ account: null, error: errorText(e) });
  }
}

/** Connects with an API key; answers whether ElevenLabs took it. */
export async function connectElevenLabs(key: string) {
  if (useElevenLabs.getState().connecting) return false;
  useElevenLabs.setState({ connecting: true, error: null });
  try {
    const account = await api.elevenLabsConnect(key);
    looks++;
    useElevenLabs.setState({ account });
    void refreshOnlineVoices(true);
    return true;
  } catch (e) {
    useElevenLabs.setState({ error: errorText(e) });
    return false;
  } finally {
    useElevenLabs.setState({ connecting: false });
  }
}

export async function disconnectElevenLabs() {
  try {
    await api.elevenLabsDisconnect();
    looks++;
    useElevenLabs.setState({ account: null, error: null });
    void loadVoices();
  } catch (e) {
    useElevenLabs.setState({ error: errorText(e) });
  }
}

/** A price in US dollars as the app says it before something is made: "About 1¢", "About $3.10". */
export function about(dollars: number) {
  const cents = Math.max(1, Math.ceil(dollars * 100 - 1e-6));
  return cents < 100 ? `About ${cents}¢` : `About $${(cents / 100).toFixed(2)}`;
}
