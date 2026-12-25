import { useEffect, useRef } from "react";
import { resolveServers, useLibrary } from "../../lib/library";
import { Button, trapTab } from "../ui";

/** A project with media on a server the user never allowed: nothing has looked at it yet, as looking connects to the server. */
export function NetworkMediaDialog() {
  const asked = useLibrary((s) => s.serversAsked);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = dialog.current;
    if (!asked || !d || d.open) return;
    d.showModal();
    d.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, [asked]);
  if (!asked) return null;
  const [first, ...more] = asked.servers;
  const servers = new Intl.ListFormat("en").format(asked.servers);
  return (
    <dialog
      data-exit
      ref={dialog}
      aria-labelledby="servers-title"
      aria-describedby="servers-description"
      onCancel={(e) => {
        e.preventDefault();
        resolveServers(false);
      }}
      onKeyDown={trapTab}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto w-[480px] max-w-[calc(100vw-48px)] rounded-[20px] p-6 text-fg backdrop:bg-black/45"
    >
      <h2 id="servers-title" className="text-[17px] leading-[22px] font-semibold tracking-[-0.025em] break-words">
        {more.length > 0 ? `Connect to ${asked.servers.length} servers?` : `Connect to ${first}?`}
      </h2>
      <p id="servers-description" className="mt-2 text-[13px] leading-[18px] text-muted break-words">
        “{asked.name}” uses media on {servers}. Connect only if you know {more.length > 0 ? "them" : "it"}. Nuzky won't ask again.
      </p>
      <div className="mt-5 flex justify-end gap-2">
        <Button data-autofocus variant="ghost" pill onClick={() => resolveServers(false)}>
          Cancel
        </Button>
        <Button variant="primary" pill onClick={() => resolveServers(true)}>
          Connect and open
        </Button>
      </div>
    </dialog>
  );
}
