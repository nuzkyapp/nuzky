import {
  ArrowLeftToLine,
  ArrowRightToLine,
  Aperture, AudioLines, AudioWaveform,
  Blend,
  Captions,
  ChevronLeft,
  Columns2,
  ChevronRight,
  ChevronsLeft,
  ChevronsRight,
  ClipboardCopy,
  ClipboardPaste,
  Copy,
  Crop,
  Download,
  Film,
  Folder,
  House,
  FolderInput,
  FolderOpen,
  Clapperboard,
  GalleryVerticalEnd,
  History,
  Image,
  Keyboard,
  LayoutTemplate,
  Link2,
  ListChecks,
  Maximize2,
  Mic,
  Music,
  Newspaper,
  Paintbrush,
  Palette,
  PanelLeftClose,
  PanelRightClose,
  Play,
  Rabbit,
  Repeat,
  Puzzle,
  QrCode,
  RectangleHorizontal,
  RectangleVertical,
  Redo2,
  RotateCwSquare,
  ScreenShare,
  Scissors,
  ScissorsLineDashed,
  SwatchBook,
  ScrollText,
  Settings,
  Shapes,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
  Snowflake,
  Square,
  ScanSearch,
  Sparkles,
  SquareDashed,
  Speech,
  SquareSplitHorizontal,
  Trash2,
  TrianglesCenterlineDashedHorizontal,
  TrianglesCenterlineDashedVertical,
  Turtle,
  Type,
  Undo2,
  Unlink,
  Upload,
  VolumeX,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
  Brush,
  Rows3,
  UserRound,
  UsersRound,
} from "lucide-react";
import { showObject } from "../components/inspector/Inspector";
import { api } from "./api";
import { startMarking } from "./object";
import { RESTS_IN_COVER, RESTS_IN_FULL, WORKS_IN_REELS, runAction } from "./actions";
import { addDraftFolder } from "./capcut";
import { openCover, useCover } from "./cover";
import { croppable } from "./cropUi";
import { ACTIONS, type ActionId } from "./keys";
import { fold, newProject, openProjectFile, pickOneVideo, pickVideosForNewProject, showHome, useLibrary } from "./library";
import { ANIMATIONS, DEFAULT_ANIMATION_US, FORMATS, TRANSITIONS } from "./presets";
import { switchBlocked } from "./timelines";
import { usePreview } from "./preview";
import { openReelsToFind, useReels } from "./reels";
import { chooseDeliverable, reelsBlocker } from "./deliverable";
import { TOOLS, withPeriod, type ToolId } from "./tools";
import { openPhone } from "./remote";
import { useSource } from "./source";
import { openSettings } from "./settings";
import { useSetup } from "./setup";
import { enhanceClips, isEnhanced } from "./enhance";
import { SPLITTING, splitSound, useSplitSound } from "./splitSound";
import { useSounds } from "./sounds";
import { useStickers } from "./stickers";
import { openStyle } from "./style";
import {
  AI_EDITING,
  exportBlocked,
  lockWhy,
  readOnlyWhy,
  addTransition,
  findClip,
  flipBlocker,
  flipSelection,
  freezeBlocker,
  mainCuts,
  nothingCopied,
  openLibrary,
  pasteAttributesBlocker,
  projectDuration,
  rotateBlocker,
  runningExports,
  rotateSelection,
  splitBlocker,
  splitSoundBlocker,
  transitionTarget,
  useEditor,
  type PanelTab,
} from "./store";
import { startIntro } from "./intro";
import type { AnimationKind, Clip, Project } from "./types";
import { setVoiceoverMode, useVoiceover } from "./voiceover";
import { chooseEarlier, earlierVersions, useUpdates } from "./updates";
import { hasNotes, openWhatsNew, useWhatsNew } from "./whatsNew";
import { hasTeams, openTeamHome, showTeam, useTeams } from "./teams";
import { moveBlocked, switchVideo, videoTeam } from "./teamVideo";
import { openTemplate } from "./template";
import { openSaveTemplate, showTemplates } from "./templates";
import { openYoutube } from "./youtube";

/** Where a command lives, as the palette groups them: the one home each feature has, then Nuzky itself. */
export type Section = "Tools" | "Selected clip" | "Timeline" | "Add" | "Preview" | "Deliver" | "App";

/** Something the palette finds by name: it runs, or the keyboard goes to the control that does it. */
export type Command = {
  id: string;
  label: string;
  section: Section;
  /** A few words after the name: where it lives or what it does. */
  detail: string;
  icon: LucideIcon;
  /** More words it is found by, in English and Czech. Words that mean it only together are joined by hyphens. */
  terms: string;
  /** What it is called on screen, its label when left out; none for one of many kinds, whose name alone more often means another action. */
  names?: string[];
  /** `run` alone changes the video or starts to, unlike one that shows, plays or opens something. */
  edits?: boolean;
  /** The editor's key action, whose keys the row shows. */
  key?: ActionId;
  /** It also works over the home screen; the others need the editor. */
  home?: boolean;
  /** Why it cannot run now, or null. */
  why: () => string | null;
  run: () => void;
};

const TOOL_TERMS: Record<ToolId, string> = {
  cleanup: "retakes pauses filler silence remove-pauses cut speech vyčistit řeč pauzy přeřeky vata",
  captions: "subtitles generate titulky vygenerovat",
  dub: "dubbing translate language voice elevenlabs dabing nadabovat přeložit jazyk",
  zooms: "zoom punch in přiblížit zoomy",
  beat: "music rhythm beats song hudba rytmus beat",
  reframe: "vertical 9:16 face crop vertikální obličej ořez",
  recap: "summary changes shrnutí rekapitulace",
};

