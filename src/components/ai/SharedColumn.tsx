import { useRef } from "react";
import { useDock } from "../../lib/dock";
import { GAP, PANE_MIN, setPane } from "../../lib/layout";
import { useReels } from "../../lib/reels";
import { Inspector } from "../inspector/Inspector";
import { Splitter } from "../ui";
import { AiPanel, SharedColumnHeader } from "./AiPanel";

/**
 * The right column the AI shares with the inspector, as wide as the inspector, which resizing it resizes: a switch in its
 * header shows the conversation or the inspector. Reels hide the inspector, so there it shows the conversation alone.
 */
export function SharedColumn({ width, max }: { width: number; max: number }) {
  const panel = useRef<HTMLElement>(null);
  const column = useDock((s) => s.column);
  const reels = useReels((s) => s.open);
  return (
    <div data-dock-slot="inspector" className="relative flex shrink-0 flex-col pr-1.5 pb-1.5" style={{ width: width + GAP }}>
      <div aria-hidden className="pane absolute top-0 right-1.5 bottom-1.5 left-0" />
      {column === "inspector" && !reels ? (
        <section ref={panel} className="pane relative flex min-h-0 flex-1 flex-col overflow-hidden">
          <SharedColumnHeader panel={panel} />
          <div className="flex min-h-0 flex-1 [&>aside]:min-h-0 [&>aside]:flex-1 [&>aside]:rounded-none [&>aside]:bg-transparent [&>aside]:outline-0">
            <Inspector width={width} />
          </div>
        </section>
      ) : (
        <AiPanel panelRef={panel} shared={!reels} className="relative min-h-0 flex-1" />
      )}
      <Splitter
        what="AI panel"
        axis="x"
        grow={-1}
        size={width}
        min={PANE_MIN.inspector}
        max={max}
        onResize={(w) => setPane("inspector", w)}
        onReset={() => setPane("inspector", null)}
        className="absolute top-0 bottom-1.5 -left-2"
      />
    </div>
  );
}
