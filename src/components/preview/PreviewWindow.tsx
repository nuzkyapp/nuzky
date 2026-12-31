import { useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Maximize2, Minimize2, SkipBack, SkipForward } from "lucide-react";
import { api } from "../../lib/api";
import { useFrameStream, useKeptShape } from "../../lib/frameStream";
import { FROM_PREVIEW_WINDOW, actionOf, chordsOf, suppressSpaceRelease, useKeyLabels, type ActionId } from "../../lib/keys";
import { TRANSPORT, TRANSPORT_ICON } from "../../lib/layout";
import { formatTime } from "../../lib/time";
import type { PreviewProject, Transport } from "../../lib/types";
import { DisabledHint, IconButton } from "../ui";
import { PlayButton, TIMELINE_EMPTY, TimeFace, labelOr } from "./Transport";

/** What the window shows, as the editor's engine reports it. The time changes with every frame, so only the timecode reads it. */
const useWindow = create(() => ({
  url: "",
  playing: false,
  timeUs: 0,
  generation: 0,
  // No frame box until the window knows the project's shape, so it never shows the wrong one first.
  project: { durationUs: 0, width: 0, height: 0 } as PreviewProject,
  engineError: null as string | null,
  full: false,
}));

const win = getCurrentWindow();
// WebKit fills what the page does not cover, such as the area under macOS's title bar, with the root's colour.
for (const root of [document.documentElement, document.body, document.getElementById("root")]) if (root) root.style.background = "#000";
const send = (action: ActionId) => void api.previewWindowAction(action);

async function toggleFull() {
  await win.setFullscreen(!(await win.isFullscreen()));
}

/** The playing frames carry their time; a frame drawn just before a pause can arrive after it. */
const followFrames = (t: number, playing: boolean, generation: number) => {
  const s = useWindow.getState();
  if (playing && s.playing && generation >= s.generation) useWindow.setState({ timeUs: t });
};

function Timecode() {
  const now = formatTime(useWindow((s) => s.timeUs));
  const duration = useWindow((s) => s.project.durationUs);
  return <TimeFace now={now} length={formatTime(duration)} lengthClass="@max-[620px]:hidden" />;
}

/** The window's keys: its own full screen, closing it, and the editor's playback keys, which the editor runs. */
function useKeys() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const chords = chordsOf(e);
      const action = actionOf(chords);
      // A window of its own closes as other windows do; the editor's window keeps Ctrl+W for itself.
      if (chords.includes("Ctrl+W")) {
        e.preventDefault();
        void api.closePreviewWindow();
        return;
      }
      if (e.key === "Escape") {
        if (useWindow.getState().full) void win.setFullscreen(false);
        return;
      }
      if (!action) return;
      e.preventDefault();
      if (e.key === " ") {
        if (e.repeat) return;
        suppressSpaceRelease();
      }
      if (action === "fullScreen") {
        if (!e.repeat) void toggleFull();
      } else if (action === "previewWindow") void api.closePreviewWindow();
      else if (FROM_PREVIEW_WINDOW.has(action) && !(e.repeat && (action === "playPause" || action === "mute" || action === "loop" || action === "slower" || action === "faster" || action === "playBackward" || action === "stop" || action === "playForward"))) send(action);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

