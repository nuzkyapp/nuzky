import { Blend, Captions, Film, Music, Palette, Puzzle, ScrollText, Type, Wand } from "lucide-react";
import type { Ref } from "react";
import { RAIL } from "../../lib/layout";
import type { PanelTab } from "../../lib/store";
import { SegThumb, tabIds, tabListKeys } from "../ui";

// CapCut's order; Tools, one click on the whole video, after a gap.
export const LIBRARY_TABS: { id: PanelTab; label: string; icon: typeof Film }[] = [
  { id: "media", label: "Media", icon: Film },
  { id: "audio", label: "Audio", icon: Music },
  { id: "text", label: "Text", icon: Type },
  { id: "captions", label: "Captions", icon: Captions },
  { id: "transcript", label: "Transcript", icon: ScrollText },
  { id: "transitions", label: "Transitions", icon: Blend },
  { id: "filters", label: "Filters", icon: Palette },
  { id: "plugins", label: "Plugins", icon: Puzzle },
  { id: "tools", label: "Tools", icon: Wand },
];

const IDS = LIBRARY_TABS.map((t) => t.id);

/**
 * The library's tabs as a rail, icon over label. `value` is the tab shown, or null while the library is folded and closed.
 * Beside the library, selection follows focus; folded, ↑/↓ only move focus and Enter or a click opens or closes it.
 */
export function LibraryRail({ ref, value, folded, onChoose }: { ref: Ref<HTMLDivElement>; value: PanelTab | null; folded: boolean; onChoose: (id: PanelTab, keyboard: boolean) => void }) {
  return (
    <div
      ref={ref}
      role="tablist"
      aria-label="Library"
      aria-orientation="vertical"
      data-folded={folded || undefined}
      onKeyDown={tabListKeys(IDS, value, (id) => onChoose(id, true), { vertical: true, follow: !folded })}
      className="pane relative flex shrink-0 flex-col overflow-y-auto px-0.5 py-1"
      style={{ width: RAIL }}
    >
      <SegThumb value={value} className="rounded-[10px] bg-white/[.11]" />
      {LIBRARY_TABS.map((t) => {
        const on = value === t.id;
        return (
          <button
            key={t.id}
            type="button"
            role="tab"
            id={tabIds("library", t.id).tab}
            data-tab={t.id}
            data-seg={t.id}
            aria-selected={on}
            aria-controls={on ? tabIds("library", t.id).panel : undefined}
            tabIndex={(value ?? IDS[0]) === t.id ? 0 : -1}
            onClick={(e) => onChoose(t.id, e.detail === 0)}
            className={`relative flex min-h-[31px] flex-[0_1_48px] flex-col items-center justify-center gap-0.5 rounded-[10px] text-[11px] leading-[13px] font-medium tracking-[-0.02em] whitespace-nowrap transition-colors duration-[120ms] ease-out ${
              t.id === "tools" ? "mt-1.5" : ""
            } ${on ? "text-fg" : "text-fg/70 hover:text-fg"}`}
          >
            <t.icon size={16} className={`shrink-0 transition-colors duration-[120ms] ease-out ${on ? "text-accent" : ""}`} />
            <span>{t.label}</span>
          </button>
        );
      })}
    </div>
  );
}
