import { Aperture, Blend, Captions, Clapperboard, Music2, Palette, Puzzle, ScrollText, Type, WandSparkles } from "lucide-react";
import { Fragment, useLayoutEffect, useRef, useState, type Ref } from "react";
import { RAIL } from "../../lib/layout";
import type { PanelTab } from "../../lib/store";
import { SegThumb, tabIds, tabListKeys } from "../ui";

// CapCut's order; Tools, one click on the whole video, under a hairline.
export const LIBRARY_TABS: { id: PanelTab; label: string; icon: typeof Clapperboard }[] = [
  { id: "media", label: "Media", icon: Clapperboard },
  { id: "audio", label: "Audio", icon: Music2 },
  { id: "text", label: "Text", icon: Type },
  { id: "captions", label: "Captions", icon: Captions },
  { id: "transcript", label: "Transcript", icon: ScrollText },
  { id: "transitions", label: "Transitions", icon: Blend },
  { id: "effects", label: "Effects", icon: Aperture },
  { id: "filters", label: "Filters", icon: Palette },
  { id: "plugins", label: "Plugins", icon: Puzzle },
  { id: "tools", label: "Tools", icon: WandSparkles },
];

const IDS = LIBRARY_TABS.map((t) => t.id);

/** The least height for the labels under the icons. In less, as when the timeline is dragged up, the icons' tooltips name them. */
const LABELS_MIN = 400;

/**
 * The library's tabs as a rail, icon over label. `below`: how far it runs on under the library, beside the timeline. `off`: why no tab opens now, as in the cover editor. `value` is the tab shown, or null while the library is folded and closed.
 * Beside the library, selection follows focus; folded, ↑/↓ only move focus and Enter or a click opens or closes it.
 */
export function LibraryRail({ ref, value, folded, below, off, onChoose }: { ref: Ref<HTMLDivElement>; value: PanelTab | null; folded: boolean; below: number; off?: string; onChoose: (id: PanelTab, keyboard: boolean) => void }) {
  const list = useRef<HTMLDivElement>(null);
  const [bare, setBare] = useState(false);
  useLayoutEffect(() => {
    const el = list.current!;
    const measure = () => setBare(el.clientHeight < LABELS_MIN);
    measure();
    const resized = new ResizeObserver(measure);
    resized.observe(el);
    return () => resized.disconnect();
  }, []);
  return (
    <div ref={ref} className="pane shrink-0 overflow-hidden [container-type:size]" style={{ width: RAIL, height: `calc(100% + ${below}px)` }}>
      <div
        ref={list}
        role="tablist"
        aria-label="Library"
        aria-orientation="vertical"
        data-folded={folded || undefined}
        onKeyDown={tabListKeys(IDS, value, (id) => onChoose(id, true), { vertical: true, follow: !folded && !off })}
        className="relative flex h-full flex-col items-center gap-0.5 no-scrollbar overflow-x-hidden overflow-y-auto px-[2px] py-2 [@container(max-height:380px)]:py-1"
      >
        <SegThumb value={value} className="rounded-[10px] bg-white/[.12]" />
        {LIBRARY_TABS.map((t) => {
          const on = value === t.id;
          return (
            <Fragment key={t.id}>
              {t.id === "tools" && <span aria-hidden className="h-px w-7 shrink-0 bg-white/10" />}
              <button
                type="button"
                role="tab"
                id={tabIds("library", t.id).tab}
                data-tab={t.id}
                data-seg={t.id}
                aria-selected={on}
                aria-label={bare ? t.label : undefined}
                aria-disabled={!!off || undefined}
                title={off ?? (bare ? t.label : undefined)}
                aria-controls={on ? tabIds("library", t.id).panel : undefined}
                tabIndex={(value ?? IDS[0]) === t.id ? 0 : -1}
                onClick={off ? undefined : (e) => onChoose(t.id, e.detail === 0)}
                className={`group relative flex min-h-7 w-full flex-[0_1_47px] flex-col items-center justify-center gap-[5px] rounded-[10px] [@container(max-height:470px)]:gap-0.5 text-[11px] leading-[13px] font-medium tracking-[-0.045em] whitespace-nowrap transition-colors duration-[120ms] ease-out ${
                  off ? "cursor-not-allowed text-muted opacity-40" : on ? "text-fg" : "text-muted hover:text-fg"
                }`}
              >
                <t.icon size={18} className={`shrink-0 transition-colors duration-[120ms] ease-out ${on ? "text-white" : off ? "text-fg/80" : "text-fg/80 group-hover:text-fg"}`} />
                {!bare && <span>{t.label}</span>}
              </button>
            </Fragment>
          );
        })}
      </div>
    </div>
  );
}