/** The one-click edits of the whole video in the rail's Tools. */
export const TOOL_COMMANDS: Command[] = TOOLS.map((t) => ({
  id: `tool-${t.id}`,
  label: t.label,
  section: "Tools",
  detail: `Tools · ${t.detail[0].toLowerCase()}${t.detail.slice(1).replace(/\.$/, "")}`,
  icon: t.icon,
  terms: TOOL_TERMS[t.id],
  edits: true,
  why: () => {
    const why = t.why();
    return why && withPeriod(why);
  },
  run: t.run,
}));

const FULL = "Leave the full screen preview first.";
const sentence = (text: string) => `${text[0].toUpperCase()}${text.slice(1)}.`;
/** Changes the project, so the AI's lock holds it back. */
const EDITS = new Set<ActionId>(["split", "deleteLeft", "deleteRight", "freeze", "crop", "addTransition", "delete", "duplicate", "cut", "paste", "pasteAttributes", "undo", "redo", "import"]);
const opensDialog = (action: ActionId) => action === "import";

/** Why a key's action does nothing here and now, as what to do next; null when it would act. */
function whyNot(action: ActionId): string | null {
  const s = useEditor.getState();
  if (!s.snap) return "Open a project first.";
  const { project } = s.snap;
  if (useCover.getState().open && RESTS_IN_COVER.has(action)) return "Close the cover editor first.";
  if (useReels.getState().open && !WORKS_IN_REELS.has(action)) return "Leave reels first.";
  if (usePreview.getState().full && RESTS_IN_FULL.has(action)) return FULL;
  if (EDITS.has(action) && s.snap.readOnly) return readOnlyWhy(s.snap);
  if (EDITS.has(action) && lockWhy(s)) return lockWhy(s);
  const t = Math.round(s.timeUs);
  switch (action) {
    case "split":
    case "deleteLeft":
    case "deleteRight": {
      const blocker = splitBlocker(project, s.selection, t);
      return blocker && sentence(blocker);
    }
    case "freeze": {
      const blocker = freezeBlocker(project, s.selection, t);
      return blocker && sentence(blocker);
    }
    case "crop":
      return s.selection.length === 1 && croppable(s.selection[0]) ? null : "Select one video or picture first.";
    case "addTransition":
      return mainCuts(project).length ? null : "Put two clips on the main track first.";
    case "nextTimeline":
    case "previousTimeline":
      return s.snap.timelines.length > 1 ? (switchBlocked() ?? (s.aiRun && s.lockShown ? AI_EDITING : null)) : "This project has one timeline.";
    case "delete":
      return s.selection.length || s.cut ? null : "Select a clip first.";
    case "duplicate":
    case "copy":
    case "cut":
      return s.selection.length ? null : "Select a clip first.";
    case "paste":
      return s.clipboard ? null : nothingCopied();
    case "pasteAttributes":
      return pasteAttributesBlocker(project, s.selection, s.clipboard);
    case "export": {
      return runningExports(s.jobs).length > 0 ? null : exportBlocked(s) ?? (projectDuration(project) > 0 ? null : "Add a video or picture first.");
    }
    case "undo":
      return s.snap.canUndo ? null : "Nothing to undo.";
    case "redo":
      return s.snap.canRedo ? null : "Nothing to redo.";
  }
  return null;
}

type Keyed = { section: Section; detail: string; icon: LucideIcon; terms: string; label?: string; names?: string[] };

