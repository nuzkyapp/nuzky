import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import type { Plugin } from "../../lib/plugins";
import { PluginMark } from "../panel/PluginsTab";
import { FadeImg } from "../ui";

/** The quiet 24 px icon buttons of a section header: keyframes and reset. */
export const QUIET = "size-6 rounded-md";

export const BODY = "scroll-shown flex min-h-0 flex-1 flex-col gap-2.5 overflow-x-hidden overflow-y-scroll pt-2.5 pb-2.5 pl-2.5";

/** The header of a plugin's settings or gallery page: its mark, its name, what is under it, and buttons at the right. */
export function PluginHeader({ plugin, detail, actions }: { plugin: Pick<Plugin, "name" | "error">; detail?: ReactNode; actions: ReactNode }) {
  return (
    <div className="mt-2.5 flex min-h-9 shrink-0 items-start gap-2.5 px-2.5">
      <PluginMark plugin={plugin} size={32} />
      <div className="min-w-0 flex-1">
        <div className="truncate text-[15px] leading-5 font-semibold tracking-[-0.015em] text-fg" title={plugin.name}>
          {plugin.name}
        </div>
        {detail}
      </div>
      <div className="-mr-1 flex shrink-0 items-center gap-0.5">{actions}</div>
    </div>
  );
}

export function InspectorHeader({
  icon: Icon,
  title,
  detail,
  more = detail,
  picture,
  actions,
}: {
  icon: LucideIcon;
  title: string;
  detail: string;
  more?: string;
  picture?: string | null;
  actions?: ReactNode;
}) {
  const pictured = picture !== undefined;
  return (
    <div className={`mt-2.5 flex h-9 shrink-0 items-center px-2.5 ${pictured ? "gap-2" : "gap-2.5"}`}>
      {pictured ? (
        <span className="relative size-9 shrink-0 overflow-hidden rounded-lg bg-stage outline outline-1 -outline-offset-1 outline-white/[.12]">
          {picture ? <FadeImg src={picture} alt="" className="size-full object-cover" /> : <Icon size={16} className="absolute inset-0 m-auto text-muted" />}
        </span>
      ) : (
        <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-white/[.08] text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.08)]">
          <Icon size={16} />
        </span>
      )}
      <div className="min-w-0 flex-1">
        <div className={`truncate font-semibold tracking-[-0.015em] text-fg ${pictured ? "text-[14px] leading-[18px]" : "text-[15px] leading-5"}`} title={title}>
          {title}
        </div>
        <div className="tabular mt-0.5 truncate text-[12px] leading-4 text-muted" title={more}>
          {detail}
        </div>
      </div>
      {actions && <div className="-mr-1 flex shrink-0 items-center gap-0.5">{actions}</div>}
    </div>
  );
}
