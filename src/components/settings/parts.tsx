import type { ReactNode } from "react";

/** A titled group of settings: rows on white 2.4 % with a white 5 % line, their actions as small capsules. */
export function Group({ title, id, children, note }: { title?: string; id?: string; children: ReactNode; note?: ReactNode }) {
  return (
    <section data-setting={id} aria-label={title} className="flex flex-col gap-2 rounded-[14px]">
      {title && <h3 className="text-[12px] font-semibold text-muted">{title}</h3>}
      <div className="flex flex-col rounded-[10px] border border-white/[.05] bg-white/[.024] [&_.btn]:h-7 [&_.btn]:px-3 [&_.btn]:text-[12px] [&_.btn]:font-semibold [&_.btn:not(.btn-prominent)]:shadow-none">
        {children}
      </div>
      {note && <p className="text-[12px] text-muted">{note}</p>}
    </section>
  );
}

/** A row of a group, divided from the one above by a white 5 % line. */
export const ROW = "flex min-h-[60px] items-center gap-3 border-t border-white/[.05] px-3.5 py-2.5 first:border-t-0";

/** One setting: its name over what it does or how it is now, and its control at the right; `icon` leads it in a small square. */
export function Item({ title, detail, id, icon, children }: { title: ReactNode; detail?: ReactNode; id?: string; icon?: ReactNode; children?: ReactNode }) {
  return (
    <div data-setting={id} className={ROW}>
      {icon && <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] bg-raised text-fg/[.87]">{icon}</span>}
      <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
        <span className="text-[13px] font-semibold text-fg">{title}</span>
        {detail && <span className="text-[12px] text-muted">{detail}</span>}
      </div>
      {children}
    </div>
  );
}

export const formatBytes = (bytes: number) =>
  bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : bytes >= 1e6 ? `${Math.round(bytes / 1e6)} MB` : bytes >= 1e3 ? `${Math.round(bytes / 1e3)} KB` : `${bytes} bytes`;