/** Each key's action with its section, where its button lives, its icon, the words it is found by, and a name of its own where the key's is too short to tell. */
const KEYED: Partial<Record<ActionId, Keyed>> = {
  playPause: { section: "Preview", detail: "Preview", icon: Play, terms: "start stop přehrát pustit zastavit pauza" },
  framePrev: { section: "Preview", detail: "Playhead", icon: ChevronLeft, terms: "step back předchozí snímek políčko zpět" },
  frameNext: { section: "Preview", detail: "Playhead", icon: ChevronRight, terms: "step forward další snímek políčko dopředu" },
  secondBack: { section: "Preview", detail: "Playhead", icon: ChevronsLeft, terms: "rewind zpět sekunda přetočit" },
  secondForward: { section: "Preview", detail: "Playhead", icon: ChevronsRight, terms: "dopředu sekunda přetočit" },
  cutPrev: { section: "Timeline", detail: "Playhead", icon: SkipBack, terms: "edge clip předchozí střih hrana klip" },
  cutNext: { section: "Timeline", detail: "Playhead", icon: SkipForward, terms: "edge clip další střih hrana klip" },
  goStart: { section: "Preview", detail: "Playhead", icon: ArrowLeftToLine, terms: "beginning playhead na začátek" },
  goEnd: { section: "Preview", detail: "Playhead", icon: ArrowRightToLine, terms: "playhead na konec" },
  mute: { section: "Preview", detail: "Preview", icon: VolumeX, terms: "sound volume unmute ztlumit zvuk hlasitost" },
  loop: { section: "Preview", detail: "Preview", icon: Repeat, terms: "repeat again cycle opakovat-přehrávání smyčka dokola přehrát-znovu" },
  slower: { section: "Preview", detail: "Preview", icon: Turtle, terms: "speed playback zpomalit pomaleji rychlost přehrávání" },
  faster: { section: "Preview", detail: "Preview", icon: Rabbit, terms: "speed playback zrychlit rychleji rychlost přehrávání" },
  fullScreen: { section: "Preview", detail: "Preview", icon: Maximize2, terms: "fullscreen celá obrazovka přes celou obrazovku" },
  previewWindow: { section: "Preview", detail: "Preview", icon: ScreenShare, terms: "second screen monitor display external pop out detach separate druhý monitor obrazovka samostatné vlastní okno náhled" },
  split: { section: "Timeline", detail: "Timeline", icon: Scissors, terms: "cut razor blade rozdělit rozstřihnout střih nůžky", names: ["Split"] },
  deleteLeft: { section: "Timeline", detail: "Timeline", icon: PanelLeftClose, terms: "trim start delete-left smazat-vlevo oříznout-začátek ustřihnout" },
  deleteRight: { section: "Timeline", detail: "Timeline", icon: PanelRightClose, terms: "trim end delete-right smazat-vpravo oříznout-konec ustřihnout" },
  freeze: { section: "Timeline", detail: "Timeline", icon: Snowflake, terms: "still hold zmrazit snímek zastavit obraz" },
  crop: { section: "Selected clip", detail: "Preview", icon: Crop, terms: "aspect ratio cut picture vertical square oříznout ořez poměr stran výřez" },
  addTransition: { section: "Timeline", detail: "Timeline", icon: Blend, terms: "dissolve fade cut přechod prolínačka střih" },
  delete: { section: "Timeline", detail: "Timeline", icon: Trash2, terms: "remove clip smazat odstranit vymazat klip" },
  duplicate: { section: "Timeline", detail: "Timeline", icon: Copy, terms: "copy clip duplikovat zdvojit klip" },
  copy: { section: "Selected clip", detail: "Clip menu", icon: ClipboardCopy, terms: "kopírovat zkopírovat klipy", label: "Copy clips" },
  cut: { section: "Selected clip", detail: "Clip menu", icon: ScissorsLineDashed, terms: "vyjmout klipy", label: "Cut clips" },
  paste: { section: "Selected clip", detail: "Clip menu", icon: ClipboardPaste, terms: "vložit klipy", label: "Paste clips" },
  pasteAttributes: { section: "Selected clip", detail: "Clip menu", icon: Paintbrush, terms: "style look vložit vlastnosti styl vzhled" },
  undo: { section: "Timeline", detail: "Timeline", icon: Undo2, terms: "back zpět vrátit krok" },
  redo: { section: "Timeline", detail: "Timeline", icon: Redo2, terms: "znovu opakovat krok" },
  zoomIn: { section: "Timeline", detail: "View", icon: ZoomIn, terms: "přiblížit časovou osu zvětšit", label: "Zoom the timeline in" },
  zoomOut: { section: "Timeline", detail: "View", icon: ZoomOut, terms: "oddálit časovou osu zmenšit", label: "Zoom the timeline out" },
  nextTimeline: { section: "Timeline", detail: "Timeline", icon: ArrowRightToLine, terms: "sequence tab switch další časová osa přepnout" },
  previousTimeline: { section: "Timeline", detail: "Timeline", icon: ArrowLeftToLine, terms: "sequence tab switch předchozí časová osa přepnout" },
  import: { section: "Add", detail: "Media", icon: Upload, terms: "add files video photo importovat přidat soubory média video fotky" },
  export: { section: "Deliver", detail: "Top bar", icon: Download, terms: "render save video exportovat uložit vyrenderovat" },
  aiPanel: { section: "App", detail: "Top bar", icon: Sparkles, terms: "agent chat claude codex chatgpt umělá inteligence asistent" },
};

/** Waits for what `selector` names to show, as a tab draws it, then moves the keyboard to it. */
function focusWhenShown(selector: string, fallback?: string, frames = 30) {
  const el = document.querySelector<HTMLElement>(selector);
  if (el) return el.focus();
  if (frames > 0) requestAnimationFrame(() => focusWhenShown(selector, fallback, frames - 1));
  else if (fallback) focusWhenShown(fallback);
}

/** Why the library's tabs are out of reach: the cover editor, reels and the voiceover take its place. */
function libraryWhy(): string | null {
  if (usePreview.getState().full) return FULL;
  if (useCover.getState().open) return "Close the cover editor first.";
  if (useReels.getState().open) return "Leave reels first.";
  if (useVoiceover.getState().phase !== "closed") return "Close the voiceover first.";
  return null;
}

/** A tab of the library, with the keyboard on the control that does the action, else on the tab. */
function tab(id: string, label: string, panelTab: PanelTab, icon: LucideIcon, terms: string, control?: string, open?: () => void): Command {
  const tabButton = `[role=tab][data-tab="${panelTab}"]`;
  const name = `${panelTab[0].toUpperCase()}${panelTab.slice(1)}`;
  return {
    id,
    label,
    section: "Add",
    detail: name === label ? "Library" : name,
    icon,
    terms,
    names: [label, name],
    why: libraryWhy,
    run: () => {
      openLibrary(panelTab);
      open?.();
      focusWhenShown(control ?? tabButton, tabButton);
    },
  };
}

const locked = () => lockWhy(useEditor.getState());

