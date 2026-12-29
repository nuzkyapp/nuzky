import { useEffect, useLayoutEffect, useRef } from "react";
import { AlertCircle, Check, Loader2 } from "lucide-react";
import { cancelSignIn, check, initial, signIn, useAccount } from "../../lib/account";
import { THIS_COMPUTER } from "../../lib/system";
import type { AccountProvider } from "../../lib/types";
import { SignInButtons } from "../settings/AccountPane";
import { play } from "./motion";
import { Big, Question } from "./parts";
import type { StepProps } from "./Welcome";

const BOTH = ["Projects", "Videos", "Editing style", "Caption styles"];
/** Where the playhead stands between the two devices, of the bars' width. */
const HERE = 286 / 424;
const NAMED: Record<AccountProvider, string | null> = { apple: "Apple", google: "Google", email: null };

/** What is the same on both devices, as clips that run on across the playhead, and what stays on this one. */
function Devices({ compact, delay }: { compact: boolean; delay: number }) {
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    box.current?.querySelectorAll("[data-bar]").forEach((bar, i) =>
      play(bar, [{ transform: `scaleX(${HERE})` }, { transform: "scaleX(1)" }], { delay: delay + 460 + i * 90, duration: 520 }),
    );
    play(box.current?.querySelector("[data-line]"), [{ transform: "scaleY(0)" }, { transform: "none" }], { delay: delay + 240, duration: 260 });
  }, [delay]);
  const [row, pad] = compact ? ["h-[26px]", "gap-[3px] pt-5"] : ["h-[30px]", "gap-1 pt-[25px]"];
  return (
    <div ref={box} data-in className="relative">
      <div className="absolute inset-x-0 top-0 text-[12px] leading-[15px] text-muted">
        {THIS_COMPUTER}
        <span className="absolute" style={{ left: `calc(${HERE * 100}% + 18px)` }}>
          Your phone
        </span>
      </div>
      <span data-line aria-hidden className="absolute inset-y-0 w-0.5 origin-top bg-playhead" style={{ left: `calc(${HERE * 100}% + 5px)` }} />
      <ul className={`flex flex-col ${pad}`}>
        {BOTH.map((what) => (
          <li key={what} className={`relative flex items-center px-3 text-[14px] font-semibold text-white ${row}`}>
            <span data-bar aria-hidden className="absolute inset-0 origin-left rounded-[5px] bg-[#245891]" />
            <span className="relative">{what}</span>
          </li>
        ))}
        <li className={`relative flex items-center text-[14px] ${row}`}>
          <span className="flex h-full items-center rounded-[5px] bg-[#1c1c1d] px-3 font-semibold text-[#c9c9cf]" style={{ width: `${HERE * 100}%` }}>
            Transcripts
          </span>
          <span className="pl-[18px] text-[13px] text-muted">Stay here</span>
        </li>
      </ul>
    </div>
  );
}

/** The optional account, the same sign-in as Settings › Account; it moves on by itself once the browser is done. */
export function AccountStep({ l, next, back, delay }: StepProps) {
  const { status, action, provider, error } = useAccount();
  const waiting = action === "signingIn";
  const signedIn = status?.state === "signedIn" ? status : null;
  useEffect(() => {
    if (!useAccount.getState().action) void check();
  }, []);
  const waited = useRef(false);
  const nextNow = useRef(next);
  nextNow.current = next;
  useEffect(() => {
    if (waited.current && signedIn) nextNow.current();
    waited.current = waiting;
  }, [waiting, signedIn]);
  const at = provider && NAMED[provider];
  const wide = l.compact ? "h-10 w-full text-[14px]" : "h-11 w-full text-[15px]";
  const main = useRef<HTMLDivElement>(null);

  return (
    <>
      <div className={l.compact ? "" : "flex min-h-[107px] flex-col justify-end"}>
        {waiting ? (
          <Question title="Finish in your browser" compact={l.compact}>
            {at ? `Sign in to ${at} there and this screen moves on by itself.` : "Sign in there and this screen moves on by itself."}
          </Question>
        ) : (
          <Question title="Take your work with you." compact={l.compact}>
            Sign in on your phone too, and your projects and your style are the same on both.
          </Question>
        )}
      </div>
      <Devices compact={l.compact} delay={delay} />
      <div ref={main} data-in className={`flex flex-col ${l.compact ? "gap-2" : "gap-2.5"}`}>
        {waiting ? (
          <>
            <p role="status" className="flex h-11 items-center gap-2.5 text-[15px] font-semibold text-fg">
              <Loader2 size={18} className="shrink-0 animate-spin text-accent" />
              Waiting for {at ?? "your browser"}
            </p>
            <Big className="w-full" onClick={() => provider && void signIn(provider)}>
              Open the browser again
            </Big>
            <Big variant="ghost" className="w-full" onClick={cancelSignIn}>
              Sign in another way
            </Big>
          </>
        ) : signedIn ? (
          <>
            <div data-signed-in className="flex h-[60px] items-center gap-3 rounded-[12px] bg-white/[.05] px-4">
              <span aria-hidden className="flex size-9 shrink-0 items-center justify-center rounded-full bg-avatar text-[15px] font-semibold text-white">
                {initial(signedIn)}
              </span>
              <span className="min-w-0 flex-1 truncate text-[14px] font-semibold text-fg">{signedIn.email}</span>
              <span className="flex items-center gap-1.5 text-[14px] font-semibold text-fg">
                <Check size={16} strokeWidth={2.2} className="text-ok" />
                Signed in
              </span>
            </div>
            <div className="flex gap-2.5 pt-2.5">
              <Big variant="primary" data-continue onClick={next}>
                Continue
              </Big>
              <Big onClick={back}>Back</Big>
            </div>
          </>
        ) : (
          <>
            <div className="[&>div]:w-full [&>div]:items-stretch">
              <SignInButtons size={wide} />
            </div>
            {error && (
              <p role="alert" className="flex items-start gap-1.5 text-[13px] leading-[18px] text-fg">
                <AlertCircle size={15} className="mt-px shrink-0 text-danger" />
                {error}
              </p>
            )}
            <p className={`text-[13px] leading-4 text-muted ${l.compact ? "pt-1" : "pt-2.5"}`}>Videos go straight between your devices, never through a server.</p>
            <div className="flex gap-2.5">
              <Big className="flex-1" onClick={next}>
                Not now
              </Big>
              <Big onClick={back}>Back</Big>
            </div>
          </>
        )}
      </div>
    </>
  );
}
