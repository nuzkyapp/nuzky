import { useEffect, useRef, useState } from "react";
import { AlertCircle, AlertTriangle, ArrowUpRight, Check, Laptop, Loader2, Mail, Plus, QrCode, RefreshCw, Scissors, Smartphone, UserRound, Users } from "lucide-react";
import { cancelSignIn, check, loadOptions, manage, signIn, signOut, syncNow, useAccount } from "../../lib/account";
import { openHistory } from "../../lib/history";
import { syncedLabel } from "../../lib/revisions";
import type { AccountStatus } from "../../lib/types";
import { useNearby } from "../../lib/nearby";
import { openPhone } from "../../lib/remote";
import { THIS_COMPUTER } from "../../lib/system";
import { when } from "../../lib/time";
import { plural } from "../../lib/beatText";
import { closeSettings } from "../../lib/settings";
import { openNewTeam, teamSize } from "../../lib/teamHome";
import { openTeamHome, teamsOffered, useTeams } from "../../lib/teams";
import { AppleLogo } from "../AppleLogo";
import { GoogleLogo } from "../GoogleLogo";
import { Avatar } from "../Avatar";
import { Button } from "../ui";
import { TeamMark } from "../team/TeamMark";
import { Group, Item, ROW } from "./parts";

const CARD = "rounded-[10px] border border-white/[.05] bg-white/[.024]";

/** Google's own Sign in with Google button in its dark format, as Google's branding guidelines ask. */
export function GoogleButton({ first, size = "h-10 w-[236px] text-[14px]" }: { first?: boolean; size?: string }) {
  return (
    <button
      type="button"
      data-autofocus={first || undefined}
      onClick={() => void signIn("google")}
      className={`inline-flex ${size} max-w-full shrink-0 items-center justify-center gap-2.5 rounded-full bg-[#131314] pr-4 pl-3 font-medium text-[#e3e3e3] shadow-[inset_0_0_0_1px_#8e918f] transition-colors duration-[120ms] ease-out hover:bg-[#1f1f20] active:brightness-90`}
    >
      <GoogleLogo />
      Continue with Google
    </button>
  );
}

/** Apple's own button in white, for dark backgrounds. */
function AppleButton({ size = "h-10 w-[236px] text-[14px]" }: { size?: string }) {
  return (
    <button
      type="button"
      data-autofocus
      onClick={() => void signIn("apple")}
      className={`inline-flex ${size} max-w-full shrink-0 items-center justify-center gap-2 rounded-full bg-white pr-4 pl-3 font-medium text-black transition-[filter] duration-[120ms] ease-out hover:brightness-95 active:brightness-90`}
    >
      <AppleLogo />
      Continue with Apple
    </button>
  );
}

/** Apple once the account server offers it, Google and email. One `size` for all: Apple's button may never be smaller than the others. */
export function SignInButtons({ size = "h-10 w-[236px] text-[14px]", row = false }: { size?: string; row?: boolean }) {
  const apple = useAccount((s) => !!s.options?.apple);
  useEffect(() => void loadOptions(), []);
  return (
    <div className={row ? "flex flex-wrap gap-2" : "flex flex-col items-start gap-2.5"}>
      {apple && <AppleButton size={size} />}
      <GoogleButton first={!apple} size={size} />
      <Button pill onClick={() => void signIn("email")} className={`${size} max-w-full`}>
        <Mail size={15} />
        Continue with email
      </Button>
    </div>
  );
}

/** The row while the browser signs in; `main` gives Cancel the focus of the main action. */
export function Waiting({ text = "Continue in your browser…", height = "h-10 w-full", main = true, onCancel }: { text?: string; height?: string; main?: boolean; onCancel: () => void }) {
  return (
    <div role="status" className={`flex ${height} items-center gap-2.5 text-[13px] text-fg`}>
      <Loader2 size={16} className="shrink-0 animate-spin text-accent" />
      <span className="flex-1">{text}</span>
      <Button pill data-autofocus={main || undefined} onClick={onCancel}>
        Cancel
      </Button>
    </div>
  );
}

/** The main action takes the keyboard once it shows, and again when the state `shown` names changes it, while the keyboard is in the box or nowhere else. */
export function useMainAction(shown: string) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const at = document.activeElement;
    if (at && (at === document.body || box.current?.contains(at) || at.matches("[data-settings-body]"))) box.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, [shown]);
  return box;
}