/** Why the control `selector` names cannot be pressed: what it says itself while disabled, as a sentence. */
function controlWhy(selector: string): string | null {
  const el = document.querySelector<HTMLButtonElement>(selector);
  if (!el) {
    if (useCover.getState().open) return "Close the cover editor first.";
    if (useReels.getState().open) return "Leave reels first.";
    return useSource.getState().asset ? "Go back to the timeline first." : "Not available here.";
  }
  // The full screen preview covers everything but its own controls.
  if (usePreview.getState().full && !el.closest("section[aria-label=Preview]")) return FULL;
  if (!el.disabled && el.getAttribute("aria-disabled") !== "true") return null;
  if (locked()) return locked();
  // "Rotate: select a clip first" names the button the row already names.
  const said = (el.title || el.getAttribute("aria-label") || "").replace(/^[^:]+:\s*/, "").replace(/\.$/, "");
  return said ? sentence(said) : null;
}

/** A button on screen, pressed as a click would, with the keyboard left on it. */
function button(id: string, label: string, section: Section, detail: string, icon: LucideIcon, terms: string, selector: string, edits = false): Command {
  return {
    id,
    label,
    section,
    detail,
    icon,
    terms,
    edits,
    why: () => controlWhy(selector),
    run: () => {
      const el = document.querySelector<HTMLElement>(selector);
      el?.focus();
      el?.click();
    },
  };
}


