import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useFrameStream, useKeptShape } from "../../lib/frameStream";
import { glowFade, makeGlow, type GlowLayout } from "../../lib/glow";
import { AudioLines, Maximize, Minimize, Pause, Play, SkipBack, SkipForward, ScreenShare, Smartphone, SquareSplitHorizontal, Volume2, VolumeX, X } from "lucide-react";
import { api } from "../../lib/api";
import { useCover } from "../../lib/cover";
import { stopPickingScreen, useKey } from "../../lib/chromaKey";
import { stopPicking, useFollow } from "../../lib/follow";
import { stopMarking, useObject } from "../../lib/object";
import { toggleCompare, toggleFullPreview, toggleMuted, usePreview } from "../../lib/preview";
import { isGraded } from "../../lib/looks";
import { useMaskUi } from "../../lib/maskUi";
import { togglePreviewWindow, usePreviewWindow } from "../../lib/previewWindow";
import { pictureAspect, useReels } from "../../lib/reels";
import { closeSource, seekSource, sourceDuration, toggleSourcePlay, useSource } from "../../lib/source";
import { projectDuration, useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import type { SafeArea } from "../../lib/types";
import { CoverBar, CoverStage } from "../cover/CoverStage";
import { CropGuide, ReelBar } from "../reels/ReelBar";
import { AiRunBar } from "../TopBar";
import { CompareDivider } from "./CompareDivider";
import { IconButton, LockReason, RangeInput, trapTab } from "../ui";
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
import { SpeedMenu } from "./SpeedMenu";
import { FacesStatus } from "./FacesStatus";
import { ReframeStatus } from "./ReframeStatus";
import { SplitSoundStatus } from "./SplitSoundStatus";
import { VoiceoverCountdown } from "../panel/VoiceoverPanel";
import { useKeyLabels } from "../../lib/keys";

const SAFE_ZONE_KEY = "nuzky.safeZone";

/** The parts of the frame Reels and TikTok cover with their interface, dimmed, around the free area. */
function SafeZone({ area, width, height }: { area: SafeArea; width: number; height: number }) {
  const pct = (v: number, of: number) => `${(v / of) * 100}%`;
  const band = "pointer-events-none absolute bg-black/45";
  return (
    <>
      <div className={`${band} inset-x-0 top-0`} style={{ height: pct(area.top, height) }} />
      <div className={`${band} inset-x-0 bottom-0`} style={{ height: pct(height - area.bottom, height) }} />
      <div className={`${band} left-0`} style={{ top: pct(area.top, height), bottom: pct(height - area.bottom, height), width: pct(area.left, width) }} />
      <div className={`${band} right-0`} style={{ top: pct(area.top, height), bottom: pct(height - area.bottom, height), width: pct(width - area.right, width) }} />
      <div
        className="pointer-events-none absolute border border-dashed border-fg/50"
        style={{ left: pct(area.left, width), top: pct(area.top, height), width: pct(area.right - area.left, width), height: pct(area.bottom - area.top, height) }}
      />
    </>
  );
}

/** The project's playhead follows the frames while playing. */
const followPlayhead = (t: number, playing: boolean, generation: number) => {
  // A frame drawn before a pause or a seek can arrive after it; the pause or the seek already set the time.
  const s = useEditor.getState();
  if (playing && s.playing && generation >= s.generation) useEditor.setState({ timeUs: t });
};

/** Playhead time and length; the only part of the preview that follows playback frame by frame. */
function Timecode({ duration }: { duration: number }) {
  const now = formatTime(useEditor((s) => s.timeUs));
  return (
    <span className="tabular truncate pl-3 text-[13px]">
      <span className="text-[15px] font-semibold text-fg @max-[560px]:text-[13px]">
        {now.slice(0, -3)}
        <span className="font-medium text-muted">{now.slice(-3)}</span>
      </span>
      <span className="text-muted @max-[560px]:hidden"> / {formatTime(duration)}</span>
    </span>
  );
}

/** The media item's transport, laid out as the timeline's so Play stays where the hand expects it. */
function SourceTransport({ children }: { children: React.ReactNode }) {
  const { withKey } = useKeyLabels();
  const playing = useSource((s) => s.playing);
  const timeUs = useSource((s) => s.timeUs);
  const duration = useSource(sourceDuration);
  const picture = useSource((s) => s.asset?.kind === "image");
  const now = formatTime(timeUs);
  const idle = duration === 0;
  return (
    <div className="bar grid h-11 w-full max-w-[620px] grid-cols-[1fr_auto_1fr] items-center gap-2 rounded-full px-1.5">
      <span className="tabular truncate pl-3 text-[13px]">
        {!picture && (
          <>
            <span className="text-[15px] font-semibold text-fg @max-[560px]:text-[13px]">
              {now.slice(0, -3)}
              <span className="font-medium text-muted">{now.slice(-3)}</span>
            </span>
            <span className="text-muted @max-[560px]:hidden"> / {formatTime(duration)}</span>
          </>
        )}
      </span>
      <div className="flex items-center gap-2.5">
        <IconButton round label={withKey("Go to start", "goStart")} onClick={() => seekSource(0)} disabled={idle} className="@max-[440px]:hidden">
          <SkipBack size={16} />
        </IconButton>
        <button
          type="button"
          aria-label={withKey(playing ? "Pause" : "Play", "playPause")}
          title={picture ? "A picture does not play" : withKey(playing ? "Pause" : "Play", "playPause")}
          disabled={idle}
          onClick={toggleSourcePlay}
          className="flex h-[38px] w-[38px] items-center justify-center rounded-full bg-fg text-black shadow-[0_1px_3px_rgb(0_0_0/.4)] transition-transform duration-[120ms] ease-out active:scale-95 disabled:cursor-not-allowed disabled:opacity-40"
        >
          {playing ? <Pause size={16} fill="currentColor" /> : <Play size={16} fill="currentColor" className="translate-x-px" />}
        </button>
        <IconButton round label={withKey("Go to end", "goEnd")} onClick={() => seekSource(duration)} disabled={idle} className="@max-[440px]:hidden">
          <SkipForward size={16} />
        </IconButton>
      </div>
      <div className="flex items-center justify-end gap-1">{children}</div>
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
  const { muted, full, compare } = usePreview();
  const windowOpen = usePreviewWindow((s) => s.open);
  const picking = useFollow((s) => !!s.picking);
  const pickingScreen = useKey((s) => !!s.picking);
  const marking = useObject((s) => !!s.marking);
  const drawing = useMaskUi((s) => !!s.drawing);
  const { togglePlay, seek } = useEditor.getState();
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

  const aspect = canvas ? canvas.width / canvas.height : 9 / 16;
  useKeptShape(canvasRef, aspect);
  const area = canvas?.safeArea ?? null;
  const [showSafe, setShowSafe] = useState(() => localStorage.getItem(SAFE_ZONE_KEY) === "1");
  const toggleSafe = () => {
    localStorage.setItem(SAFE_ZONE_KEY, showSafe ? "0" : "1");
    setShowSafe(!showSafe);
  };
  // The brush's chip would cover the bottom of a tall picture, where feet and the base of a product are.
  const room = marking || drawing ? Math.max(1, box.h - 2 * CHIP_ROOM) : box.h;
  const fit = box.w / room > aspect ? { h: room, w: room * aspect } : { w: box.w, h: box.w / aspect };
  const bleed = { x: (box.w - fit.w) / 2, y: (box.h - fit.h) / 2 };
  const empty = duration === 0;
  const sourceAspect = sourcePreview ? sourcePreview.width / sourcePreview.height : source && source.width > 0 && source.height > 0 ? source.width / source.height : 16 / 9;
  const scrub = source && source.kind !== "image" ? SCRUB : 0;
  const sourceBox = { w: box.w, h: Math.max(0, box.h - scrub) };
  const sourceFit = sourceBox.w / sourceBox.h > sourceAspect ? { h: sourceBox.h, w: sourceBox.h * sourceAspect } : { w: sourceBox.w, h: sourceBox.w / sourceAspect };
  const muteButton = (
    <IconButton round label={withKey(muted ? "Unmute the preview" : "Mute the preview", "mute")} active={muted} onClick={toggleMuted}>
      {muted ? <VolumeX size={16} /> : <Volume2 size={16} />}
    </IconButton>
  );
  // The window only shows the video, so it opens while an agent edits too. The smallest preview leaves it to Shift+F.
  const windowButton = (
    <LockReason.Provider value={null}>
      <IconButton round label={withKey(windowOpen ? "Close the preview window" : "Open the preview window", "previewWindow")} active={windowOpen} onClick={() => void togglePreviewWindow()} className="@max-[440px]:hidden" data-preview-window>
        <ScreenShare size={16} />
      </IconButton>
    </LockReason.Provider>
  );
  const fullButton = (
    <IconButton round label={withKey(full ? "Exit full screen" : "Full screen", "fullScreen")} onClick={() => void toggleFullPreview()}>
      {full ? <Minimize size={16} /> : <Maximize size={16} />}
    </IconButton>
  );

  return (
    <section
      ref={sectionRef}
      tabIndex={full ? -1 : undefined}
      onKeyDown={full ? trapTab : undefined}
      className={`@container flex min-w-0 flex-col outline-none ${full ? "fixed inset-0 z-[70] bg-black" : "flex-1 rounded-xl bg-stage shadow-[inset_0_0_0_1px_rgb(255_255_255/.05)]"}`}
      aria-label="Preview"
    >
      {/* Clips the selection box of a layer scaled or rotated past the frame to the preview area. */}
      <div ref={boxRef} className="relative mx-4 mt-3 min-h-0 flex-1 overflow-hidden">
        {cover && box.w > 0 && <CoverStage format={cover} box={box} />}
        {!cover && <ReframeStatus />}
        {!cover && <FollowStatus />}
        {!cover && <ScreenPickerStatus />}
        {!cover && <ObjectBrushStatus />}
        {!cover && <MaskPenStatus />}
        {!cover && <FacesStatus />}
        {!cover && <SplitSoundStatus />}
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
              {showSafe && area && canvas && !reels && <SafeZone area={area} width={canvas.width} height={canvas.height} />}
              {reels && crop && canvas && picture > 0 && <CropGuide width={canvas.width} height={canvas.height} picture={picture} />}
              {empty && !engineError && (
                <div className="absolute inset-0 flex flex-col items-center justify-center gap-1 p-6 text-center">
                  <p className="text-[13px] text-fg">Your video appears here</p>
                  <p className="text-[12px] text-muted">Add media to the timeline to start editing.</p>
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
            {!empty && !engineError && canvas && fit.w > 0 && !reels && !looks && compare === null && !picking && !pickingScreen && !marking && !drawing && (
              <>
                <LayerOverlay width={fit.w} height={fit.h} bleed={bleed} />
                {!cover && <MaskOverlay width={fit.w} height={fit.h} bleed={bleed} />}
              </>
            )}
            {!empty && !engineError && !reels && !looks && !cover && compare === null && !picking && !pickingScreen && !marking && !drawing && <EmptyShotHint />}
            {!empty && !engineError && canvas && !reels && !looks && !cover && <PreviewDrop canvas={canvas} />}
            {compare !== null && !empty && !engineError && !reels && !cover && !source && fit.w > 0 && <CompareDivider width={fit.w} />}
            <VoiceoverCountdown />
          </div>
        </div>
      </div>
      <div className={`flex shrink-0 justify-center px-5 py-2.5 @max-[460px]:px-2 ${full ? "relative flex-col items-center gap-2 @min-[1280px]:flex-row" : ""}`}>
        {/* The top bar is hidden; what the AI is doing and its Stop stay in view beside the transport, where they take
            nothing from the video. A screen too narrow for both puts them above it. */}
        {full && (
          <div
            className="flex empty:hidden @min-[1280px]:absolute @min-[1280px]:inset-y-0 @min-[1280px]:right-[calc(50%+var(--transport-half)+12px)] @min-[1280px]:max-w-[calc(50%-var(--transport-half)-32px)] @min-[1280px]:items-center"
            style={{ "--transport-half": cover || reels || source ? "310px" : "380px" } as React.CSSProperties}
          >
            <AiRunBar />
          </div>
        )}
        {cover ? <CoverBar format={cover} /> : reels ? <ReelBar /> : source ? (
          <SourceTransport>
            {muteButton}
            {windowButton}
            {fullButton}
          </SourceTransport>
        ) : <div className="bar grid h-11 w-full max-w-[760px] grid-cols-[1fr_auto_1fr] items-center gap-2 rounded-full px-1.5">
          <div className="flex min-w-0 items-center justify-between gap-1">
            <Timecode duration={duration} />
            {/* The speed changes nothing in the project, so it stays open to the user while an agent edits. */}
            <LockReason.Provider value={null}>
              <SpeedMenu disabled={empty} />
            </LockReason.Provider>
          </div>
          <div className="flex items-center gap-2.5">
            <IconButton round label={withKey("Go to start", "goStart")} onClick={() => seek(0)} disabled={empty} className="@max-[440px]:hidden">
              <SkipBack size={16} />
            </IconButton>
            <button
              type="button"
              aria-label={withKey(playing ? "Pause" : "Play", "playPause")}
              title={withKey(playing ? "Pause" : "Play", "playPause")}
              disabled={empty}
              onClick={togglePlay}
              className="flex h-[38px] w-[38px] items-center justify-center rounded-full bg-fg text-black shadow-[0_1px_3px_rgb(0_0_0/.4)] transition-transform duration-[120ms] ease-out active:scale-95 disabled:cursor-not-allowed disabled:opacity-40"
            >
              {playing ? <Pause size={16} fill="currentColor" /> : <Play size={16} fill="currentColor" className="translate-x-px" />}
            </button>
            <IconButton round label={withKey("Go to end", "goEnd")} onClick={() => seek(duration)} disabled={empty} className="@max-[440px]:hidden">
              <SkipForward size={16} />
            </IconButton>
          </div>
          <div className="flex items-center justify-end gap-1">
            {muteButton}
            {/* Comparing changes nothing in the project, so it stays open to the user while an agent edits. */}
            <LockReason.Provider value={null}>
              <IconButton
                round
                label={compare !== null ? "Stop comparing" : adjusted ? "Compare before and after the color" : "Nothing to compare: no clip has Log, a LUT, a filter or adjustments"}
                active={compare !== null}
                disabled={compare === null && !adjusted}
                onClick={toggleCompare}
                data-compare
              >
                <SquareSplitHorizontal size={16} />
              </IconButton>
            </LockReason.Provider>
            <IconButton
              round
              label={area ? (showSafe ? "Hide the Reels and TikTok safe zone" : "Show the Reels and TikTok safe zone") : "The safe zone applies to vertical videos"}
              active={showSafe && !!area}
              disabled={!area}
              onClick={toggleSafe}
            >
              <Smartphone size={16} />
            </IconButton>
            {canvas && <RatioMenu />}
            {windowButton}
            {fullButton}
          </div>
        </div>}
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
