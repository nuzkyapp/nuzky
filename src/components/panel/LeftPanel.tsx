import { Languages, Mic, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useCover } from "../../lib/cover";
import { useDock } from "../../lib/dock";
import { openDub } from "../../lib/dub";
import { speechBlocker } from "../../lib/transcript";
import { GAP, PANE_MIN, RAIL } from "../../lib/layout";
import { useReels } from "../../lib/reels";
import { closeVoiceover, openVoiceover, useVoiceover } from "../../lib/voiceover";
import { useIntro } from "../../lib/intro";
import { wholeLength } from "../../lib/nextMove";
import { openLibrary, projectDuration, useEditor, type PanelTab } from "../../lib/store";
import { US, formatLength } from "../../lib/time";
import { CoverFrames } from "../cover/CoverFrames";
import { ReelTrim } from "../reels/ReelTrim";
import { ToolsPanel } from "../tools/ToolsPanel";
import { AiLock, Button, IconButton, LockReason, Splitter, TabPanel } from "../ui";
import { useCounted } from "../intro/IntroEditor";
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

const COUNT_MS = 600;
/** Slows down towards the result, but lets every second on the way be seen. */
const countDown = (t: number) => 1 - (1 - t) ** 2;
/** The finished edit whose result was counted down already, so it stands when Tools opens again. */
let counted: object | null = null;

/** Over Tools right after the intro: how much shorter the first edit made the video, counted down once. */
function FirstEdit({ over }: { over: boolean }) {
  const project = useEditor((s) => s.snap!.project);
  const [was, is] = [wholeLength(project), projectDuration(project)];
  const finished = useIntro((s) => s.finished);
  const [from, setFrom] = useState(() => (finished && counted !== finished ? was : is));
  useEffect(() => {
    counted = finished;
    setFrom(is);
  }, [finished, is]);
  const now = useCounted(from, COUNT_MS, countDown);
  const seconds = was < 100 * US;
  const text = (us: number) => (seconds ? String(Math.round(us / US)) : formatLength(us));
  const shorter = was - is > US / 2 && text(was) !== text(is);
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-1">
      <h2 className={`truncate leading-4 font-semibold ${shorter && !over ? "text-[13px] text-muted" : "text-[15px] text-fg"}`}>Your first edit is done</h2>
      {shorter && !over && <p data-first-edit aria-label={seconds ? `${text(was)} seconds became ${text(is)}` : `${text(was)} became ${text(is)}`} className="tabular truncate text-[20px] leading-[25px] font-semibold tracking-[-0.3px] text-fg">{seconds ? `${text(was)} seconds became ${text(now)}` : `${text(was)} became ${text(now)}`}</p>}
    </div>
  );
}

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
 * The library: its rail of tabs and the pane beside it, `width` wide, up to `max`. `folded`, while the AI panel is docked,
 * the pane opens from the rail and closes again; `over` where there is no room beside the rail, so it opens over the preview.
 */
/** Dub beside Voiceover, where people look for a voice; it asks before anything is sent. */
function DubButton() {
  const why = useEditor((s) => (s.snap ? speechBlocker(s.snap.project) : null));
  const dubbing = useEditor((s) => Object.values(s.jobs).some((j) => j.kind === "dub" && j.status === "running"));
  return (
    <Button className="mr-2 h-[26px] gap-1.5 px-2.5 text-[12px]" title="Your voice in another language" disabled={!!why || dubbing} disabledReason={why ?? "The video is being dubbed"} onClick={() => void openDub()}>
      <Languages size={13} /> Dub
    </Button>
  );
}

