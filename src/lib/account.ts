import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { paneShown } from "./settings";
import { useEditor } from "./store";
import { useWelcome } from "./welcome";
import type { AccountProvider, AccountStatus, SignInOptions, SyncStatus } from "./types";

/**
 * The optional Nuzky account as Settings › Account shows it. The backend keeps the tokens; this knows
 * only who is signed in. A sign-in goes on while Settings is closed and reports in a toast then.
 */
type Account = {
  /** Null until the first check answers. */
  status: AccountStatus | null;
  checking: boolean;
  action: "signingIn" | "signingOut" | null;
  /** What the browser signs in with while `action` is `signingIn`. */
  provider: AccountProvider | null;
  /** What went wrong last, in plain words. */
  error: string | null;
  /** How syncing Your style and caption styles goes; null until the backend answers. */
  sync: SyncStatus | null;
  /** The other ways to sign in the server offers; null until it answers. */
  options: SignInOptions | null;
};

export const useAccount = create<Account>(() => ({
  status: null,
  checking: false,
  action: null,
  provider: null,
  error: null,
  sync: null,
  options: null,
}));

/** The account's words for what the shared sign-in code reports; the rest reads as anywhere else. */
const WORDS: Record<string, string> = {
  SIGN_IN_DENIED: "Signing in was cancelled in the browser. Choose how to sign in to try again.",
  SIGN_IN_TIMEOUT: "Nuzky stopped waiting for the browser after 5 minutes. Sign in again when you're ready.",
  KEYCHAIN_UNAVAILABLE:
    "Nuzky keeps your sign-in in the system keychain and couldn't use it. Allow Nuzky when the system asks. On Linux, start GNOME Keyring or KWallet, then restart Nuzky.",
};

const accountError = (text: string) => WORDS[/\b([A-Z][A-Z_]{3,}):/.exec(text)?.[1] ?? ""] ?? plainError(text);

let asking = false;

/** Asks once which other ways to sign in there are; without an answer Apple is left out. */
export async function loadOptions() {
  if (asking || useAccount.getState().options) return;
  asking = true;
  try {
    useAccount.setState({ options: await api.accountOptions() });
  } catch {
    // The next time the buttons show asks again.
  } finally {
    asking = false;
  }
}

/** Each sign-in's number; a later one, or Cancel, makes an earlier one's answer stale. */
let attempt = 0;

const shown = () => paneShown("account") || useWelcome.getState().open;

let checking: Promise<void> | null = null;

/** One check at a time: a renewal rotates the refresh token, so a second one at once would use a spent token. */
export function check(renew = true) {
  checking ??= checkNow(renew).finally(() => (checking = null));
  return checking;
}

async function checkNow(renew: boolean) {
  useAccount.setState({ checking: true });
  try {
    useAccount.setState({ status: await api.accountStatus(renew) });
  } catch (e) {
    useAccount.setState({ error: accountError(errorText(e)) });
  } finally {
    useAccount.setState({ checking: false });
  }
}

export async function signIn(provider: AccountProvider, anotherAccount = false) {
  const mine = ++attempt;
  useAccount.setState({ action: "signingIn", provider, error: null });
  try {
    const status = await api.accountSignIn(provider, anotherAccount);
    // Cancelled too late to stop it: the sign-in happened, so Settings shows what is stored now.
    if (mine !== attempt) return void check(false);
    useAccount.setState({ status, action: null });
    if (!shown() && status.state === "signedIn")
      useEditor.getState().toast({
        kind: "success",
        text: `Signed in to Nuzky as ${status.email}.`,
      });
  } catch (e) {
    if (mine !== attempt) return;
    const text = errorText(e);
    useAccount.setState({
      action: null,
      error: text.startsWith("CANCELLED") ? null : accountError(text),
    });
    if (!shown() && !text.startsWith("CANCELLED")) useEditor.getState().toast({ kind: "error", text: accountError(text) });
  }
}

export function cancelSignIn() {
  attempt++;
  useAccount.setState({ action: null });
  void api.accountCancelSignIn();
}

export async function signOut() {
  useAccount.setState({ action: "signingOut", error: null });
  try {
    useAccount.setState({ status: await api.accountSignOut() });
  } catch (e) {
    useAccount.setState({ error: accountError(errorText(e)) });
  } finally {
    // A sign-in started meanwhile keeps its own state.
    if (useAccount.getState().action === "signingOut") useAccount.setState({ action: null });
  }
}

export async function manage() {
  useAccount.setState({ error: null });
  try {
    await api.accountManage();
  } catch (e) {
    useAccount.setState({ error: accountError(errorText(e)) });
  }
}

export function syncNow() {
  useAccount.setState({ sync: { ...(useAccount.getState().sync ?? { syncedMs: null, error: null }), syncing: true } });
  void api.syncNow();
}

/** The letter in the account's circle: the name's first, else the email's. */
export const initial = (status: Extract<AccountStatus, { state: "signedIn" }>) => [...(status.name || status.email).trim()][0]?.toUpperCase() ?? "";

/** The account signed in with no picture shown, by its email. */
const withoutPicture = () => {
  const { status } = useAccount.getState();
  return status?.state === "signedIn" && !status.picture ? status.email : null;
};

/** Syncing renews the sign-in, which can bring the account's picture. */
async function lookForPicture() {
  if (withoutPicture() === null) return;
  const status = await api.accountStatus(false).catch(() => null);
  // Somebody may have signed out or in to another account meanwhile.
  if (status?.state === "signedIn" && status.picture && withoutPicture() === status.email) useAccount.setState({ status });
}

// The rail shows who is signed in, so it reads what is stored, without the network.
void check(false);
void listen<SyncStatus>("sync-changed", (e) => {
  useAccount.setState({ sync: e.payload });
  if (!e.payload.syncing) void lookForPicture();
});
void api.syncStatus().then((sync) => useAccount.setState({ sync }), () => {});
