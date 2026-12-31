import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { ChevronDown, ChevronRight, X } from "lucide-react";
import { IconButton, LockReason, trapTab } from "../ui";

/** A dialog of Team home: its title, what it asks and its buttons. Nothing in it edits the open project, so the AI's lock leaves it alone. */
export function TeamDialog({ title, onClose, width = "w-[440px]", closable = false, header, footer, children }: { title: string; onClose: () => void; width?: string; /** Shows × beside the title. */ closable?: boolean; /** Under the title, above a line across the dialog. */ header?: ReactNode; footer: ReactNode; children?: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    (box.current?.querySelector<HTMLElement>("[data-autofocus]") ?? box.current)?.focus();
    return () => opener?.isConnected ? opener.focus() : undefined;
  }, []);
  // WebKit says nothing when what has the focus goes away, so the reason shown under a button would outlive the dialog.
  useLayoutEffect(() => {
    const el = box.current;
    return () => {
      if (el?.contains(document.activeElement) && document.activeElement instanceof HTMLElement) document.activeElement.blur();
    };
  }, []);
  return (
    <div data-exit className="scrim-in fixed inset-0 z-[110] flex items-center justify-center bg-black/55" onPointerDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-labelledby="team-dialog-title"
        tabIndex={-1}
        onKeyDown={(e) => {
          trapTab(e);
          e.stopPropagation();
          if (e.key !== "Escape") return;
          e.preventDefault();
          onClose();
        }}
        className={`overlay overlay-solid dialog-in flex max-h-[calc(100vh-48px)] max-w-[calc(100vw-48px)] flex-col rounded-[20px] outline-none ${width} ${header ? "" : "p-6"}`}
      >
        <LockReason.Provider value={null}>
          <div className={header ? "shrink-0 border-b border-white/[.08] px-6 pt-5 pb-[18px]" : "flex shrink-0 items-start justify-between gap-3"}>
            <div className={header ? "mb-3.5 flex items-start justify-between gap-3" : "contents"}>
              <h2 id="team-dialog-title" className="text-[17px] leading-[22px] font-semibold tracking-[-0.025em] text-fg [overflow-wrap:anywhere]">
                {title}
              </h2>
              {closable && (
                <IconButton label="Close" round className="-mt-1 -mr-2" onClick={onClose}>
                  <X size={16} />
                </IconButton>
              )}
            </div>
            {header}
          </div>
          {children}
          <div className={header ? "flex shrink-0 items-center gap-2 border-t border-white/[.08] px-6 py-3.5" : "mt-6 flex shrink-0 items-center justify-end gap-2"}>{footer}</div>
        </LockReason.Provider>
      </div>
    </div>
  );
}

/** A section of Team home: its name with how many it holds, and at the right a way on or its action. */
export function SectionTitle({ title, count, children }: { title: string; count?: ReactNode; children?: ReactNode }) {
  return (
    <div className="mb-2 flex h-7 items-center gap-2">
      <h2 className="text-[13px] font-semibold text-fg">{title}</h2>
      {count !== undefined && <span className="tabular truncate text-[12px] text-muted">{count}</span>}
      <div className="flex-1" />
      {children}
    </div>
  );
}

export function TextAction({ onClick, children, title }: { onClick: () => void; children: ReactNode; title?: string }) {
  return (
    <button type="button" title={title} onClick={onClick} className="-mx-1.5 flex h-7 shrink-0 items-center gap-1.5 rounded-md px-1.5 text-[12px] font-medium text-accent hover:underline">
      {children}
    </button>
  );
}

/** What is not the team's, folded away under one line that says so. */
export function Fold({ title, count, note, children }: { title: string; count: number; note: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  if (count === 0) return null;
  return (
    <section aria-label={title}>
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="mb-2 flex h-8 max-w-full items-center gap-1.5 rounded-md text-[13px] font-semibold text-fg">
        {open ? <ChevronDown size={15} className="shrink-0 text-muted" /> : <ChevronRight size={15} className="shrink-0 text-muted" />}
        <span className="shrink-0">{title}</span>
        <span className="tabular shrink-0 text-[12px] font-normal text-muted">{count}</span>
        <span className="ml-1 truncate text-[12px] font-normal text-muted">{note}</span>
      </button>
      {open && children}
    </section>
  );
}

/** A person by the first letter of their name. */
export function PersonMark({ name, className = "size-5 text-[10px]" }: { name: string; className?: string }) {
  return (
    <span aria-hidden className={`flex shrink-0 items-center justify-center rounded-full bg-avatar font-semibold text-white ${className}`}>
      {[...name.trim()][0]?.toLocaleUpperCase() ?? "?"}
    </span>
  );
}

export function Empty({ icon, title, children }: { icon?: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-center gap-2 pt-20 text-center">
      {icon}
      <div className="text-[15px] font-semibold text-fg">{title}</div>
      {children && <div className="flex max-w-[400px] flex-col items-center text-[13px] text-muted">{children}</div>}
    </div>
  );
}

/** A name typed in place: Enter saves, Esc keeps the old one. */
export function NameInput({ initial: was, label, onDone, className = "" }: { initial: string; label: string; onDone: (name: string | null) => void; className?: string }) {
  const [draft, setDraft] = useState(was);
  const done = useRef(false);
  const finish = (save: boolean) => {
    if (done.current) return;
    done.current = true;
    onDone(save ? draft : null);
  };
  return (
    <input
      autoFocus
      aria-label={label}
      value={draft}
      maxLength={120}
      onFocus={(e) => e.currentTarget.select()}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => finish(true)}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e: KeyboardEvent) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(true);
        if (e.key === "Escape") finish(false);
      }}
      className={`h-6 w-full min-w-0 rounded-md border border-accent bg-white/[.055] px-1.5 text-[13px] text-fg outline-none ${className}`}
    />
  );
}

const DAY = 86_400_000;
const CLOCK = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
const DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });
const DATE_YEAR = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });

/** "Today", "Yesterday" or "18 Dec", with `clock` the time too. */
export function dayOf(iso: string, clock = false, now = Date.now()): string {
  const at = Date.parse(iso);
  if (!Number.isFinite(at)) return "";
  const days = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / DAY);
  const day = days <= 0 ? "Today" : days === 1 ? "Yesterday" : (new Date(at).getFullYear() === new Date(now).getFullYear() ? DATE : DATE_YEAR).format(at);
  return clock ? `${day}, ${CLOCK.format(at)}` : day;
}
