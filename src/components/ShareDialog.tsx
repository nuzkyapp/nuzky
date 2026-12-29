import { useEffect, useRef, useState } from "react";
import { AlertCircle, Check, ChevronLeft, Globe, QrCode, X } from "lucide-react";
import { cancelSignIn, useAccount } from "../lib/account";
import { copyText } from "../lib/clipboard";
import { api, errorText, plainError } from "../lib/api";
import { phonesHere, useNearby } from "../lib/nearby";
import { openPhone, openSharing, stopSharing, useRemote } from "../lib/remote";
import { TOP_ICON } from "../lib/layout";
import { useEditor } from "../lib/store";
import type { PhoneCode } from "../lib/types";
import { SignInButtons, Waiting } from "./settings/AccountPane";
import { Button, IconButton, trapTab } from "./ui";

/** Who has the page open: "iPhone", "iPhone and Mac", "3 devices". */
export function pagesText(pages: string[]) {
  if (pages.length === 0) return null;
  if (pages.length === 1) return pages[0];
  if (pages.length === 2) return `${pages[0]} and ${pages[1]}`;
  return `${pages.length} devices`;
}

/** In the top bar: opens Your phone, and while the link is on says who is connected. */
export function ShareButton() {
  const sharing = useRemote((s) => !!s.sharing);
  const pages = useRemote((s) => s.pages);
  const label = "Your phone";
  if (!sharing)
    return (
      <IconButton round label={label} aria-haspopup="dialog" onClick={openPhone} className={TOP_ICON}>
        <QrCode size={16} />
      </IconButton>
    );
  return (
    <Button variant="ghost" pill aria-haspopup="dialog" title={label} onClick={openPhone} className="h-[34px] max-w-[220px] text-fg!">
      <QrCode size={15} className="shrink-0 text-accent" />
      <span className="truncate text-[12px]">{pagesText(pages) ?? "Sharing"}</span>
    </Button>
  );
}

const CODE_BOX = "flex h-[196px] w-[196px] shrink-0 items-center justify-center rounded-xl bg-white p-2";
const svg = (qr: string) => `data:image/svg+xml;utf8,${encodeURIComponent(qr)}`;

/** The code that signs the phone's app in: a new one before it ends, and the phone's name once one signed in. */
function useCode(on: boolean) {
  const [code, setCode] = useState<PhoneCode | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [joined, setJoined] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (!on) return;
    let over = false;
    let renew = 0;
    setError(null);
    api.phoneCode().then(
      (next) => {
        if (over) return;
        setCode(next);
        if (next) renew = window.setTimeout(() => setRound((r) => r + 1), Math.max(20, next.expiresIn - 20) * 1000);
      },
      (e) => !over && setError(plainError(errorText(e))),
    );
    return () => {
      over = true;
      window.clearTimeout(renew);
    };
  }, [on, round]);
  const id = code?.id;
  useEffect(() => {
    if (!on || !id) return;
    let over = false;
    const timer = window.setInterval(() => {
      api.phoneCodeState(id).then(
        (now) => {
          if (over || now.state === "waiting") return;
          if (now.state === "used") setJoined(now.device ?? "Your phone");
          setCode(null);
          setRound((r) => r + 1);
        },
        () => {},
      );
    }, 2000);
    return () => {
      over = true;
      window.clearInterval(timer);
    };
  }, [on, id]);
  return { code, error, joined, again: () => setRound((r) => r + 1) };
}

