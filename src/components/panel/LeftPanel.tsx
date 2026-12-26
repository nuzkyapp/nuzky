import { X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef } from "react";
import { useCover } from "../../lib/cover";
import { useDock } from "../../lib/dock";
import { GAP, PANE_MIN, RAIL } from "../../lib/layout";
import { useReels } from "../../lib/reels";
import { closeVoiceover, useVoiceover } from "../../lib/voiceover";
import { openLibrary, useEditor, type PanelTab } from "../../lib/store";
import { CoverFrames } from "../cover/CoverFrames";
import { ReelTrim } from "../reels/ReelTrim";
import { ToolsPanel } from "../tools/ToolsPanel";
import { AiLock, IconButton, Splitter, TabPanel } from "../ui";
import { AudioTab } from "./AudioTab";
import { CaptionsTab } from "./CaptionsTab";
import { EffectsTab } from "./EffectsTab";
import { FiltersTab } from "./FiltersTab";
import { LIBRARY_TABS, LibraryRail } from "./LibraryRail";
import { MediaTab } from "./MediaTab";
import { PluginsTab } from "./PluginsTab";
import { TextTab } from "./TextTab";
import { TranscriptTab } from "./TranscriptTab";
import { TransitionsTab } from "./TransitionsTab";
import { VoiceoverPanel } from "./VoiceoverPanel";

const closeLibrary = () => useEditor.setState({ libraryOpen: false });

/** The cover editor, reels and the voiceover take the library's pane, so a docked AI column needs room for it beside the rail. */
function keepInline() {
  const inline = !!useCover.getState().open || useReels.getState().open || useVoiceover.getState().phase !== "closed";
  if (useDock.getState().libraryInline !== inline) useDock.setState({ libraryInline: inline });
}
useCover.subscribe(keepInline);
useReels.subscribe(keepInline);
useVoiceover.subscribe(keepInline);
const JUST_WORKED_MS = 2000;

/**
 * The library: its rail of tabs and the pane beside it. `folded`, while the AI panel is docked, the pane leaves the layout
 * and opens over the preview from the rail, `width` wide, up to `max`.
 */
