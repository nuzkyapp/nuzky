import type { ReactNode } from "react";

/** The quiet capsule of a page's header on the home screen, beside its one prominent button. */
export const CAPSULE =
  "flex h-[34px] items-center gap-[7px] rounded-full bg-white/[.08] text-[13px] font-medium whitespace-nowrap text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.09)] transition-colors duration-[120ms] ease-out hover:bg-white/[.12] active:brightness-90";

/** The grid of project and template cards. */
export const CARD_GRID = "grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-5 [@media(max-height:720px)]:grid-cols-[repeat(auto-fill,160px)]";

/** The large title of a page of the home screen, what it holds under it and its actions at the right. */
export function PageHeader({ title, detail, beside, children }: { title: string; detail?: ReactNode; beside?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex shrink-0 items-center gap-2.5 pt-6 pr-10 pb-5 pl-8">
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex min-w-0 items-center gap-1.5">
          <h1 className="truncate text-[26px] leading-[31px] font-bold tracking-[-0.5px] text-fg">{title}</h1>
          {beside}
        </div>
        {detail && <p className="tabular text-[13px] text-muted">{detail}</p>}
      </div>
      {children}
    </div>
  );
}
