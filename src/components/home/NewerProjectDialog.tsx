import { useEffect, useRef } from "react";
import { resolveNewer, useLibrary } from "../../lib/library";
import { Button, trapTab } from "../ui";

/** A project a newer Nuzky saved: why it doesn't open to edit here, and the ways to go on that leave it as it is. */
export function NewerProjectDialog() {
  const newer = useLibrary((s) => s.newer);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = dialog.current;
    if (!newer || !d || d.open) return;
    d.showModal();
    d.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, [newer]);
  if (!newer) return null;
  return (
    <dialog
      data-exit
      ref={dialog}
      aria-labelledby="newer-title"
      aria-describedby="newer-description"
      onCancel={(e) => {
        e.preventDefault();
        resolveNewer("cancel");
      }}
      onKeyDown={trapTab}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto w-[480px] max-w-[calc(100vw-48px)] rounded-[20px] p-6 text-fg backdrop:bg-black/45"
    >
      <h2 id="newer-title" className="text-[17px] leading-[22px] font-semibold tracking-[-0.025em]">
        Open “{newer.name}” to look at?
      </h2>
      <p id="newer-description" className="mt-2 text-[13px] leading-[18px] text-muted">
        {newer.why} A copy leaves those things out. This project stays as it is either way.
      </p>
      <div className="mt-5 flex justify-end gap-2">
        <Button variant="ghost" pill onClick={() => resolveNewer("cancel")}>
          Cancel
        </Button>
        <Button pill onClick={() => resolveNewer("copy")}>
          Edit a copy
        </Button>
        <Button data-autofocus variant="primary" pill onClick={() => resolveNewer("look")}>
          Open to look at
        </Button>
      </div>
    </dialog>
  );
}