/** The editor's actions, the most used first, as ties keep this order. */
const COMMANDS: Command[] = [
  ...ACTIONS.filter((a) => KEYED[a.id]).map(
    (a): Command => {
      const { label = a.label, names = [], ...keyed } = KEYED[a.id]!;
      return { id: a.id, label, ...keyed, names: [label, a.label, ...names], edits: EDITS.has(a.id) && !opensDialog(a.id), key: a.id, why: () => whyNot(a.id), run: () => runAction(a.id) };
    },
  ),
  tab("captions", "Add captions", "captions", Captions, "generate subtitles auto přidat titulky vygenerovat automatické", "[data-generate-captions]"),
  tab("transcribe", "Transcribe speech", "transcript", ScrollText, "transcript text přepis přepsat řeč text mluvené slovo", "[data-transcribe]"),
  tab("text", "Add text", "text", Type, "title přidat text titulek nadpis popisek", "[data-text-preset]", () => useStickers.setState({ tab: "text" })),
  tab("shapes", "Add a shape", "text", Shapes, "shape rectangle box frame ellipse oval circle arrow line tvar obdélník rámeček elipsa ovál kruh šipka čára", "[data-shape]", () => useStickers.setState({ tab: "shapes" })),
  tab("music", "Add music", "audio", Music, "song audio hudba písnička skladba", "#library-panel-audio input", () => useSounds.setState({ tab: "music" })),
  tab("effects", "Add a sound effect", "audio", AudioLines, "sfx whoosh audio zvuk zvukový efekt", "#library-panel-audio input", () => useSounds.setState({ tab: "effects" })),
  tab("transitions", "Transitions", "transitions", Blend, "wipe slide zoom kinds přechody druhy", undefined),
  tab("videoEffects", "Effects", "effects", Aperture, "vhs glitch glow blur shake flash fisheye look efekty vzhled záblesk rozmazání třes", undefined),
  tab("filters", "Filters and LUTs", "filters", Palette, "color colour log lut grade filtr barvy barevné korekce", undefined),
  tab("adjustment", "Add adjustment layer", "filters", SlidersHorizontal, "adjustment layer grade colour over all clips vrstva úprav barevná korekce přes všechny klipy", "[data-add-adjustment]"),
  button("newTimeline", "New timeline", "Timeline", "Timeline", Rows3, "sequence second video vertical version duplicate nová časová osa druhé video na výšku kopie", "[data-new-timeline], [data-add-timeline]", true),
  {
    id: "splitScreen",
    label: "Split screen",
    section: "Selected clip",
    detail: "Inspector",
    icon: Columns2,
    terms: "side by side picture in picture pip layout collage rozdělená obrazovka vedle sebe pod sebou obraz v obraze koláž rozložení",
    why: () => {
      const s = useEditor.getState();
      if (usePreview.getState().full) return FULL;
      const n = s.selection.length;
      return n >= 2 && n <= 4 && document.querySelector("[data-split-screen]") ? null : "Select 2 to 4 video or image clips first.";
    },
    run: () => focusWhenShown("[data-split-screen] button"),
  },
  tab("plugins", "Plugins", "plugins", Puzzle, "plugin rozšíření doplňky", undefined),
  tab("media", "Media", "media", Film, "library files média knihovna soubory", undefined),
  button("detach", "Detach audio", "Selected clip", "Timeline", Unlink, "separate sound oddělit zvuk odpojit", "[data-detach-audio]", true),
  {
    id: "splitSound",
    label: "Split voice and background",
    section: "Selected clip",
    detail: "Inspector",
    icon: AudioWaveform,
    terms: "separate isolate vocals music stems noise remove music oddělit hlas od hudby pozadí odstranit hudbu zpěv ruch",
    edits: true,
    why: () => {
      const { snap, selection } = useEditor.getState();
      if (locked()) return locked();
      if (useSplitSound.getState().job) return `${SPLITTING}.`;
      const clips = snap ? selection.map((id) => findClip(snap.project, id)?.clip).filter((c) => !!c) : [];
      if (!snap || clips.length === 0) return "Select a clip with sound first.";
      const why = clips.map((c) => splitSoundBlocker(snap.project, c));
      return why.some((w) => w === null) ? null : `${why[0]}.`;
    },
    run: () => void splitSound(useEditor.getState().selection),
  },
  {
    id: "enhance",
    label: "Enhance",
    section: "Selected clip",
    detail: "Inspector",
    icon: ScanSearch,
    terms: "upscale sharpen enlarge restore old small blurry vylepšit zvětšit doostřit rozmazané staré video kvalita",
    edits: true,
    why: () => {
      const { snap, selection } = useEditor.getState();
      if (locked()) return locked();
      const clips = snap ? selection.map((id) => findClip(snap.project, id)) : [];
      const pictures = clips.filter((f) => f?.clip.content.type === "media" && f.track.kind === "video");
      if (pictures.length === 0) return "Select a video or image clip first.";
      return pictures.some((f) => !isEnhanced(f!.clip)) ? null : "This clip is enhanced already.";
    },
    run: () => void enhanceClips(useEditor.getState().selection),
  },
  {
    id: "cut-out-object",
    label: "Cut out object",
    section: "Selected clip",
    detail: "Inspector",
    icon: Brush,
    terms: "mask rotoscope brush remove background object vyříznout objekt štětec odstranit pozadí maska auto pes",
    edits: true,
    why: () => {
      const { snap, selection } = useEditor.getState();
      if (locked()) return locked();
      const found = snap && selection.length === 1 ? findClip(snap.project, selection[0]) : undefined;
      return found?.clip.content.type === "media" && found.track.kind === "video" ? null : "Select one video or image clip first.";
    },
    run: () => {
      const [clipId] = useEditor.getState().selection;
      // Without its model the section says how large that is and offers the download.
      showObject();
      void api.visionModels("object").then((m) => m.downloaded && !m.unavailable && startMarking(clipId));
    },
  },
  {
    id: "rotate",
    label: "Rotate 90°",
    section: "Selected clip",
    detail: "Clip menu",
    icon: RotateCwSquare,
    terms: "turn otočit natočit",
    edits: true,
    why: () => {
      const s = useEditor.getState();
      if (!s.snap) return "Open a project first.";
      if (useCover.getState().open) return "Close the cover editor first.";
      if (useReels.getState().open) return "Leave reels first.";
      if (usePreview.getState().full) return FULL;
      if (s.snap.readOnly) return readOnlyWhy(s.snap);
      if (locked()) return locked();
      const blocker = rotateBlocker(s.snap.project, s.selection);
      return blocker && sentence(blocker);
    },
    run: () => void rotateSelection(),
  },
  ...(
    [
      ["horizontal", "Flip horizontally", TrianglesCenterlineDashedVertical, "mirror left right zrcadlit převrátit vodorovně zrcadlově"],
      ["vertical", "Flip vertically", TrianglesCenterlineDashedHorizontal, "mirror upside down zrcadlit převrátit svisle vzhůru nohama"],
    ] as const
  ).map(
    ([axis, label, icon, terms]): Command => ({
      id: `flip-${axis}`,
      label,
      section: "Selected clip",
      detail: "Inspector",
      icon,
      terms,
      edits: true,
      why: () => {
        const s = useEditor.getState();
        if (!s.snap) return "Open a project first.";
        if (useCover.getState().open) return "Close the cover editor first.";
        if (useReels.getState().open) return "Leave reels first.";
        if (usePreview.getState().full) return FULL;
        if (s.snap.readOnly) return readOnlyWhy(s.snap);
        if (locked()) return locked();
        const blocker = flipBlocker(s.snap.project, s.selection);
        return blocker && sentence(blocker);
      },
      run: () => void flipSelection(axis),
    }),
  ),
  {
    ...button("voiceover", "Record voiceover", "Add", "Timeline", Mic, "microphone narration nahrát komentář mikrofon hlas", "[data-voiceover-button]"),
    // Its button closes the voiceover while it is open.
    why: () => (useVoiceover.getState().phase !== "closed" ? "The voiceover is open." : controlWhy("[data-voiceover-button]")),
    run: () => void setVoiceoverMode("record"),
  },
  {
    ...button("readAloud", "Read text aloud", "Add", "Timeline", Speech, "text to speech tts voice narration voiceover ai voice převod textu na řeč přečíst komentář hlas", "[data-voiceover-button]"),
    why: () => (useVoiceover.getState().phase !== "closed" ? "The voiceover is open." : controlWhy("[data-voiceover-button]")),
    run: () => void setVoiceoverMode("read"),
  },
  button("compare", "Compare before and after", "Preview", "Preview", SquareSplitHorizontal, "original colour porovnat před po originál barvy", "[data-compare]"),
  button("safeZone", "Safe zones for Reels and TikTok", "Preview", "Preview", SquareDashed, "safe area vertical-video bezpečná zóna reels tiktok", "[data-safe-zone]"),
  button("ratio", "Ratio", "Preview", "Preview", RectangleHorizontal, "format aspect vertical 9:16 16:9 formát poměr stran na výšku na šířku", "[data-ratio]"),
  button("quality", "Resolution and frame rate", "Deliver", "Top bar", SlidersHorizontal, "quality fps 1080p 4k kvalita rozlišení snímková frekvence", "[data-quality]"),
  button("versions", "Versions", "App", "Top bar", History, "history restore verze historie obnovit", "[data-versions]"),
  {
    id: "cover",
    label: "Make a cover",
    section: "Deliver",
    detail: "Cover",
    icon: Image,
    terms: "thumbnail obálka náhled titulní obrázek",
    why: () => {
      const s = useEditor.getState();
      if (useCover.getState().open) return "The cover editor is open.";
      if (useReels.getState().open) return "Leave reels first.";
      if (usePreview.getState().full) return FULL;
      return s.snap && projectDuration(s.snap.project) > 0 ? null : "Add a video or picture first.";
    },
    run: () => openCover(),
  },
  { id: "youtube", label: "Video from YouTube", section: "Add", detail: "Media", icon: Link2, terms: "download link odkaz stáhnout", why: locked, run: () => openYoutube() },
  {
    id: "reels",
    label: "Reels",
    section: "Deliver",
    detail: "Short clips of this video",
    icon: GalleryVerticalEnd,
    terms: "shorts tiktok moments clips vertical krátká videa momenty",
    why: () => {
      const s = useEditor.getState();
      if (!s.snap) return "Open a project first.";
      if (useReels.getState().open) return "Reels are open.";
      if (usePreview.getState().full) return FULL;
      const why = reelsBlocker(s.snap.project);
      return why && `${why}.`;
    },
    run: () => chooseDeliverable("reels"),
  },
  {
    id: "backToVideo",
    label: "Back to video",
    section: "Deliver",
    detail: "Leave reels or the cover",
    icon: Clapperboard,
    terms: "video timeline edit zpět střih",
    why: () => (useReels.getState().open || useCover.getState().open ? null : "The video is shown."),
    run: () => chooseDeliverable("video"),
  },
  {
    id: "cutLike",
    label: "Cut like a video…",
    section: "App",
    detail: "AI panel",
    icon: Clapperboard,
    terms: "template reel like similar copy-style šablona jako podobně podobný-styl vzor",
    why: () => (useEditor.getState().snap ? null : "Open a project first."),
    run: openTemplate,
  },
  {
    id: "saveTemplate",
    label: "Save as a template…",
    section: "App",
    detail: "Templates",
    icon: LayoutTemplate,
    terms: "template preset reuse format slots šablona uložit formát znovu-použít",
    why: () => {
      const { snap } = useEditor.getState();
      return snap && projectDuration(snap.project) > 0 ? null : "Add a video or picture first.";
    },
    run: () => {
      const { snap } = useEditor.getState();
      if (snap) openSaveTemplate({ path: snap.path, name: snap.project.name });
    },
  },
  { id: "templates", label: "New video from a template…", section: "App", detail: "Templates", home: true, icon: LayoutTemplate, terms: "template start preset šablona nové video začít", why: () => null, run: showTemplates },
  {
    id: "share",
    label: "Your phone",
    section: "App",
    detail: "Sign it in, or edit in its browser",
    icon: QrCode,
    terms: "qr code remote mobile share edit sync copy iphone android telefon mobil sdílet",
    home: true,
    why: () => null,
    run: openPhone,
  },
  { id: "settings", label: "Settings", section: "App", detail: "Settings", icon: Settings, terms: "preferences options nastavení předvolby", home: true, why: () => null, run: () => openSettings() },
  { id: "keys", label: "Keyboard shortcuts", section: "App", detail: "Settings", icon: Keyboard, terms: "keys hotkeys klávesové zkratky klávesy", home: true, why: () => null, run: () => openSettings("keyboard") },
  {
    id: "whatsNew",
    label: "What’s new",
    section: "App",
    detail: "Settings",
    home: true,
    icon: Newspaper,
    terms: "changelog release notes version novinky co je nového verze změny",
    why: () => (hasNotes(useWhatsNew.getState().version) ? null : "This version has no notes."),
    run: openWhatsNew,
  },
  {
    id: "goBack",
    label: "Go back to an earlier version…",
    section: "App",
    detail: "Settings",
    home: true,
    icon: Undo2,
    terms: "downgrade rollback previous-version older release vrátit-starší předchozí-verze",
    why: () => {
      const { install } = useUpdates.getState();
      return earlierVersions().length === 0 ? "There is no earlier version." : install ? "Another version is on its way." : null;
    },
    run: () => void chooseEarlier(),
  },
];

