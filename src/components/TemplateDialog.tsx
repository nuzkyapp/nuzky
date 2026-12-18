import { useEffect, useRef } from "react";
import { X } from "lucide-react";
import { useTemplate } from "../lib/template";
import { IconButton, trapTab } from "./ui";
import { TemplatePanel } from "./style/TemplatePanel";

/** Cut like a video: measures a finished video the user likes and cuts the open project like it, or adds it to their style. */
export function TemplateDialog() {
  const dialog = useRef<HTMLDivElement>(null);
  const close = () => useTemplate.setState({ open: false });

  useEffect(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    return () => opener?.focus();
  }, []);

  return (
    <div data-exit className="fixed inset-0 z-[100] flex items-center justify-center scrim-in bg-black/55" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby="template-title"
        onKeyDown={(e) => {
          trapTab(e);
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            close();
          }
        }}
        className="overlay overlay-solid flex max-h-[calc(100vh-48px)] w-[640px] max-w-[calc(100vw-48px)] flex-col rounded-[20px] p-6 dialog-in"
      >
        <div className="mb-4 flex shrink-0 items-start justify-between gap-3">
          <h2 id="template-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
            Cut like a video
          </h2>
          <IconButton label="Close" round className="-mr-2 -mt-1" onClick={close}>
            <X size={16} />
          </IconButton>
        </div>
        <TemplatePanel mode="project" />
      </div>
    </div>
  );
}
