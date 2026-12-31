import { useRef } from "react";
import { useDockLayout, useWindowSize } from "../lib/dock";
import { GAP, MARGIN, PANE_MIN, RAIL, RAIL_WHOLE_H, paneLayout, setPane } from "../lib/layout";
import { useGlide } from "../lib/glide";
import { usePreview } from "../lib/preview";
import { useReels } from "../lib/reels";
import { useEditor } from "../lib/store";
import { DockDragLayer, DockedAiPanel, FloatingAiPanel } from "./ai/AiDock";
import { SharedColumn } from "./ai/SharedColumn";
import { AgentCursor } from "./AgentCursor";
import { IntroCaptions } from "./intro/IntroCaptions";
import { Arrive, IntroAi, IntroKeys, IntroTopBar, useArrivals, useIntroLayout } from "./intro/IntroEditor";
import { useIntro, useIntroStarts } from "../lib/intro";
import { Inspector } from "./inspector/Inspector";
import { LeftPanel } from "./panel/LeftPanel";
import { Preview } from "./preview/Preview";
import { LookList } from "./looks/LookList";
import { ReelList } from "./reels/ReelList";
import { Timeline } from "./timeline/Timeline";
import { TopBar } from "./TopBar";
import { Splitter } from "./ui";

function DragChip() {
  const drag = useEditor((s) => s.assetDrag);
  const asset = useEditor((s) => s.snap?.project.assets.find((a) => a.id === s.assetDrag?.assetId));
  if (!drag || !asset) return null;
  return (
    <div className="pointer-events-none fixed z-[120] rounded-lg bg-raised px-2.5 py-1 text-[12px] font-medium text-fg shadow-lg shadow-black/50 ring-1 ring-white/10" style={{ left: drag.x + 12, top: drag.y + 10 }}>
      {asset.name}
    </div>
  );
}

/** The editor of the open project. It stays behind the home screen, so going back keeps everything as it was. */
export default function Editor({ panes, dock }: { panes: ReturnType<typeof paneLayout>; dock: ReturnType<typeof useDockLayout> }) {
  const recovery = useEditor((s) => !!s.snap?.recovery);
  const home = useEditor((s) => s.view === "home");
  const launcherOpen = useEditor((s) => s.launcherOpen);
  // Choosing reels: the candidates in the timeline's place, the preview wide without the inspector.
  const reels = useReels((s) => s.open);
  const looks = useEditor((s) => s.comparing !== null);
  const full = usePreview((s) => s.full);
  const library = useEditor((s) => s.libraryOpen);
  const starts = useIntroStarts();
  const { intro, settling } = useIntroLayout();
  const root = useRef<HTMLDivElement>(null);
  const styles = useRef(false);
  if (intro) styles.current = intro.library;
  const arrives = useIntro((s) => s.finished !== null || s.skipped !== null);
  useArrivals(root, intro !== null, styles.current, settling, arrives && !dock.open && !reels);
  const sides = {
    paddingLeft: dock.open && dock.mode === "left" ? GAP : MARGIN,
    paddingRight: dock.open && (dock.mode === "right" || dock.mode === "inspector") ? GAP : MARGIN,
  };
  // In a low window the rail runs down beside the timeline, so its items stay as large and as far apart as in a high one.
  // The cover editor, reels and the voiceover take the rail's place, and the timeline is whole again.
  const railWhole = useWindowSize().h <= RAIL_WHOLE_H && !intro && !dock.libraryInline;
  const railRoom = useGlide(railWhole ? RAIL + GAP : 0, intro !== null);
  const timelineH = Math.round(useGlide(panes.timeline, intro !== null));
  const besideRail = { ...sides, paddingLeft: sides.paddingLeft + railRoom };
  return (
    <div ref={root} className="flex h-full flex-col" inert={recovery || home || launcherOpen || starts} aria-hidden={home || undefined}>
      {intro ? <IntroTopBar canAsk={intro.canAsk} /> : <TopBar />}
      {intro && <IntroKeys />}
      <div className="relative flex min-h-0 flex-1">
        {!intro && dock.open && dock.mode === "left" && <DockedAiPanel side="left" width={dock.width} />}
        <div className="flex min-w-0 flex-1 flex-col">
          {/* The 6 px gaps between the panes are their resize handles. */}
          <div className="relative flex min-h-0 flex-1" style={intro ? { paddingLeft: intro.left, paddingRight: intro.right } : sides}>
            {intro ? intro.captions && <IntroCaptions width={intro.panes.library} due={intro.step === "captions"} /> : (
            <Arrive plays={arrives && !styles.current} from="left" className="flex shrink-0">
            <LeftPanel
              width={panes.library}
              max={panes.max.library}
              folded={dock.folded}
              over={!dock.placed}
              railBelow={railWhole ? timelineH + GAP : 0}
              onResize={(w) => setPane("library", w)}
              onReset={() => setPane("library", null)}
            />
            </Arrive>
            )}
            {!intro && dock.placed && (
              <Splitter
                what="library"
                axis="x"
                grow={1}
                size={panes.library}
                min={PANE_MIN.library}
                max={panes.max.library}
                onResize={(w) => setPane("library", w)}
                onReset={() => setPane("library", null)}
                className="relative -mx-0.5"
              />
            )}
            <div data-settles className={`flex min-w-0 flex-1 ${intro || dock.placed || library ? "" : "toasts-over-preview"}`}>
              <Preview />
            </div>
            {!intro && !reels && !(dock.open && dock.mode === "inspector") && (
              <>
                <Splitter
                  what="inspector"
                  axis="x"
                  grow={-1}
                  size={panes.inspector}
                  min={PANE_MIN.inspector}
                  max={panes.max.inspector}
                  onResize={(w) => setPane("inspector", w)}
                  onReset={() => setPane("inspector", null)}
                  className="relative -mx-0.5"
                />
                <Arrive plays={arrives} from="right" className="flex shrink-0">
                  <Inspector width={panes.inspector} />
                </Arrive>
              </>
            )}
          </div>
          {intro ? <div className="h-1.5 shrink-0" /> : <Splitter
            what="timeline"
            axis="y"
            grow={-1}
            size={panes.timeline}
            min={PANE_MIN.timeline}
            max={panes.max.timeline}
            onResize={(h) => setPane("timeline", h)}
            onReset={() => setPane("timeline", null)}
            className="relative -my-0.5"
            style={{ marginLeft: railRoom }}
          />}
          <div className="shrink-0 pb-2" style={intro ? { paddingLeft: MARGIN, paddingRight: intro.aiSlot > 0 ? GAP : MARGIN } : besideRail}>
            {reels ? <ReelList height={timelineH} /> : looks ? <LookList height={timelineH} /> : <Timeline height={timelineH} />}
          </div>
        </div>
        <IntroAi width={intro?.panes.aiW ?? 0} slot={intro?.aiSlot ?? 0} shown={!!intro?.ai} leaves={!intro && !dock.open} />
        {!intro && dock.open && dock.mode === "right" && <DockedAiPanel side="right" width={dock.width} />}
        {!intro && dock.open && dock.mode === "inspector" && <SharedColumn width={panes.inspector} max={panes.max.inspector} />}
      </div>
      {/* Floating above the editor, it would float above the home screen and the full screen preview too; hidden there, it keeps what was typed. */}
      {!intro && dock.open && dock.mode === "float" && (
        <div hidden={home || full}>
          <FloatingAiPanel rect={dock.float} />
        </div>
      )}
      <DockDragLayer />
      <DragChip />
      <AgentCursor />
    </div>
  );
}