/** What each entry animation does, after its name in the palette. */
const ANIMATION_DETAIL: Record<AnimationKind, string> = {
  fade: "fade in",
  zoomIn: "slowly zoom in",
  zoomOut: "start close, pull back",
  slideUp: "slide in from below",
  slideDown: "slide in from above",
  slideLeft: "slide in from the right",
  slideRight: "slide in from the left",
  pop: "pop in with a bounce",
  typewriter: "type the text letter by letter",
  blur: "come into focus",
  rise: "rise from behind an edge",
  wipe: "wipe in from one side",
  bounce: "drop in and bounce",
  swing: "swing in like a sign",
  spin: "spin into place",
  flip: "flip over into place",
};

/** Whether a clip has the Animation tab: a video, a picture, a text or a shape; not sound, adjustment layers or graphics, which move by their scene. */
function animates(project: Project, clip: Clip): boolean {
  const c = clip.content;
  if (c.type === "text" || c.type === "shape") return true;
  return c.type === "media" && findClip(project, clip.id)?.track.kind !== "audio";
}

/** Why the selected clips cannot take an entry animation of `kind` now, or null. */
function animationWhy(kind: AnimationKind, textOnly: boolean): string | null {
  const s = useEditor.getState();
  if (!s.snap) return "Open a project first.";
  if (useCover.getState().open) return "Close the cover editor first.";
  if (useReels.getState().open) return "Leave reels first.";
  if (s.snap.readOnly) return readOnlyWhy(s.snap);
  if (lockWhy(s)) return lockWhy(s);
  const project = s.snap.project;
  const clips = s.selection.map((id) => findClip(project, id)?.clip).filter((c): c is Clip => !!c);
  if (!clips.length) return "Select a clip first.";
  if (!clips.some((c) => animates(project, c))) return "Select a video, picture, text or shape first.";
  if (textOnly && !clips.some((c) => c.content.type === "text")) return `${ANIMATIONS.find((a) => a.kind === kind)?.label} is for text. Select a text first.`;
  return null;
}

