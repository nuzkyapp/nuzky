import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ChevronRight } from "lucide-react";
import { errorText } from "../lib/api";
import { useEditor } from "../lib/store";
import { titled } from "../lib/notes";
import { closeWhatsNew, loadNotes, useWhatsNew, type Notes } from "../lib/whatsNew";
import { inlineMarkdown } from "./ai/Markdown";
import { Button, trapTab } from "./ui";

export function WhatsNewDialog() {
  const open = useWhatsNew((s) => s.open);
  return open ? <Dialog fresh={open.fresh} /> : null;
}

const localDay = (date: string) => {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(y, m - 1, d);
};
const longDate = (date: string) => localDay(date).toLocaleDateString([], { day: "numeric", month: "long", year: "numeric" });
const shortDate = (date: string) => {
  const day = localDay(date);
  return day.toLocaleDateString([], { day: "numeric", month: "short", year: day.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
};

/** Every released version beside what it brought, opened on this one; the versions the user had not read yet say New. */
function Dialog({ fresh }: { fresh: string[] }) {
  const version = useWhatsNew((s) => s.version);
  const [notes, setNotes] = useState<Notes[] | null>(null);
  const [chosen, setChosen] = useState(version);
  const [fixesOpen, setFixesOpen] = useState(false);
  const [opener] = useState(() => document.activeElement);
  const list = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let live = true;
    loadNotes().then(
      (all) => live && setNotes(all),
      (e) => {
        if (!live) return;
        closeWhatsNew();
        useEditor.getState().toast({ kind: "error", text: `Couldn't show what's new: ${errorText(e)}` });
      },
    );
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    if (notes) list.current?.querySelector<HTMLElement>("[aria-selected=true]")?.focus();
  }, [notes]);

  useEffect(() => () => returnFocus(opener), [opener]);

  if (!notes) return null;
  const shown = notes.find((n) => n.version === chosen) ?? notes[0];

  const choose = (next: string) => {
    setChosen(next);
    setFixesOpen(false);
    body.current?.scrollTo({ top: 0 });
  };

  const onListKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const at = notes.indexOf(shown);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: notes.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    const next = notes[Math.max(0, Math.min(notes.length - 1, to))];
    choose(next.version);
    list.current?.querySelector<HTMLElement>(`[data-notes="${next.version}"]`)?.focus();
  };

  return (
    <div data-scrim data-exit className="fixed inset-0 z-[100] flex items-center justify-center scrim-in bg-black/55" onPointerDown={(e) => e.target === e.currentTarget && closeWhatsNew()}>
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="whats-new-title"
        data-whats-new
        tabIndex={-1}
        onKeyDown={(e) => {
          if (e.key !== "F8") e.stopPropagation();
          if (e.key === "Escape") closeWhatsNew();
          else trapTab(e);
        }}
        className="overlay overlay-solid flex h-[560px] max-h-[calc(100vh-48px)] w-[720px] max-w-[calc(100vw-48px)] flex-col overflow-hidden rounded-[20px] outline-none dialog-in"
      >
        <div className="flex min-h-0 flex-1">
          <div
            ref={list}
            role="listbox"
            aria-label="Versions"
            onKeyDown={onListKey}
            className="scroll-shown flex w-[184px] shrink-0 flex-col gap-0.5 overflow-y-auto p-2 shadow-[inset_-1px_0_0_rgb(255_255_255/.06)]"
          >
            {notes.map((n) => {
              const on = n === shown;
              return (
                <button
                  key={n.version}
                  type="button"
                  role="option"
                  aria-selected={on}
                  data-notes={n.version}
                  tabIndex={on ? 0 : -1}
                  onClick={(e) => {
                    choose(n.version);
                    e.currentTarget.focus();
                  }}
                  className={`flex shrink-0 items-center gap-2 rounded-[10px] px-3 py-2 text-left transition-colors duration-[120ms] ease-out ${
                    on ? "bg-accent/[.18] shadow-[inset_0_0_0_1px_rgb(41_151_255/.5)]" : "hover:bg-white/[.05]"
                  }`}
                >
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate text-[13px] text-fg">{n.version}</span>
                    {n.date && <span className="text-[12px] text-muted">{shortDate(n.date)}</span>}
                  </span>
                  {fresh.includes(n.version) && (
                    <span className={`shrink-0 text-[11px] font-medium ${on ? "text-fg" : "text-accent"}`}>
                      New
                    </span>
                  )}
                </button>
              );
            })}
          </div>
          <div className="flex min-w-0 flex-1 flex-col">
            <div className="shrink-0 px-6 pt-5 pb-3">
              <h2 id="whats-new-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
                What's new in Nuzky {shown.version}
              </h2>
              {shown.date && <p className="mt-1 text-[12px] text-muted">{longDate(shown.date)}</p>}
            </div>
            <div
              ref={body}
              tabIndex={0}
              aria-label={`What's new in Nuzky ${shown.version}`}
              className="scroll-shown min-h-0 flex-1 overflow-y-auto px-6 pb-5 select-text focus-visible:outline-offset-[-2px]"
            >
              <div className="flex flex-col gap-5">
                {shown.added.map((item, i) => (
                  <Item key={i} text={item} />
                ))}
              </div>
              {shown.fixes.length > 0 && (
                <div className="mt-4 scroll-mt-1">
                  <button
                    type="button"
                    aria-expanded={fixesOpen}
                    onClick={(e) => {
                      const fixes = e.currentTarget.parentElement;
                      setFixesOpen(!fixesOpen);
                      if (!fixesOpen)
                        requestAnimationFrame(() => {
                          fixes?.scrollIntoView({ block: "nearest" });
                        });
                    }}
                    className="-ml-1.5 flex h-8 items-center gap-1.5 rounded-lg px-1.5 text-[13px] font-semibold text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.05]"
                  >
                    <ChevronRight size={14} className={`text-muted ${fixesOpen ? "rotate-90" : ""}`} />
                    Fixes
                    <span className="font-normal text-muted">{shown.fixes.length}</span>
                  </button>
                  {fixesOpen && (
                    <ul className="mt-1 flex list-disc flex-col gap-2 pl-5 leading-5 text-muted marker:text-muted">
                      {shown.fixes.map((fix, i) => (
                        <li key={i}>{inlineMarkdown(fix)}</li>
                      ))}
                    </ul>
                  )}
                </div>
              )}
            </div>
          </div>
        </div>
        <div className="flex shrink-0 justify-end px-4 py-3 shadow-[inset_0_1px_0_rgb(255_255_255/.06)]">
          <Button pill variant="primary" onClick={closeWhatsNew}>
            Done
          </Button>
        </div>
      </div>
    </div>
  );
}

/** Back where the keyboard was, or on the version row once its What's new, read now, is gone. */
function returnFocus(opener: Element | null) {
  requestAnimationFrame(() => {
    if (document.activeElement && document.activeElement !== document.body) return;
    (opener instanceof HTMLElement && opener !== document.body && opener.isConnected ? opener : document.querySelector<HTMLElement>("[data-version]"))?.focus();
  });
}

/** A feature: its name over what it does, or, written as one sentence, the sentence. */
function Item({ text }: { text: string }) {
  const item = titled(text);
  if (!item.title) return <p className="leading-5 text-muted">{inlineMarkdown(text)}</p>;
  return (
    <div>
      <h3 className="text-[13px] font-semibold leading-[18px] text-fg">{item.title}</h3>
      <p className="mt-1 leading-5 text-muted">{inlineMarkdown(item.text)}</p>
    </div>
  );
}
