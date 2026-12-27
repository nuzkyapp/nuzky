import type { ReactNode } from "react";
import { create } from "zustand";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Summary } from "../ui";

export const useMoreOpen = create<Record<string, boolean>>(() => ({}));
export const openMore = (id: string) => useMoreOpen.setState({ [id]: true });

export function MoreFold({ title, summary, open, onToggle, children }: { title: string; summary: string[]; open: boolean; onToggle: () => void; children: ReactNode }) {
  return (
    <>
      <div className={`shrink-0 ${open ? "" : "sticky -bottom-2.5 -mb-2.5 mt-auto bg-panel pb-2.5"}`}>
        <div className="border-t border-white/[.07] pt-px">
          <button
            type="button"
            data-more={title}
            aria-expanded={open}
            onClick={onToggle}
            className="flex h-8 w-full min-w-0 items-center gap-2 rounded-md px-2 text-left transition-colors duration-[120ms] ease-out hover:bg-white/[.04]"
          >
            <span className="shrink-0 text-[13px] font-semibold text-fg">{title}</span>
            {!open && <Summary items={summary} className="text-[12px] text-muted" />}
            {open ? <ChevronDown size={14} className="ml-auto shrink-0 text-muted" /> : <ChevronRight size={14} className="ml-auto shrink-0 text-muted" />}
          </button>
        </div>
      </div>
      {open && children}
    </>
  );
}