/** Each entry animation for the selected clips, at the inspector's length or the clip's, whichever is shorter. */
const ANIMATION_COMMANDS: Command[] = ANIMATIONS.map((a) => ({
  id: `animation:${a.kind}`,
  label: a.label,
  section: "Selected clip",
  detail: `Animation · ${ANIMATION_DETAIL[a.kind]}`,
  icon: Sparkles,
  terms: "animation animate in entry intro animace nájezd",
  names: [],
  edits: true,
  why: () => animationWhy(a.kind, !!a.textOnly),
  run: () => {
    const s = useEditor.getState();
    void s.edit((project) =>
      s.selection.flatMap((id) => {
        const clip = findClip(project, id)?.clip;
        if (!clip || !animates(project, clip) || (a.textOnly && clip.content.type !== "text")) return [];
        const durationUs = Math.min(DEFAULT_ANIMATION_US, Math.max(100_000, Math.floor(clip.durationUs / 100_000) * 100_000));
        return [{ type: "setAnimation", clipId: id, slot: "in", animation: { kind: a.kind, durationUs } } as const];
      }),
    );
  },
}));

/** Each transition kind, put on the cut the Transitions tab would name, which then opens. */
const TRANSITION_COMMANDS: Command[] = TRANSITIONS.map((t) => ({
  id: `transition:${t.kind}`,
  label: t.label,
  section: "Add",
  detail: "Transitions",
  icon: Blend,
  terms: "transition cut přechod střih",
  names: [],
  edits: true,
  why: () => whyNot("addTransition"),
  run: () => {
    const s = useEditor.getState();
    const target = s.snap && transitionTarget(s.snap.project, s.selection, s.cut, s.timeUs);
    if (target) void addTransition(target.clipId, t.kind);
  },
}));

const FORMAT_ICONS: Record<string, LucideIcon> = { "9:16": RectangleVertical, "16:9": RectangleHorizontal, "1:1": Square, "4:5": RectangleVertical };

const goHome = (page: "projects" | "drafts", filter = "all") => {
  useLibrary.setState({ page, filter, selection: [] });
  showHome();
};

/** Each team's Team home, and whose projects the home screen shows; nothing for somebody without a team. */
function homeTeamCommands(): Command[] {
  const { view, shown } = useTeams.getState();
  if (!view?.teams.length) return [];
  const common = { section: "App" as const, icon: House, home: true, why: () => null };
  return [
    ...view.teams.flatMap(({ team }): Command[] => [
      { ...common, id: `team:${team.id}`, label: view.teams.length > 1 ? `Team home of ${team.name}` : "Team home", detail: `What ${team.name} shares`, terms: "team company logos music templates style people tým firma", run: () => openTeamHome(team.id) },
      ...(shown === team.id ? [] : [{ ...common, id: `show:${team.id}`, label: `Show ${team.name}`, detail: "Its projects and things", terms: "team switch projects přepnout tým", run: () => (showTeam(team.id), goHome("projects")) }]),
    ]),
    ...(shown ? [{ ...common, id: "show:personal", label: "Show Personal", detail: "Your own projects and things", terms: "team switch personal projects přepnout osobní", run: () => (showTeam(null), goHome("projects")) }] : []),
  ];
}

/** What the home screen does, found from either screen: starting and opening projects, its pages and each collection. */
function homeCommands(): Command[] {
  const ready = () => null;
  return [
    ...FORMATS.map((f): Command => ({
      id: `new:${f.label}`,
      label: `New ${f.label} project`,
      section: "App",
      detail: f.hint,
      icon: FORMAT_ICONS[f.label] ?? RectangleHorizontal,
      terms: "empty new project start nový prázdný projekt",
      home: true,
      why: ready,
      run: () => newProject(f.width, f.height),
    })),
    { id: "fromVideos", label: "New project from videos…", section: "App", detail: "First video's format", icon: Film, terms: "start import nový projekt z videí", home: true, why: ready, run: () => void pickVideosForNewProject() },
    { id: "openFile", label: "Open project file…", section: "App", detail: "From anywhere", icon: FolderOpen, terms: "open file otevřít soubor projekt", home: true, why: ready, run: () => void openProjectFile() },
    { id: "fromDraft", label: "New project from a CapCut draft…", section: "App", detail: "Its cut, captions and zooms", icon: FolderInput, terms: "capcut draft import koncept", home: true, why: ready, run: () => void addDraftFolder() },
    { id: "reelsFromVideo", label: "Reels from a long video…", section: "App", detail: "The moments, found for you", icon: GalleryVerticalEnd, terms: "shorts tiktok moments new project krátká videa", home: true, why: ready, run: () => void pickOneVideo(openReelsToFind) },
    { id: "style", label: "Your style", section: "App", detail: "How your videos are cut", icon: SwatchBook, terms: "style edit md rules styl pravidla", home: true, why: ready, run: openStyle },
    { id: "drafts", label: "CapCut drafts", section: "App", detail: "Open one as a project", icon: Film, terms: "capcut draft koncepty", home: true, why: ready, run: () => goHome("drafts") },
    { id: "setup", label: "Get set up", section: "App", detail: "Models, music and your AI", icon: ListChecks, terms: "setup start models download nastavení modely", home: true, why: ready, run: () => useSetup.getState().openSetup() },
    { id: "intro", label: "Play the intro again", section: "App", detail: "On a new project with a video of yours", icon: Clapperboard, terms: "intro onboarding first cut help learn úvod průvodce začátek", home: true, why: ready, run: () => void startIntro() },
    ...homeTeamCommands(),
    ...useLibrary.getState().collections.map((c): Command => ({
      id: `collection:${c.id}`,
      label: c.name,
      section: "App",
      detail: "Collection",
      icon: Folder,
      terms: "collection folder kolekce složka",
      home: true,
      why: ready,
      run: () => goHome("projects", c.id),
    })),
  ];
}

