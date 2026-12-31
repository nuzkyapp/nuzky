import { useEffect, useRef, useState } from "react";
import { closeEarlier, goBack, hasCommand, openRelease, useUpdates } from "../lib/updates";
import { shortDate } from "../lib/whatsNew";
import { Button, trapTab } from "./ui";

export function GoBackDialog() {
  const choosing = useUpdates((s) => s.choosing);
  return choosing ? <Dialog {...choosing} /> : null;
}

/** Which earlier version to go back to, and what that means for projects and updates, before anything downloads. */
function Dialog({ versions, canInstall, commandStays }: NonNullable<ReturnType<typeof useUpdates.getState>["choosing"]>) {
  const { version, auto } = useUpdates();
  const [chosen, setChosen] = useState(versions[0].version);
  const dialog = useRef<HTMLDialogElement>(null);
  const opener = useRef<Element | null>(null);

  useEffect(() => {
    opener.current = document.activeElement;
    dialog.current?.showModal();
    dialog.current?.querySelector<HTMLElement>("input:checked")?.focus();
  }, []);

  // Closed before it leaves the page, which otherwise moves the focus to the page after it was given back.
  const close = () => {
    dialog.current?.close();
    if (opener.current instanceof HTMLElement && opener.current.isConnected) opener.current.focus();
    closeEarlier();
  };
  const confirm = () => {
    close();
    if (canInstall) void goBack(chosen);
    else openRelease(chosen);
  };

  return (
    <dialog
      data-exit
      data-go-back
      ref={dialog}
      aria-labelledby="go-back-title"
      aria-describedby="go-back-text"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onKeyDown={(e) => {
        if (e.key !== "F8") e.stopPropagation();
        if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
          e.preventDefault();
          confirm();
        } else trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto max-h-[calc(100vh-48px)] w-[480px] max-w-[calc(100vw-48px)] overflow-y-auto rounded-[20px] p-6 text-fg outline-none backdrop:bg-black/45"
    >
      <h2 id="go-back-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
        Go back to an earlier version
      </h2>
      <p id="go-back-text" className="mt-2 text-[13px] leading-[18px] text-muted">
        {canInstall
          ? `You have Nuzky ${version}. Nuzky saves your project and restarts into the version you choose.`
          : `You have Nuzky ${version}. Install the version you choose from its release page on GitHub.`}
      </p>
      <div role="radiogroup" aria-label="Version" className="mt-4 flex flex-col gap-1.5">
        {versions.map((v) => {
          const on = v.version === chosen;
          return (
            <label
              key={v.version}
              className={`flex h-10 cursor-pointer items-center gap-2.5 rounded-xl px-3 transition-colors duration-[120ms] ease-out ${
                on ? "bg-white/[.08] shadow-[inset_0_0_0_1.5px_var(--color-accent)]" : "bg-white/[.055] shadow-[inset_0_0_0_1px_rgb(255_255_255/.06)] hover:bg-white/[.08]"
              }`}
            >
              <span className="relative inline-flex">
                <input type="radio" name="go-back" value={v.version} checked={on} onChange={() => setChosen(v.version)} className="peer absolute inset-0 m-0 h-full w-full cursor-[inherit] opacity-0" />
                <span
                  aria-hidden
                  className={`size-4 rounded-full border transition-colors duration-[120ms] ease-out peer-focus-visible:outline-2 peer-focus-visible:outline-offset-1 peer-focus-visible:outline-accent ${
                    on ? "border-[5px] border-accent-strong bg-white" : "border-white/25 bg-white/[.07]"
                  }`}
                />
              </span>
              <span className="tabular min-w-0 flex-1 truncate text-[13px] font-medium">Nuzky {v.version}</span>
              {v.date && <span className="tabular shrink-0 text-[12px] text-muted">{shortDate(v.date)}</span>}
            </label>
          );
        })}
      </div>
      <p className="mt-4 text-[13px] leading-[18px] text-muted">
        Your projects stay, but newer ones may open only to look at, or not at all, until you update again.
        {auto && (canInstall ? " Nuzky offers the update again after a day." : " Nuzky soon offers the update again.")}
      </p>
      {commandStays && !hasCommand(chosen) && (
        <p className="mt-2.5 text-[13px] leading-[18px] text-muted">
          Remove the <code className="font-mono text-[11.5px]">nuzky</code> command in Settings › General first, as it would only open Nuzky {chosen}'s window.
        </p>
      )}
      <div className="mt-6 flex justify-end gap-2">
        <Button pill onClick={close}>
          Cancel
        </Button>
        <Button pill variant="primary" onClick={confirm}>
          {canInstall ? `Go back to Nuzky ${chosen}` : "Open release page…"}
        </Button>
      </div>
    </dialog>
  );
}