export function LeftPanel({ width, max, folded, over, railBelow, onResize, onReset }: { width: number; max: number; folded: boolean; over: boolean; railBelow: number; onResize: (w: number) => void; onReset: () => void }) {
  const tab = useEditor((s) => s.panelTab);
  const open = useEditor((s) => s.libraryOpen);
  // In the cover editor the library's place holds the frames for the cover; the tabs act on the video.
  const cover = useCover((s) => s.open);
  // Choosing reels, it holds the words of the reel shown, to trim.
  const reels = useReels((s) => s.open);
  const voiceover = useVoiceover((s) => s.phase !== "closed");
  const home = useEditor((s) => s.view === "home");
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const finished = useIntro((s) => !!s.finished && s.finished.epoch === epoch);
  const rail = useRef<HTMLDivElement>(null);
  // The voiceover gives the library back when another view takes the pane, the editor goes, or another project opens.
  useEffect(() => {
    if (reels || cover || home) void closeVoiceover();
  }, [reels, cover, home]);
  useEffect(() => () => void closeVoiceover(), [epoch]);
  // The library opened from its rail goes with the editor or the project. When the AI panel docks, it stays open only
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

  // The views that take the library's place have no tab, so they take the rail's place too; where the rail stands beside the
  // timeline as well, it stays, so the timeline does.
  const instead = (label: string, off: string, view: ReactNode) => (
    <div className="flex shrink-0 gap-1.5">
      {railBelow > 0 && <LibraryRail ref={rail} value={null} folded={false} below={railBelow} off={off} onChoose={() => {}} />}
      <aside className="pane toast-room flex shrink-0 flex-col overflow-hidden" style={{ width: railBelow > 0 ? width : width + RAIL + GAP }} aria-label={label}>
        {view}
      </aside>
    </div>
  );
  if (reels) return instead("Reel", "Leave reels first.", <AiLock><ReelTrim /></AiLock>);
  if (cover) return instead("Cover frames", "Close the cover editor first.", <CoverFrames format={cover} />);
  if (voiceover) return instead("Voiceover", "Close the voiceover first.", <AiLock><VoiceoverPanel /></AiLock>);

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
  const done = finished && tab === "tools";
  const label = LIBRARY_TABS.find((t) => t.id === tab)?.label;
  return (
    <aside
      data-spot="library"
      className={`relative flex shrink-0 gap-1.5 ${over ? "mr-1.5" : ""}`}
      onKeyDown={onKeyDown}
      onPointerDownCapture={touch}
      onClickCapture={touch}
      onKeyDownCapture={touch}
    >
      <LibraryRail ref={rail} value={shown ? tab : null} folded={folded} below={railBelow} onChoose={choose} />
      {shown && (
        <div
          data-library-pane
          className={`pane toast-room flex flex-col overflow-hidden ${
            over
              ? "absolute top-0 bottom-0 z-40 bg-[#1a1a1d] shadow-[0_1px_3px_rgb(0_0_0/.35),0_24px_56px_rgb(0_0_0/.55),inset_0_1px_0_rgb(255_255_255/.08)] outline-white/[.12]"
              : "shrink-0"
          }`}
          style={over ? { left: RAIL + GAP, width } : { width }}
        >
          <header className={`flex shrink-0 items-center gap-2 ${done && !over ? "pt-3 pr-1.5 pb-2 pl-3.5" : over ? "h-12 border-b border-white/[.07] pr-2 pl-4" : "h-10 pr-1.5 pl-3.5 [@media(max-height:720px)]:h-[34px]"}`}>
            {done ? <FirstEdit over={over} /> : <h2 className={`min-w-0 flex-1 truncate font-semibold text-fg ${over ? "text-[15px]" : "text-[13px]"}`}>{label}</h2>}
            {tab === "audio" && !done && (
              <>
              <LockReason.Provider value={null}>
                <Button className="h-[26px] gap-1.5 px-2.5 text-[12px]" title="Record your voice, or have your text read aloud" onClick={() => void openVoiceover()}>
                  <Mic size={13} /> Voiceover
                </Button>
              </LockReason.Provider>
              <DubButton />
              </>
            )}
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
      {over && open && (
        <div className="absolute top-0 bottom-0 z-40 flex" style={{ left: RAIL + GAP + width - 2 }}>
          <Splitter what="library" axis="x" grow={1} size={width} min={PANE_MIN.library} max={max} onResize={onResize} onReset={onReset} className="relative" />
        </div>
      )}
    </aside>
  );
}