/** Whose the open video is, for people in a team. */
function teamCommands(): Command[] {
  const state = useTeams.getState();
  if (!hasTeams(state)) return [];
  const now = videoTeam()?.team.id ?? null;
  const command = (team: string | null, name: string): Command => ({
    id: `video-for:${team ?? "personal"}`,
    label: team ? `Make this video for ${name}` : "Make this video personal",
    section: "App",
    detail: "Beside its name",
    icon: team ? UsersRound : UserRound,
    terms: "team switch personal company library style tým firma osobní přepnout",
    edits: true,
    why: () => (now === team ? "It already is." : moveBlocked()),
    run: () => void switchVideo(team),
  });
  return [...state.view!.teams.map(({ team }) => command(team.id, team.name)), command(null, "")];
}

/** What the palette offers over the editor, or only what works over the home screen, the more used first. */
export function paletteCommands(home: boolean): Command[] {
  const all = [...COMMANDS, ...TOOL_COMMANDS, ...ANIMATION_COMMANDS, ...TRANSITION_COMMANDS, ...teamCommands(), ...homeCommands()];
  return home ? all.filter((c) => c.home) : all;
}

const wordsOf = (text: string) => fold(text).split(/[^\p{L}\p{N}]+/u).filter(Boolean);

/** Edits that turn `a` into `b`, a swap of two neighbouring letters counting as one. */
export function distance(a: string, b: string): number {
  const d = Array.from({ length: a.length + 1 }, (_, i) => Array.from({ length: b.length + 1 }, (_, j) => (i === 0 ? j : j === 0 ? i : 0)));
  for (let i = 1; i <= a.length; i++)
    for (let j = 1; j <= b.length; j++) {
      d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) d[i][j] = Math.min(d[i][j], d[i - 2][j - 2] + 1);
    }
  return d[a.length][b.length];
}

type SearchWord = { word: string; /** What it scores typed whole. */ whole: 3 | 4 | 5 };
const searchWords = (c: Command): SearchWord[] => {
  const strong = c.terms.split(" ").filter((term) => !term.includes("-"));
  const joined = c.terms.split(" ").filter((term) => term.includes("-"));
  return [
    ...wordsOf([c.label, ...strong].join(" ")).map((word) => ({ word, whole: 5 as const })),
    ...wordsOf(joined.join(" ")).map((word) => ({ word, whole: 4 as const })),
    ...wordsOf(c.detail).map((word) => ({ word, whole: 3 as const })),
  ];
};

/**
 * How well a typed word matches a word of the command: 5 the word, 4 when it means the command only with others, 3 when
 * it only says where the command lives or what it does, 3 its start, 2 inside it, 1 its start with a typo (one from four
 * letters, two from eight), 0 not at all.
 */
function wordScore(typed: string, { word, whole }: SearchWord): number {
  if (word === typed) return whole;
  if (word.startsWith(typed)) return 3;
  if (typed.length >= 3 && word.includes(typed)) return 2;
  if (typed.length < 4) return 0;
  const allowed = typed.length >= 8 ? 2 : 1;
  for (let n = typed.length - 1; n <= typed.length + 1; n++) if (n <= word.length && distance(typed, word.slice(0, n)) <= allowed) return 1;
  return 0;
}

export type Found = { command: Command; score: number; /** Every typed word matched without a typo. */ exact: boolean };

/**
 * The commands every typed word matches, the one Enter should run first: by name, detail or the words they are found
 * by, ignoring case and accents, a part of a word or a word with a typo. The best match goes first, matches with a typo
 * last. Of equal matches one that can run now goes first, then one that leaves the video as it is, then the more used.
 */
export function findCommands(query: string, commands: Command[]): Found[] {
  const typed = wordsOf(query);
  if (typed.length === 0) return [];
  const whole = fold(query.trim());
  return commands
    .flatMap((command) => {
      const words = searchWords(command);
      const scores = typed.map((t) => Math.max(0, ...words.map((w) => wordScore(t, w))));
      if (scores.some((s) => s === 0)) return [];
      const names = (command.names ?? [command.label]).map(fold);
      const named = names.includes(whole) ? 6 : names.some((name) => name.startsWith(whole)) ? 3 : 0;
      return [{ command, score: scores.reduce((a, b) => a + b, 0) + named, exact: scores.every((s) => s >= 2), off: command.why() !== null }];
    })
    .sort((a, b) => Number(b.exact) - Number(a.exact) || b.score - a.score || Number(a.off) - Number(b.off) || Number(!!a.command.edits) - Number(!!b.command.edits));
}
