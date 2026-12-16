import { useEffect, useRef, type KeyboardEvent } from "react";
import { ZoomIn } from "lucide-react";
import { applySuggestedZooms, dismissZooms, suggestZooms, useSuggestedZooms, useZooms } from "../../lib/zooms";
import type { SuggestedZoom, TranscriptView } from "../../lib/types";
import { Button } from "../ui";

/** "1.24×" */
export const zoomLabel = (scale: number) => `${scale.toFixed(2).replace(/0$/, "")}×`;

export interface ZoomSuggestionState {
  /** Suggested sentences of the current words, or null when none are shown. */
  zooms: SuggestedZoom[] | null;
  /** What is waiting for the backend. */
  pending: "suggesting" | "applying" | null;
  suggest: () => Promise<void>;
  /** Resolves to whether the zooms were applied and the suggestions closed. */
  apply: () => Promise<boolean>;
  dismiss: () => void;
}

/**
 * Suggested punch-ins for the transcript. They belong to the words they were made for, so they hide when the speech
 * changes or is recognised again.
 */
export function useZoomSuggestions(view: TranscriptView | null): ZoomSuggestionState {
  const zooms = useSuggestedZooms(view?.key);
  const pending = useZooms((s) => s.pending);
  return { zooms, pending, suggest: async () => void (await suggestZooms()), apply: applySuggestedZooms, dismiss: dismissZooms };
}

/** Opens the suggestions; disabled with the reason while the words are incomplete or recognition runs. */
export function SuggestZoomsButton({ state, blocker }: { state: ZoomSuggestionState; blocker: string | null }) {
  return (
    <Button
      className="h-7 px-2 text-[12px]"
      data-suggest-zooms
      disabled={!!blocker || state.pending === "suggesting"}
      disabledReason={blocker ?? "Finding sentences to zoom on…"}
      title="Mark the sentences said with emphasis for a subtle zoom"
      onClick={state.suggest}
    >
      <ZoomIn size={14} /> Suggest zooms
    </Button>
  );
}

/**
 * The suggestions' bar above the text: how many, Dismiss and Apply. Apply takes focus when the
 * suggestions arrive, Esc dismisses them, and focus then returns to Suggest zooms.
 */
export function ZoomBar({ state, blocker }: { state: ZoomSuggestionState; blocker: string | null }) {
  const bar = useRef<HTMLDivElement>(null);
  const zooms = state.zooms;
  const shown = !!zooms;
  useEffect(() => {
    if (shown) bar.current?.querySelector<HTMLElement>("[data-zoom-apply]")?.focus();
  }, [shown]);
  if (!zooms) return null;
  const back = () => document.querySelector<HTMLElement>("[data-suggest-zooms]")?.focus();
  const dismiss = () => {
    state.dismiss();
    back();
  };
  const apply = async () => {
    const inside = !!document.activeElement?.closest("[data-zoom-bar]");
    if ((await state.apply()) && inside) back();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    dismiss();
  };
  const n = zooms.length;
  return (
    <div ref={bar} role="region" aria-label="Suggested zooms" data-zoom-bar className="flex shrink-0 items-center gap-2 border-b border-white/[.07] px-3.5 py-2" onKeyDown={onKeyDown}>
      <ZoomIn size={14} className="shrink-0 text-accent" aria-hidden />
      <span className="tabular flex-1 truncate text-[12px] text-muted">
        {n} sentence{n === 1 ? "" : "s"} marked
      </span>
      <Button className="h-7 px-2 text-[12px]" onClick={dismiss}>
        Dismiss
      </Button>
      <Button data-zoom-apply variant="primary" className="h-7 px-2.5 text-[12px]" disabled={!!blocker || state.pending === "applying"} disabledReason={blocker ?? "Applying…"} onClick={apply}>
        Apply {n} zoom{n === 1 ? "" : "s"}
      </Button>
    </div>
  );
}
