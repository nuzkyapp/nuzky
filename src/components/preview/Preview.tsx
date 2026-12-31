import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useFrameStream, useKeptShape } from "../../lib/frameStream";
import { glowFade, makeGlow, type GlowLayout } from "../../lib/glow";
import { AudioLines, Maximize2, Minimize2, Repeat, SkipBack, SkipForward, ScreenShare, SquareDashed, SquareSplitHorizontal, Volume2, VolumeX, X } from "lucide-react";
import { api } from "../../lib/api";
import { useCover } from "../../lib/cover";
import { finishCrop } from "../../lib/cropUi";
import { stopPickingScreen, useKey } from "../../lib/chromaKey";
import { stopPicking, useFollow } from "../../lib/follow";
import { stopMarking, useObject } from "../../lib/object";
import { toggleCompare, toggleFullPreview, toggleLoop, toggleMuted, usePreview } from "../../lib/preview";
import { isGraded } from "../../lib/looks";
import { useMaskUi } from "../../lib/maskUi";
import { togglePreviewWindow, usePreviewWindow } from "../../lib/previewWindow";
import { pictureAspect, useReels } from "../../lib/reels";
import { closeSource, seekSource, sourceDuration, toggleSourcePlay, useSource } from "../../lib/source";
import { projectDuration, useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import { CoverBar, CoverStage } from "../cover/CoverStage";
import { CropGuide, ReelBar } from "../reels/ReelBar";
import { AiRunCapsule } from "../AiRunCapsule";
import { CropOverlay, CropStatus, useCropAspect } from "./CropOverlay";
import { CompareDivider } from "./CompareDivider";
import { PlayButton, TIMELINE_EMPTY, TimeFace, labelOr } from "./Transport";
import { IconButton, LockReason, RangeInput, trapTab } from "../ui";
import { TRANSPORT, TRANSPORT_FG, TRANSPORT_ICON } from "../../lib/layout";
import { KindIcon } from "../panel/assets";
import { FollowPicker, FollowStatus } from "./FollowPicker";
import { LayerOverlay } from "./LayerOverlay";
import { MaskOverlay } from "./MaskOverlay";
import { MaskPen, MaskPenStatus } from "./MaskPen";
import { ObjectBrush, ObjectBrushStatus } from "./ObjectBrush";
import { EmptyShotHint } from "./EmptyShotHint";
import { PreviewDrop } from "./PreviewDrop";
import { ScreenPicker, ScreenPickerStatus } from "./ScreenPicker";
import { RatioMenu } from "./RatioMenu";
import { SafeZone } from "./SafeZone";
import { SpeedMenu } from "./SpeedMenu";
import { FacesStatus } from "./FacesStatus";
import { ReframeStatus } from "./ReframeStatus";
import { SplitSoundStatus } from "./SplitSoundStatus";
import { VoiceoverCountdown } from "../panel/VoiceoverPanel";
import { useKeyLabels } from "../../lib/keys";
import { useMove } from "../../lib/intro";
import { WaitingCaption } from "../intro/IntroCaptions";
import { IntroSkipped } from "../intro/IntroSkipped";
import { useCounted } from "../intro/IntroEditor";

const SAFE_ZONE_KEY = "nuzky.safeZone";

/** The project's playhead follows the frames while playing. */
const followPlayhead = (t: number, playing: boolean, generation: number) => {
  // A frame drawn before a pause or a seek can arrive after it; the pause or the seek already set the time.
  const s = useEditor.getState();
  if (playing && s.playing && generation >= s.generation) useEditor.setState({ timeUs: t });
};

/** Playhead time and length; the only part of the preview that follows playback frame by frame. */
function Timecode({ duration, lengthClass = "@max-[620px]:hidden" }: { duration: number; lengthClass?: string }) {
  return <TimeFace now={formatTime(useEditor((s) => s.timeUs))} length={formatTime(duration)} lengthClass={lengthClass} />;
}

/** The intro's transport: the time and Play, and nothing else to learn yet. */
function IntroTransport({ duration }: { duration: number }) {
  const { withKey } = useKeyLabels();
  const playing = useEditor((s) => s.playing);
  const label = withKey(playing ? "Pause" : "Play", "playPause");
  return (
    <div data-transport className="relative flex h-11 w-full items-center">
      <Timecode duration={useCounted(duration)} lengthClass="" />
      <span className="absolute left-1/2 -translate-x-1/2">
        <PlayButton playing={playing} label={label} title={label} disabledReason={duration === 0 ? TIMELINE_EMPTY : null} onClick={() => useEditor.getState().togglePlay()} />
      </span>
    </div>
  );
}

/** The media item's transport, laid out as the timeline's so Play stays where the hand expects it. */
function SourceTransport({ children }: { children: React.ReactNode }) {
  const { withKey } = useKeyLabels();
  const playing = useSource((s) => s.playing);
  const timeUs = useSource((s) => s.timeUs);
  const duration = useSource(sourceDuration);
  const picture = useSource((s) => s.asset?.kind === "image");
  const failed = useSource((s) => s.error !== null);
  const why = picture ? "A picture does not play" : duration > 0 ? null : failed ? "This file could not be opened" : "Opening the file";
  return (
    <div data-transport className={TRANSPORT}>
      <div className="flex min-w-0 items-center justify-between gap-2 pr-2">
        {picture ? <span /> : <TimeFace now={formatTime(timeUs)} length={formatTime(duration)} lengthClass="@max-[620px]:hidden" />}
        <IconButton round label={labelOr("Go to start", withKey("Go to start", "goStart"), why)} onClick={() => seekSource(0)} disabled={!!why} className={`${TRANSPORT_ICON} @max-[540px]:hidden`}>
          <SkipBack size={18} />
        </IconButton>
      </div>
      <PlayButton
        playing={playing}
        label={withKey(playing ? "Pause" : "Play", "playPause")}
        title={withKey(playing ? "Pause" : "Play", "playPause")}
        disabledReason={why}
        onClick={toggleSourcePlay}
      />
      <div className="flex min-w-0 items-center justify-between gap-1.5 pr-2 pl-2.5">
        <IconButton round label={labelOr("Go to end", withKey("Go to end", "goEnd"), why)} onClick={() => seekSource(duration)} disabled={!!why} className={`${TRANSPORT_ICON} @max-[540px]:hidden`}>
          <SkipForward size={18} />
        </IconButton>
        <div className="ml-auto flex items-center">{children}</div>
      </div>
    </div>
  );
}

const SCRUB = 28;

/** The slider over the media item's length, under its frame, as the timeline is the timeline's. */
function SourceScrub({ width }: { width: number }) {
  const timeUs = useSource((s) => s.timeUs);
  const duration = useSource(sourceDuration);
  const fps = useSource((s) => s.preview?.fps || 30);
  const name = useSource((s) => s.asset?.name ?? "");
  return (
    // Seeking a file the user only looks at changes nothing, so the AI lock does not hold it.
    <div className="mt-3 shrink-0" style={{ width }}>
      <LockReason.Provider value={null}>
        <RangeInput label={`Position in ${name}`} value={timeUs} min={0} max={Math.max(duration, 1)} step={1e6 / fps} onChange={seekSource} disabled={duration === 0} valueText={formatTime(timeUs)} />
      </LockReason.Provider>
    </div>
  );
}

/** Which media item the preview shows, with the way back to the timeline. */
function SourceChip() {
  const asset = useSource((s) => s.asset);
  if (!asset) return null;
  return (
    <div className="absolute top-0 left-0 z-10 flex h-7 max-w-[min(60%,320px)] items-center gap-1.5 rounded-lg bg-black/70 pr-1 pl-2.5 text-[12px] text-fg">
      <span className="shrink-0 text-muted">
        <KindIcon kind={asset.kind} size={13} />
      </span>
      <span className="truncate">{asset.name}</span>
      <button
        type="button"
        aria-label="Back to the timeline (Esc)"
        title="Back to the timeline (Esc)"
        onClick={closeSource}
        className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-muted transition-colors duration-[120ms] ease-out hover:bg-white/15 hover:text-fg"
      >
        <X size={13} />
      </button>
    </div>
  );
}

/** What the status chip takes at the bottom of the preview area, with the gap around it. */
const CHIP_ROOM = 40;
const HANDLE_ROOM = 14;

export function Preview() {
  const { withKey } = useKeyLabels();
  const url = useEditor((s) => s.previewUrl);
  const canvas = useEditor((s) => s.snap?.project.canvas);
  const duration = useEditor((s) => s.comparing?.durationUs ?? (s.snap ? projectDuration(s.snap.project) : 0));
  const playing = useEditor((s) => s.playing);
  const engineError = useEditor((s) => s.engineError);
  // The cover editor shows the cover here in place of the video.
  const cover = useCover((s) => s.open);
  // Choosing reels shows what Center crop keeps, and the clips cannot be moved.
  const reels = useReels((s) => s.open);
  const crop = useReels((s) => s.framing === "crop");
  const reel = useReels((s) => s.current);
  const picture = useEditor((s) => (reels ? pictureAspect(s.snap?.project, reel) : 0));
  // A version of the AI's in place of the project: its layers are not the timeline's.
  const looks = useEditor((s) => s.comparing !== null);
  const home = useEditor((s) => s.view === "home");
  const adjusted = useEditor((s) => !!s.snap && isGraded(s.snap.project));
  const { muted, loop, full, compare } = usePreview();
  const windowOpen = usePreviewWindow((s) => s.open);
  const picking = useFollow((s) => !!s.picking);
  const pickingScreen = useKey((s) => !!s.picking);
  const marking = useObject((s) => !!s.marking);
  const drawing = useMaskUi((s) => !!s.drawing);
  const { togglePlay, seek } = useEditor.getState();
  const intro = useMove()?.step ?? null;
  const sectionRef = useRef<HTMLElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const glowRef = useRef<HTMLCanvasElement>(null);
  const [glow] = useState(makeGlow);
  const glowLayout = useRef<GlowLayout | null>(null);
  const fadeRef = useRef<HTMLDivElement>(null);
  const toGlow = (pixels: Uint8ClampedArray, width: number, height: number, framePlaying: boolean) => glow(glowRef.current, pixels, width, height, framePlaying, glowLayout.current);
  // A media item from the library shows in place of the timeline; the cover editor and reels keep the preview.
  const sourceAsset = useSource((s) => s.asset);
  const sourcePreview = useSource((s) => s.preview);
  const sourceError = useSource((s) => s.error);
  const source = sourceAsset && !cover && !reels ? sourceAsset : null;
  // In full screen the light of what plays fills the black around it; the cover editor and reels keep their black.
  const glowing = full && !cover && !reels;
  const connected = useFrameStream(url, canvasRef, followPlayhead, glowing && !source ? toGlow : undefined);
  const sourceCanvasRef = useRef<HTMLCanvasElement>(null);
  const sourceConnected = useFrameStream(sourcePreview?.url ?? "", sourceCanvasRef, (t, framePlaying, generation) => {
    const s = useSource.getState();
    if (framePlaying && s.playing && generation >= s.generation) useSource.setState({ timeUs: t });
  }, glowing && source ? toGlow : undefined);
  // Where the frame shown sits on the screen, read once its layout changes rather than on every frame.
  const glowShows = useRef<HTMLCanvasElement | null>(null);
  useLayoutEffect(() => {
    const shown = (source ? sourceCanvasRef : canvasRef).current;
    const frame = shown?.getBoundingClientRect();
    const screen = sectionRef.current?.getBoundingClientRect();
    glowLayout.current = glowing && frame && screen ? { width: screen.width, height: screen.height, frame: { x: frame.left - screen.left, y: frame.top - screen.top, w: frame.width, h: frame.height } } : null;
    if (!glowLayout.current) {
      glowShows.current = null;
      return;
    }
    if (fadeRef.current) fadeRef.current.style.background = glowFade(glowLayout.current);
    // A paused frame stays on screen without a new one arriving, so the glow starts from the frame shown whenever
    // full screen opens or the preview turns from a library item back to the timeline.
    if (shown && shown !== glowShows.current) {
      glowShows.current = shown;
      const pixels = shown.dataset.n ? shown.getContext("2d")?.getImageData(0, 0, shown.width, shown.height).data : undefined;
      if (pixels) toGlow(pixels, shown.width, shown.height, false);
    }
  });
  const assetGone = useEditor((s) => !!sourceAsset && !s.snap?.project.assets.some((a) => a.id === sourceAsset.id && a.path === sourceAsset.path));
  useEffect(() => {
    if (cover || reels || assetGone) closeSource();
  }, [cover, reels, assetGone]);
  // Another view or project takes the comparison away rather than bringing it back on return.
  useEffect(() => {
    if (cover || reels || source || home) usePreview.setState({ compare: null });
    // Choosing what to follow and picking a screen's colour need the timeline's picture.
    if (cover || reels || source || home || compare !== null) {
      stopPicking();
      stopPickingScreen();
      stopMarking();
      finishCrop();
    }
  }, [cover, reels, source, home, compare]);
  const deviceBox = useRef({ w: 0, h: 0 });
  useEffect(() => {
    if (sourcePreview && deviceBox.current.w > 0) void api.sourcePreviewResize(deviceBox.current.w, deviceBox.current.h);
  }, [sourcePreview]);

  useEffect(() => void api.setPreviewMuted(muted), [muted]);
  // The home screen sits under the preview's full screen; leaving the editor leaves full screen first.
  useEffect(() => {
    if (home && usePreview.getState().full) void toggleFullPreview();
  }, [home]);
  // Keys and Tab stay in the full screen preview instead of reaching the editor hidden behind it.
  useEffect(() => {
    if (!full) return;
    const back = document.activeElement as HTMLElement | null;
    sectionRef.current?.focus();
    return () => back?.focus();
  }, [full]);

  useEffect(() => {
    const el = boxRef.current;
    if (!el) return;
    let timer = 0;
    const send = (width: number, height: number) => {
      const dpr = window.devicePixelRatio || 1;
      const next = { w: Math.round(width * dpr), h: Math.round(height * dpr) };
      if (next.w === deviceBox.current.w && next.h === deviceBox.current.h) return;
      deviceBox.current = next;
      api.setPreviewBox(next.w, next.h);
      if (useSource.getState().preview) void api.sourcePreviewResize(next.w, next.h);
    };
    const ro = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      // The frame takes its new size in the same paint as its box, so full screen never shows it at the old one first.
      flushSync(() => setBox({ w: width, h: height }));
      // A jump such as full screen is drawn at its size at once; a window being dragged waits until it rests.
      if (!timer) send(width, height);
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        timer = 0;
        send(width, height);
      }, 80);
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
      window.clearTimeout(timer);
    };
  }, []);

  // While a clip is cropped, the frame is its whole picture instead of the canvas.
  const cropAspect = useCropAspect();
  const cropping = cropAspect !== null;
  const aspect = cropAspect ?? (canvas ? canvas.width / canvas.height : 9 / 16);
  useKeptShape(canvasRef, aspect);
  const area = canvas?.safeArea ?? null;
  const [showSafe, setShowSafe] = useState(() => localStorage.getItem(SAFE_ZONE_KEY) === "1");
  const toggleSafe = () => {
    localStorage.setItem(SAFE_ZONE_KEY, showSafe ? "0" : "1");
    setShowSafe(!showSafe);
  };
  // The brush's chip would cover the bottom of a tall picture, where feet and the base of a product are.
  const room = marking || drawing || cropping ? Math.max(1, box.h - 2 * CHIP_ROOM) : box.h;
  // The crop's handles reach past the picture's edges.
  const across = cropping ? Math.max(1, box.w - 2 * HANDLE_ROOM) : box.w;
  const fit = across / room > aspect ? { h: room, w: room * aspect } : { w: across, h: across / aspect };
  const bleed = { x: (box.w - fit.w) / 2, y: (box.h - fit.h) / 2 };
  const empty = duration === 0;
  const emptyWhy = empty ? TIMELINE_EMPTY : null;
  const sourceAspect = sourcePreview ? sourcePreview.width / sourcePreview.height : source && source.width > 0 && source.height > 0 ? source.width / source.height : 16 / 9;
  const scrub = source && source.kind !== "image" ? SCRUB : 0;
  const sourceBox = { w: box.w, h: Math.max(0, box.h - scrub) };
  const sourceFit = sourceBox.w / sourceBox.h > sourceAspect ? { h: sourceBox.h, w: sourceBox.h * sourceAspect } : { w: sourceBox.w, h: sourceBox.w / sourceAspect };
  const muteButton = (
    <IconButton round label={withKey(muted ? "Unmute the preview" : "Mute the preview", "mute")} active={muted} onClick={toggleMuted} className={TRANSPORT_FG}>
      {muted ? <VolumeX size={18} /> : <Volume2 size={18} />}
    </IconButton>
  );
  // The window only shows the video, so it opens while an agent edits too. A narrow preview leaves it to Shift+F.
  const windowButton = (hide: string) => (
    <LockReason.Provider value={null}>
      <IconButton round label={withKey(windowOpen ? "Close the preview window" : "Open the preview window", "previewWindow")} active={windowOpen} onClick={() => void togglePreviewWindow()} className={`${TRANSPORT_FG} ${hide}`} data-preview-window>
        <ScreenShare size={18} />
      </IconButton>
    </LockReason.Provider>
  );
  const fullButton = (
    <>
      <span aria-hidden className="mr-1.5 ml-0.5 h-4 w-px shrink-0 bg-white/15" />
      <IconButton round label={withKey(full ? "Exit full screen" : "Full screen", "fullScreen")} onClick={() => void toggleFullPreview()} className={TRANSPORT_ICON}>
        {full ? <Minimize2 size={18} /> : <Maximize2 size={18} />}
      </IconButton>
    </>
  );

  return (
    <section
      ref={sectionRef}
      tabIndex={full ? -1 : undefined}
      onKeyDown={full ? trapTab : undefined}
      className={`@container flex min-w-0 flex-col outline-none ${full ? "fixed inset-0 z-[70] bg-black" : "flex-1 rounded-xl bg-stage"}`}
      aria-label="Preview"
    >
      {/* Clips the selection box of a layer scaled or rotated past the frame to the preview area. */}
      <div ref={boxRef} className="relative mx-1 mt-1.5 min-h-0 flex-1 overflow-hidden">
        {cover && box.w > 0 && <CoverStage format={cover} box={box} />}
        {!cover && (
          <div className="pointer-events-none absolute inset-x-2 bottom-2 z-20 flex flex-col-reverse items-center gap-2">
            <ReframeStatus />
            <FollowStatus />
            <ScreenPickerStatus />
            <ObjectBrushStatus />
            <MaskPenStatus />
            <CropStatus />
            <FacesStatus />
            <SplitSoundStatus />
            <IntroSkipped />
          </div>
        )}
        {source && (
          <>
            <div className="absolute inset-0 flex flex-col items-center justify-center">
              <div className="relative shrink-0 overflow-hidden bg-black shadow-[0_0_0_1px_rgb(255_255_255/.07)]" style={{ width: sourceFit.w, height: sourceFit.h }}>
                <canvas ref={sourceCanvasRef} className="h-full w-full" aria-label={`Preview of ${source.name}`} />
                {source.kind === "audio" && sourcePreview && (
                  <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-2 p-6 text-center text-muted">
                    <AudioLines size={32} />
                    <p className="max-w-full truncate text-[13px] text-fg">{source.name}</p>
                  </div>
                )}
                {!sourceError && (!sourcePreview || !sourceConnected) && <div className="skeleton absolute inset-0 opacity-60" aria-label={`Opening ${source.name}`} />}
                {sourceError && (
                  <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-black/80 p-6 text-center" role="alert">
                    <p className="text-[13px] font-medium text-danger">{source.name} can't be shown</p>
                    <p className="text-[12px] text-muted">{sourceError}</p>
                  </div>
                )}
              </div>
              {scrub > 0 && <SourceScrub width={Math.min(box.w, Math.max(sourceFit.w, 240))} />}
            </div>
            <SourceChip />
          </>
        )}
        <div className="absolute inset-0 flex items-center justify-center" hidden={!!cover || !!source}>
          <div className="relative" style={{ width: fit.w, height: fit.h }}>
            {/* Square corners and no blurred shadow: a rounded clip would cost a mask on every frame, and in
                WebKitGTK a blurred shadow on this box left the canvas black. */}
            <div className="absolute inset-0 overflow-hidden bg-black shadow-[0_0_0_1px_rgb(255_255_255/.07)]">
              <canvas ref={canvasRef} data-preview-frame className="h-full w-full" style={{ imageRendering: "auto" }} />
              {showSafe && area && canvas && !reels && !cropping && <SafeZone area={area} width={canvas.width} height={canvas.height} />}
              {reels && crop && canvas && picture > 0 && <CropGuide width={canvas.width} height={canvas.height} picture={picture} />}
              {empty && !engineError && (
                <div className="absolute inset-0 flex flex-col items-center justify-center gap-1 p-6 text-center">
                  <p className="text-[13px] text-balance text-fg">Your video appears here</p>
                  <p className="text-[12px] text-balance text-muted">Add media to the timeline to start editing.</p>
                </div>
              )}
              {!connected && !engineError && <div className="skeleton absolute inset-0 opacity-60" aria-label="Connecting to preview" />}
              {engineError && (
                <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-black/80 p-6 text-center" role="alert">
                  <p className="text-[13px] font-medium text-danger">Preview is unavailable</p>
                  <p className="text-[12px] text-muted">{engineError}</p>
                </div>
              )}
            </div>
            {/* Outside the clipped frame so handles of a layer larger than the canvas stay reachable. */}
            {!empty && !engineError && canvas && fit.w > 0 && !reels && compare === null && !cover && picking && <FollowPicker width={fit.w} height={fit.h} />}
            {!empty && !engineError && canvas && fit.w > 0 && !reels && compare === null && !cover && pickingScreen && <ScreenPicker width={fit.w} height={fit.h} />}
            {!empty && !engineError && canvas && fit.w > 0 && !reels && compare === null && !cover && marking && <ObjectBrush width={fit.w} height={fit.h} />}
            {!empty && !engineError && canvas && fit.w > 0 && !reels && compare === null && !cover && drawing && <MaskPen width={fit.w} height={fit.h} />}
            {!empty && !engineError && cropping && fit.w > 0 && <CropOverlay width={fit.w} height={fit.h} />}
            {!empty && !engineError && canvas && fit.w > 0 && !reels && !looks && compare === null && !picking && !pickingScreen && !marking && !drawing && !cropping && !intro && (
              <>
                <LayerOverlay width={fit.w} height={fit.h} bleed={bleed} />
                {!cover && <MaskOverlay width={fit.w} height={fit.h} bleed={bleed} />}
              </>
            )}
            {!empty && !engineError && !reels && !looks && !cover && compare === null && !picking && !pickingScreen && !marking && !drawing && !cropping && !intro && <EmptyShotHint />}
            {intro === "captions" && !empty && !engineError && fit.w > 0 && <WaitingCaption width={fit.w} height={fit.h} />}
            {!empty && !engineError && canvas && !reels && !looks && !cover && !cropping && <PreviewDrop canvas={canvas} />}
            {compare !== null && !empty && !engineError && !reels && !cover && !source && fit.w > 0 && <CompareDivider width={fit.w} />}
            <VoiceoverCountdown />
          </div>
        </div>
      </div>
      <div className={`flex shrink-0 justify-center px-2 pt-[11px] pb-2.5 [@media(max-height:720px)]:py-1.5 ${full ? "relative flex-col items-center gap-2 @min-[1280px]:flex-row" : ""}`}>
        {/* The top bar and the timeline are hidden; what the AI is doing and its Stop stay in view beside the transport, where they take
            nothing from the video. A screen too narrow for both puts them above it. */}
        {full && (
          <div
            className="flex empty:hidden @min-[1280px]:absolute @min-[1280px]:inset-y-0 @min-[1280px]:right-[calc(50%+var(--transport-half)+12px)] @min-[1280px]:max-w-[calc(50%-var(--transport-half)-32px)] @min-[1280px]:items-center"
            style={{ "--transport-half": "372px" } as React.CSSProperties}
          >
            <AiRunCapsule />
          </div>
        )}
        {intro && !full ? <IntroTransport duration={duration} /> : cover ? <CoverBar format={cover} /> : reels ? <ReelBar /> : source ? (
          <SourceTransport>
            {muteButton}
            {windowButton("@max-[460px]:hidden")}
            {fullButton}
          </SourceTransport>
        ) : (
          <div data-transport data-arrives="ground" className={TRANSPORT}>
            <div className="flex min-w-0 items-center justify-between gap-2 pr-2">
              <Timecode duration={duration} />
              <div data-arrives className="flex items-center gap-2">
                <IconButton round label={withKey(loop ? "Stop looping" : "Loop", "loop")} active={loop} onClick={toggleLoop} className={`${TRANSPORT_ICON} @max-[540px]:hidden`} data-loop>
                  <Repeat size={18} />
                </IconButton>
                <IconButton round label={labelOr("Go to start", withKey("Go to start", "goStart"), emptyWhy)} onClick={() => seek(0)} disabled={empty} className={`${TRANSPORT_ICON} @max-[540px]:hidden`}>
                  <SkipBack size={18} />
                </IconButton>
              </div>
            </div>
            <PlayButton playing={playing} label={withKey(playing ? "Pause" : "Play", "playPause")} title={withKey(playing ? "Pause" : "Play", "playPause")} disabledReason={emptyWhy} onClick={togglePlay} />
            <div data-arrives className="flex min-w-0 items-center justify-between gap-1.5 pr-2 pl-2.5">
              <div className="flex items-center gap-1.5">
                <IconButton round label={labelOr("Go to end", withKey("Go to end", "goEnd"), emptyWhy)} onClick={() => seek(duration)} disabled={empty} className={`${TRANSPORT_ICON} @max-[540px]:hidden`}>
                  <SkipForward size={18} />
                </IconButton>
                {/* The speed changes nothing in the project, so it stays open to the user while an agent edits. */}
                <LockReason.Provider value={null}>
                  <div className="@max-[460px]:hidden">
                    <SpeedMenu disabledReason={emptyWhy} />
                  </div>
                </LockReason.Provider>
              </div>
              <div className="flex items-center">
                {muteButton}
                <IconButton
                  round
                  label={area ? (showSafe ? "Hide the safe zones for Reels and TikTok" : "Show the safe zones for Reels and TikTok") : "The safe zones apply to vertical videos"}
                  active={showSafe && !!area}
                  disabled={!area}
                  onClick={toggleSafe}
                  className={`${TRANSPORT_FG} @max-[620px]:hidden`}
                  data-safe-zone
                >
                  <SquareDashed size={18} />
                </IconButton>
                {canvas && (
                  <div className="@max-[340px]:hidden">
                    <RatioMenu />
                  </div>
                )}
                {/* Comparing changes nothing in the project, so it stays open to the user while an agent edits. */}
                <LockReason.Provider value={null}>
                  <IconButton
                    round
                    label={compare !== null ? "Stop comparing" : adjusted ? "Compare before and after the color" : "Nothing to compare: no clip has Log, a LUT, a filter or adjustments"}
                    active={compare !== null}
                    disabled={compare === null && !adjusted}
                    onClick={toggleCompare}
                    className={`${TRANSPORT_FG} @max-[680px]:hidden`}
                    data-compare
                  >
                    <SquareSplitHorizontal size={18} />
                  </IconButton>
                </LockReason.Provider>
                {windowButton("@max-[740px]:hidden")}
                {fullButton}
              </div>
            </div>
          </div>
        )}
      </div>
      {/* Last, so it never comes before the frame among the preview's canvases; it draws under everything. */}
      {glowing && (
        <>
          <canvas ref={glowRef} aria-hidden data-glow className="pointer-events-none absolute inset-0 -z-10 h-full w-full opacity-0 transition-opacity duration-300 ease-out motion-reduce:transition-none" />
          <div ref={fadeRef} aria-hidden className="pointer-events-none absolute inset-0 -z-10" />
        </>
      )}
    </section>
  );
}