function SignedOut({ email }: { email: string | null }) {
  const waiting = useAccount((s) => s.action === "signingIn");
  return (
    <>
      <section aria-label="Sign in to Nuzky" className={`flex flex-col items-start gap-3 p-4 ${CARD}`}>
        <div>
          <h3 className="text-[13px] font-semibold text-fg">Sign in to Nuzky</h3>
          <p className="mt-1 text-[12px] leading-[18px] text-muted">
            Your projects and your style on your phone and this computer. Nuzky works without an account too.
          </p>
        </div>
        {waiting ? (
          <Waiting onCancel={cancelSignIn} />
        ) : (
          <>
            <SignInButtons />
            <p className="text-[12px] text-muted">Use the same one on your phone.</p>
          </>
        )}
      </section>
      {email && !waiting && (
        <p className="text-[12px] leading-[18px] text-muted">
          Last signed in as <span className="text-fg/85">{email}</span>.{" "}
          <button type="button" onClick={() => void signIn("email", true)} className="text-accent hover:underline">
            Use another account
          </button>
        </p>
      )}
    </>
  );
}

/** "Synced 12 min ago", kept current while it shows. */
export function useSyncedLabel(ms: number | null) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);
  return ms === null ? null : syncedLabel(ms, now);
}

/** Your style and caption styles: when they last synced, or why they didn't, History… and Sync now. */
function SyncRow() {
  const sync = useAccount((s) => s.sync);
  const synced = useSyncedLabel(sync?.syncedMs ?? null);
  const syncing = !sync || sync.syncing;
  const state =
    sync?.error && !syncing ? (
      <span role="status" className="flex items-start gap-1.5 leading-[18px] text-fg">
        <AlertTriangle size={14} className="mt-0.5 shrink-0 text-warn" />
        {sync.error}
      </span>
    ) : (
      <span role="status" className="flex items-center gap-1.5">
        {!syncing && synced && <Check size={12} strokeWidth={2.5} className="shrink-0 text-ok" />}
        {syncing ? "Syncing…" : (synced ?? "The same on every device you sign in on")}
      </span>
    );
  return (
    <Item icon={<Scissors size={15} />} title="Your style and caption styles" detail={state}>
      <Button pill onClick={() => openHistory()}>
        History…
      </Button>
      <Button pill disabled={syncing} disabledReason="Syncing…" onClick={syncNow} className="gap-1.5">
        <RefreshCw size={12} className={syncing ? "animate-spin" : undefined} />
        Sync now
      </Button>
    </Item>
  );
}

/** The phone and what goes between it and this computer, and the person's other devices. */
function Devices() {
  const status = useNearby((s) => s.status);
  const last = (ms: number | null) => (ms ? `Last connected ${when(ms)}` : "Not connected yet");
  const devices = status?.devices ?? [];
  return (
    <Group title="Your devices" note="Projects and videos go over your Wi-Fi, never through Nuzky's server.">
      <Item icon={<Laptop size={15} />} title={THIS_COMPUTER} detail="All your projects" />
      {devices.map((device) => (
        <Item
          key={device.id}
          icon={device.kind === "phone" ? <Smartphone size={15} /> : <Laptop size={15} />}
          title={device.name}
          detail={
            device.here ? (
              <span className="flex items-center gap-1.5">
                <Check size={12} strokeWidth={2.5} className="shrink-0 text-ok" /> Connected
              </span>
            ) : device.kind === "phone" ? (
              last(device.lastMs)
            ) : (
              "Your style syncs with it"
            )
          }
        />
      ))}
      <Item icon={<QrCode size={15} />} title={devices.some((d) => d.kind === "phone") ? "Add another phone" : "Add your phone"} detail="It signs in with a code, without a password">
        <Button pill onClick={openPhone}>
          Show the code
        </Button>
      </Item>
    </Group>
  );
}