/** The preview in a window of its own: the editor's frames over black, with play, the time and full screen under them. */
export default function PreviewWindow() {
  const { withKey } = useKeyLabels();
  const { url, playing, engineError, full } = useWindow();
  const { durationUs, width, height } = useWindow((s) => s.project);
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const connected = useFrameStream(url, canvasRef, followFrames);
  useKeptShape(canvasRef, width / height);
  useKeys();

  useEffect(() => {
    void api.previewWindowBoot().then((boot) =>
      useWindow.setState({ url: boot.previewUrl, playing: boot.transport.playing, timeUs: boot.transport.tUs, generation: boot.transport.generation, project: boot.project, engineError: boot.engineError }),
    );
    const offs = [
      listen<Transport>("transport", (e) => useWindow.setState({ playing: e.payload.playing, timeUs: e.payload.tUs, generation: e.payload.generation })),
      listen<string | null>("engine-error", (e) => useWindow.setState({ engineError: e.payload })),
      listen<PreviewProject>("preview-window-project", (e) => useWindow.setState({ project: e.payload })),
      win.onResized(async () => useWindow.setState({ full: await win.isFullscreen() })),
    ];
    return () => offs.forEach((off) => void off.then((f) => f()));
  }, []);

  useEffect(() => {
    const el = boxRef.current;
    if (!el) return;
    let timer = 0;
    const ro = new ResizeObserver(([entry]) => {
      const { width: w, height: h } = entry.contentRect;
      setBox({ w, h });
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        const dpr = window.devicePixelRatio || 1;
        void api.setPreviewWindowBox(Math.round(w * dpr), Math.round(h * dpr));
      }, 80);
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
      window.clearTimeout(timer);
    };
  }, []);

  const aspect = width / height;
  const fit = height === 0 ? { w: 0, h: 0 } : box.w / box.h > aspect ? { h: box.h, w: box.h * aspect } : { w: box.w, h: box.w / aspect };
  const empty = durationUs === 0;
  const emptyWhy = empty ? TIMELINE_EMPTY : null;
  return (
    <main className="@container fixed inset-0 flex flex-col bg-black" aria-label="Preview window">
      <div ref={boxRef} className="relative mx-1 mt-1.5 min-h-0 flex-1 overflow-hidden">
        <div className="absolute inset-0 flex items-center justify-center">
          {/* Square corners and a hairline without a blurred shadow, as the editor's frame (DESIGN.md, Platform notes). */}
          <div className="relative overflow-hidden bg-black shadow-[0_0_0_1px_rgb(255_255_255/.07)]" style={{ width: fit.w, height: fit.h }} onDoubleClick={() => void toggleFull()}>
            <canvas ref={canvasRef} className="h-full w-full object-contain" />
            {empty && !engineError && (
              <div className="absolute inset-0 flex flex-col items-center justify-center gap-1 p-6 text-center">
                <p className="text-[13px] text-fg">Your video appears here</p>
                <p className="text-[12px] text-muted">Add media to the timeline in the editor.</p>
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
        </div>
      </div>
      <div className="flex shrink-0 justify-center px-2 pt-[11px] pb-2.5">
        <div data-transport className={TRANSPORT}>
          <div className="flex min-w-0 items-center justify-between gap-2 pr-2">
            <Timecode />
            <IconButton round label={labelOr("Go to start", withKey("Go to start", "goStart"), emptyWhy)} onClick={() => send("goStart")} disabled={empty} className={`${TRANSPORT_ICON} @max-[540px]:hidden`}>
              <SkipBack size={18} />
            </IconButton>
          </div>
          <PlayButton playing={playing} label={withKey(playing ? "Pause" : "Play", "playPause")} title={withKey(playing ? "Pause" : "Play", "playPause")} disabledReason={emptyWhy} onClick={() => send("playPause")} />
          <div className="flex min-w-0 items-center justify-between gap-1.5 pr-2 pl-2.5">
            <IconButton round label={labelOr("Go to end", withKey("Go to end", "goEnd"), emptyWhy)} onClick={() => send("goEnd")} disabled={empty} className={`${TRANSPORT_ICON} @max-[540px]:hidden`}>
              <SkipForward size={18} />
            </IconButton>
            <IconButton round label={withKey(full ? "Exit full screen" : "Full screen", "fullScreen")} onClick={() => void toggleFull()} className={`${TRANSPORT_ICON} ml-auto`}>
              {full ? <Minimize2 size={18} /> : <Maximize2 size={18} />}
            </IconButton>
          </div>
        </div>
      </div>
      <DisabledHint />
    </main>
  );
}

// Test hook for the UI flows, which replace the window's full screen so a run never takes over the screen.
if (import.meta.env.DEV) Object.assign(window, { __nuzkyWindow: { win, state: useWindow } });