/** Signs the phone's app in to this account, after which the projects copy by themselves. */
function AppCode() {
  const status = useAccount((s) => s.status);
  const signing = useAccount((s) => s.action === "signingIn");
  const problem = useAccount((s) => s.error);
  const nearby = useNearby((s) => s.status);
  const signedIn = status?.state === "signedIn" ? status : null;
  const { code, error, joined, again } = useCode(!!signedIn);
  const here = phonesHere(nearby)[0]?.name;

  if (!signedIn)
    return (
      <div className="flex flex-col items-start gap-4">
        <p className="max-w-[440px] text-[13px] leading-[19px] text-muted">Sign in here and on your phone with the same account. Your projects then copy between them by themselves, straight over your Wi-Fi.</p>
        {signing ? <Waiting onCancel={cancelSignIn} /> : <SignInButtons />}
        {problem && <Problem text={problem} />}
      </div>
    );
  return (
    <div className="flex items-center gap-6">
      <div className={CODE_BOX}>
        {code ? <img alt="QR code that signs your phone in" className="h-full w-full [image-rendering:pixelated]" src={svg(code.qr)} /> : <div className="skeleton h-full w-full rounded-lg" />}
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        {!error && (here ?? joined) && (
          <p className="mb-2 flex items-center gap-1.5 text-[13px] font-medium text-fg" role="status">
            <Check size={14} strokeWidth={2.5} className="shrink-0 text-ok" />
            {here ? `${here} is connected` : `${joined} is signed in. Open Nuzky on it to copy your projects.`}
          </p>
        )}
        <p className="text-[15px] font-semibold text-fg">{here ? "Add another phone" : "Scan with your phone's camera"}</p>
        <p className="text-[13px] leading-[19px] text-muted">
          {here ? "Scan with its camera. It" : "It"} opens Nuzky and signs in as <span className="break-words text-fg/85">{signedIn.email}</span>. Projects then copy by themselves while both are on this Wi-Fi with Nuzky open.
        </p>
        {error && (
          <div className="mt-2 flex flex-col items-start gap-2.5">
            <Problem text={error} />
            <Button pill onClick={again}>
              Try again
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

function Problem({ text }: { text: string }) {
  return (
    <p role="alert" className="flex items-start gap-2 text-[13px] text-fg">
      <AlertCircle size={16} className="mt-px shrink-0 text-danger" />
      {text}
    </p>
  );
}

/** A page in the phone's browser that edits the project open here, for a phone without the app. */
function BrowserLink() {
  const sharing = useRemote((s) => s.sharing);
  const pages = useRemote((s) => s.pages);
  const error = useRemote((s) => s.error);
  const copy = async () => {
    if (!sharing) return;
    try {
      await copyText(sharing.url, "The clipboard is not available here.");
      useEditor.getState().toast({ kind: "success", text: "Copied the link. It works on the same Wi-Fi." });
    } catch (e) {
      useEditor.getState().toast({ kind: "error", text: errorText(e) });
    }
  };
  const connected = pagesText(pages);
  if (error)
    return (
      <div className="flex flex-col items-start gap-3">
        <Problem text={error} />
        <Button pill data-autofocus onClick={() => void openSharing()}>
          Try again
        </Button>
      </div>
    );
  return (
    <div className="flex gap-6">
      <div className={CODE_BOX}>
        {sharing ? <img alt="QR code of the link" className="h-full w-full [image-rendering:pixelated]" src={svg(sharing.qr)} /> : <div className="skeleton h-full w-full rounded-lg" />}
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <p className="text-[15px] font-semibold text-fg">Scan the code with your phone's camera</p>
        <p className="text-[12px] text-muted">Or send the link to someone. They need to be on the same Wi-Fi as this computer.</p>
        <div className="mt-1 flex min-w-0 items-center gap-2">
          <span className="min-w-0 truncate rounded-md bg-white/[.055] px-2 py-1 text-[12px] text-fg tabular-nums">{sharing?.url ?? "…"}</span>
          <Button pill className="h-7 shrink-0 px-3 text-[12px]" disabled={!sharing} onClick={() => void copy()}>
            Copy link
          </Button>
        </div>
        <p className="mt-1 flex items-center gap-1.5 text-[13px] font-medium text-fg" role="status">
          {connected ? <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-ok" /> : null}
          {connected ? `${connected} connected` : <span className="font-normal text-muted">No one is connected yet</span>}
        </p>
        <p className="mt-auto text-[12px] text-muted">Anyone with the link can open, start and edit your projects, ask the AI to edit them and download what they export.</p>
      </div>
    </div>
  );
}

export function ShareDialog() {
  const open = useRemote((s) => s.dialog);
  const link = useRemote((s) => s.link);
  const sharing = useRemote((s) => !!s.sharing);
  const signIn = useAccount((s) => s.status?.state !== "signedIn") && !link;
  const dialog = useRef<HTMLDivElement>(null);
  const close = () => useRemote.setState({ dialog: false });

  useEffect(() => {
    if (!open) return;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close();
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      opener?.focus();
    };
  }, [open]);

  if (!open) return null;

  return (
    <div data-exit className="fixed inset-0 z-[100] flex items-center justify-center scrim-in bg-black/55" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div ref={dialog} role="dialog" aria-modal="true" aria-labelledby="share-title" onKeyDown={trapTab} className="overlay overlay-solid w-[560px] rounded-[20px] p-6 dialog-in">
        <div className="mb-5 flex items-center gap-1.5">
          {link && (
            <IconButton label="Back to the code for the app" round className="-my-1.5 -ml-2" onClick={() => useRemote.setState({ link: false })}>
              <ChevronLeft size={16} />
            </IconButton>
          )}
          <h2 id="share-title" className="flex-1 text-[17px] leading-[22px] font-semibold tracking-[-0.025em]">
            {link ? "Edit in the phone's browser" : "Your phone"}
          </h2>
          <IconButton label="Close" round className="-my-1.5 -mr-2" onClick={close}>
            <X size={16} />
          </IconButton>
        </div>
        {link ? <BrowserLink /> : <AppCode />}
        {!link && (
          <div className="mt-6 flex items-center gap-3 border-t border-white/[.07] pt-4">
            <Globe size={17} className="shrink-0 text-muted" />
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="text-[13px] font-medium text-fg">No app on that phone?</span>
              <span className="text-[12px] text-muted">Edit the open project in its browser</span>
            </div>
            <Button pill data-show-link onClick={() => void openSharing()}>
              Show the link
            </Button>
          </div>
        )}
        <div className="mt-6 flex justify-end gap-2">
          {link && sharing && (
            <Button pill onClick={() => void stopSharing()}>
              Stop sharing
            </Button>
          )}
          <Button pill variant={signIn ? "secondary" : "primary"} data-autofocus={!signIn || undefined} onClick={close}>
            {signIn ? "Close" : "Done"}
          </Button>
        </div>
      </div>
    </div>
  );
}