/** The teams one is in, each leading to its Team home, and New team. */
function Teams() {
  const view = useTeams((s) => s.view);
  const offered = useTeams(teamsOffered);
  if (!view || !offered) return null;
  const add = (
    <Button pill onClick={openNewTeam}>
      New team…
    </Button>
  );
  if (view.teams.length === 0)
    return (
      <Group title="Teams" id="teams">
        <Item icon={<Users size={15} />} title="Share with the people you work with" detail="One place for your logos, music, templates and style. 1 GB free.">
          {add}
        </Item>
      </Group>
    );
  return (
    <Group title="Teams" id="teams">
      {view.teams.map(({ team, sync }) => (
        <div key={team.id} data-team={team.name} className={ROW}>
          <TeamMark name={team.name} className="size-7 rounded-[7px] text-[14px]" />
          <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
            <span className="truncate text-[13px] font-semibold text-fg">{team.name}</span>
            <span className="tabular text-[12px] text-muted">
              {sync.state === "blocked" ? "It can't be used now" : `You're ${team.role === "admin" ? "an admin" : "a member"}, ${plural(team.members, "person", "people")}, ${teamSize(team.usedBytes)} of ${teamSize(team.limitBytes)}`}
            </span>
          </div>
          <Button
            pill
            aria-label={`Manage ${team.name}`}
            onClick={() => {
              closeSettings();
              openTeamHome(team.id, "people");
            }}
          >
            Manage…
          </Button>
        </div>
      ))}
      <Item icon={<Plus size={15} />} title="Another team" detail={`One account can make ${view.maxTeams}`}>
        {add}
      </Item>
    </Group>
  );
}

function SignedIn({ status }: { status: Extract<AccountStatus, { state: "signedIn" }> }) {
  const action = useAccount((s) => s.action);
  return (
    <div className="flex flex-col gap-4">
      <div role="group" aria-label="Nuzky account" className={`flex min-h-[76px] items-center gap-3.5 p-4 ${CARD}`}>
        <Avatar status={status} className="size-11 text-[18px]" />
        <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
          <span className="truncate text-[15px] font-semibold text-fg" title={status.name ?? status.email}>
            {status.name ?? status.email}
          </span>
          {status.name && (
            <span className="truncate text-[12px] text-muted" title={status.email}>
              {status.email}
            </span>
          )}
        </div>
        <Button
          pill
          disabled={action !== null}
          disabledReason={action === "signingOut" ? "Signing out…" : "Finish signing in first"}
          onClick={() => void signOut()}
          className="h-7 px-3 text-[12px] font-semibold shadow-none"
        >
          {action === "signingOut" ? "Signing out…" : "Sign out"}
        </Button>
      </div>
      <Teams />
      <Devices />
      <Group title="Synced to your account">
        <SyncRow />
      </Group>
      <Group title="Account">
        <Item icon={<UserRound size={15} />} title="Manage account" detail="Change how you sign in, or delete your account">
          <Button pill data-autofocus onClick={() => void manage()} className="gap-1.5">
            Open in browser <ArrowUpRight size={12} />
          </Button>
        </Item>
      </Group>
    </div>
  );
}

/** Settings › Account: Continue with Google or email to sign in, or who is signed in, Manage account and Sign out. */
export function AccountPane() {
  const status = useAccount((s) => s.status);
  const checking = useAccount((s) => s.checking);
  const error = useAccount((s) => s.error);
  const action = useAccount((s) => s.action);

  // Showing the account checks the sign-in, renewing it when it is about to expire.
  useEffect(() => {
    if (!useAccount.getState().action) void check();
  }, []);

  const pane = useMainAction(`${checking && !status ? "checking" : status?.state}:${action}`);

  const notice = status?.state === "signedOut" ? status.notice : null;
  return (
    <div ref={pane} data-setting="account" className="flex flex-col gap-3 rounded-[14px]">
      {checking && !status ? (
        <p role="status" className="flex h-10 items-center gap-2 text-[12px] text-muted">
          <Loader2 size={14} className="animate-spin" />
          Checking your sign-in…
        </p>
      ) : status?.state === "signedIn" ? (
        <SignedIn status={status} />
      ) : (
        <>
          {notice && (
            <p className="flex items-start gap-1.5 text-[12px] leading-[18px] text-fg" role="status">
              <AlertTriangle size={14} className="mt-0.5 shrink-0 text-warn" />
              {notice === "ended"
                ? "Your sign-in ended. Sign in again to keep using your account."
                : "Signed out here, but Nuzky couldn't reach the account server to end the sign-in there."}
            </p>
          )}
          <SignedOut email={status?.state === "signedOut" ? status.email : null} />
        </>
      )}
      {error && (
        <p className="flex items-start gap-1.5 text-[12px] leading-[18px] text-fg" role="alert">
          <AlertCircle size={14} className="mt-0.5 shrink-0 text-danger" />
          {error}
        </p>
      )}
    </div>
  );
}