export function LeftPanel({ width, max, folded, onResize, onReset }: { width: number; max: number; folded: boolean; onResize: (w: number) => void; onReset: () => void }) {
  const tab = useEditor((s) => s.panelTab);
  const open = useEditor((s) => s.libraryOpen);
  // In the cover editor the library's place holds the frames for the cover; the tabs act on the video.
  const cover = useCover((s) => s.open);
  // Choosing reels, it holds the words of the reel shown, to trim.
  const reels = useReels((s) => s.open);
  const voiceover = useVoiceover((s) => s.phase !== "closed");
  const home = useEditor((s) => s.view === "home");
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const rail = useRef<HTMLDivElement>(null);
  // The voiceover gives the library back when another view takes the pane, the editor goes, or another project opens.
  useEffect(() => {
    if (reels || cover || home) void closeVoiceover();
  }, [reels, cover, home]);
  useEffect(() => () => void closeVoiceover(), [epoch]);
  // The library opened over the preview goes with the editor or the project. When the AI panel docks, it stays open only
  // where the person just worked in it, such as Translate in Captions, which opens the panel.
  useEffect(() => {
    if (home) closeLibrary();
  }, [home]);
  useEffect(closeLibrary, [epoch]);
  const touched = useRef(-Infinity);
  const touch = () => {
    touched.current = performance.now();
    if (!folded && !useEditor.getState().libraryOpen) useEditor.setState({ libraryOpen: true });
  };
  const wasFolded = useRef(folded);
  useLayoutEffect(() => {
    if (folded && !wasFolded.current && performance.now() - touched.current > JUST_WORKED_MS) closeLibrary();
    wasFolded.current = folded;
  }, [folded]);

  // The views that take the library's place have no tab, so they take the rail's place too.
  const whole = width + RAIL + GAP;
  if (reels)
    return (
      <aside className="pane flex shrink-0 flex-col overflow-hidden" style={{ width: whole }} aria-label="Reel">
        <AiLock>
          <ReelTrim />
        </AiLock>
      </aside>
    );
  if (cover)
    return (
      <aside className="pane flex shrink-0 flex-col overflow-hidden" style={{ width: whole }} aria-label="Cover frames">
        <CoverFrames format={cover} />
      </aside>
    );
  if (voiceover)
    return (
      <aside className="pane flex shrink-0 flex-col overflow-hidden" style={{ width: whole }} aria-label="Voiceover">
        <AiLock>
          <VoiceoverPanel />
        </AiLock>
      </aside>
    );

  const shown = !folded || open;
  const choose = (id: PanelTab, keyboard: boolean) => {
    if (!folded) return useEditor.setState({ panelTab: id });
    if (open && id === tab) return closeLibrary();
    openLibrary(id);
    // From the keyboard, the keys go on into the library that opened.
    if (keyboard) requestAnimationFrame(() => document.querySelector<HTMLElement>("[data-library-pane] [role=tabpanel] :is(button, input, [tabindex='0']):not([disabled])")?.focus());
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "Escape" || !folded || !open) return;
    e.preventDefault();
    e.stopPropagation();
    closeLibrary();
    rail.current?.querySelector<HTMLElement>(`[data-tab="${tab}"]`)?.focus();
  };
  const label = LIBRARY_TABS.find((t) => t.id === tab)?.label;
  return (
    <aside
      data-tour="library"
      className={`relative flex shrink-0 gap-1.5 ${folded ? "mr-1.5" : ""}`}
      onKeyDown={onKeyDown}
      onPointerDownCapture={touch}
      onClickCapture={touch}
      onKeyDownCapture={touch}
    >
      <LibraryRail ref={rail} value={shown ? tab : null} folded={folded} onChoose={choose} />
      {shown && (
        <div
          data-library-pane
          className={`pane flex flex-col overflow-hidden ${
            folded
              ? "absolute top-0 bottom-0 z-40 bg-[#1a1a1d] shadow-[0_1px_3px_rgb(0_0_0/.35),0_24px_56px_rgb(0_0_0/.55),inset_0_1px_0_rgb(255_255_255/.08)] outline-white/[.12]"
              : "shrink-0"
          }`}
          style={folded ? { left: RAIL + GAP, width } : { width }}
        >
          <header className={`flex shrink-0 items-center gap-2 ${folded ? "h-12 border-b border-white/[.07] pr-2 pl-4" : "h-10 pr-1.5 pl-3.5"}`}>
            <h2 className={`min-w-0 flex-1 truncate font-semibold text-fg ${folded ? "text-[15px]" : "text-[13px]"}`}>{label}</h2>
            {folded && (
              <IconButton
                label="Close library (Esc)"
                onClick={() => {
                  closeLibrary();
                  rail.current?.querySelector<HTMLElement>(`[data-tab="${tab}"]`)?.focus();
                }}
                className="h-7 w-7"
              >
                <X size={15} />
              </IconButton>
            )}
          </header>
          <TabPanel group="library" id={tab} className="flex min-h-0 flex-1 flex-col">
            <AiLock>
              {tab === "media" && <MediaTab />}
              {tab === "audio" && <AudioTab />}
              {tab === "text" && <TextTab />}
              {tab === "captions" && <CaptionsTab />}
              {tab === "transcript" && <TranscriptTab />}
              {tab === "transitions" && <TransitionsTab />}
              {tab === "effects" && <EffectsTab />}
              {tab === "filters" && <FiltersTab />}
              {tab === "plugins" && <PluginsTab />}
              {tab === "tools" && <ToolsPanel />}
            </AiLock>
          </TabPanel>
        </div>
      )}
      {folded && open && (
        <div className="absolute top-0 bottom-0 z-40 flex" style={{ left: RAIL + GAP + width - 2 }}>
          <Splitter what="library" axis="x" grow={1} size={width} min={PANE_MIN.library} max={max} onResize={onResize} onReset={onReset} className="relative" />
        </div>
      )}
    </aside>
  );
}
