import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { AlertTriangle, Loader2 } from "lucide-react";
import { api, errorText, plainError } from "../lib/api";
import { followPointer } from "../lib/drag";
import { aboutTime, downloadEnhanceModel, enhanceClips, isEnhanced, useEnhance, useEnhanceModel } from "../lib/enhance";
import { findClip, useLockWhy, useEditor } from "../lib/store";
import type { EnhanceLook } from "../lib/types";
import { BeforeAfterLine } from "./preview/CompareDivider";
import { Button, ProgressBar, Segmented, trapTab } from "./ui";

type Pictures = { look: EnhanceLook; before: ImageData; after: ImageData };
type Zoom = "fit" | "full";
const PAN_STEP = 60;

/** One picture of a clip before and after Enhance, under a line to drag between them, with what enhancing the clip takes. */
export function EnhanceDialog() {
  const comparing = useEnhance((s) => s.comparing);
  const [shownUntilClosed, setShownUntilClosed] = useState(comparing);
  if (comparing && comparing !== shownUntilClosed) setShownUntilClosed(comparing);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = dialog.current;
    if (!d) return;
    if (!comparing) return void (d.open && d.close());
    if (!d.open) d.showModal();
  }, [comparing]);
  const close = () => useEnhance.setState({ comparing: null });
  return (
    <dialog
      data-exit
      data-enhance-dialog
      ref={dialog}
      aria-labelledby="enhance-title"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onClose={() => setShownUntilClosed(null)}
      onKeyDown={(e) => {
        e.stopPropagation();
        trapTab(e);
      }}
      className="dialog-in overlay overlay-solid fixed inset-0 m-auto w-[min(1040px,calc(100vw-48px))] rounded-[20px] p-5 text-fg outline-none backdrop:bg-black/45"
    >
      {shownUntilClosed && <Comparison key={`${shownUntilClosed.clipId}:${shownUntilClosed.atUs}`} clipId={shownUntilClosed.clipId} atUs={shownUntilClosed.atUs} epoch={shownUntilClosed.epoch} onClose={close} />}
    </dialog>
  );
}

function Comparison({ clipId, atUs, epoch, onClose }: { clipId: string; atUs: number; epoch: string | undefined; onClose: () => void }) {
  const lockWhy = useLockWhy();
  const locked = lockWhy !== null;
  const clip = useEditor((s) => (s.snap ? findClip(s.snap.project, clipId)?.clip : undefined));
  const models = useEnhanceModel();
  const [pictures, setPictures] = useState<Pictures | null>(null);
  const [seconds, setSeconds] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tries, setTries] = useState(0);
  const [zoom, setZoom] = useState<Zoom>("full");
  const ready = !!models?.downloaded;

  useEffect(() => {
    if (!ready) return;
    let live = true;
    const job = crypto.randomUUID();
    setError(null);
    api
      .lookAtEnhanced(job, clipId, atUs, epoch)
      .then(async (made) => {
        if (!live) return;
        setPictures(made);
        // The look measured how fast this computer is.
        const about = await api.enhancing([clipId], epoch);
        if (live) setSeconds(about.clips[clipId]?.seconds ?? null);
      })
      .catch((e) => live && setError(plainError(errorText(e))));
    return () => {
      live = false;
      void api.cancelJob(`enhance-look:${job}`).catch(() => {});
    };
  }, [ready, clipId, atUs, epoch, tries]);

  const on = !!clip && isEnhanced(clip);
  const start = () => {
    onClose();
    void enhanceClips([clipId], seconds ?? 0);
  };
  const unavailable = models?.unavailable ? plainError(models.unavailable) : null;
  return (
    <div className="flex flex-col gap-4">
      <div className="flex h-8 items-center justify-between gap-4">
        <h2 id="enhance-title" className="text-[17px] font-semibold leading-[22px] tracking-[-0.025em]">
          Compare one frame
        </h2>
        {pictures && (
          <div className="w-[150px]">
            <Segmented
              label="Zoom"
              value={zoom}
              onChange={setZoom}
              options={[
                { id: "fit", label: "Fit" },
                { id: "full", label: "100%", title: "Every pixel of the enhanced picture; drag it to look around" },
              ]}
            />
          </div>
        )}
      </div>
      {pictures ? (
        <Wipe pictures={pictures} zoom={zoom} />
      ) : (
        <div role="status" className="flex h-[min(540px,calc(100vh-230px))] flex-col items-center justify-center gap-3 rounded-xl bg-black text-[13px] text-muted">
          {error || unavailable ? (
            <>
              <p className="flex max-w-[480px] items-start gap-1.5">
                <AlertTriangle size={15} className="mt-0.5 shrink-0 text-danger" />
                {unavailable ?? `The frame could not be enhanced: ${error}`}
              </p>
              {error && <Button onClick={() => setTries(tries + 1)}>Try again</Button>}
            </>
          ) : models && !models.downloaded ? (
            models.downloading !== null ? (
              <div className="flex w-[260px] flex-col gap-2">
                <span className="tabular">Downloading the enhancing model{models.downloading > 0 && ` · ${Math.round(models.downloading * 100)}%`}</span>
                <ProgressBar value={models.downloading} label="Downloading the enhancing model" />
              </div>
            ) : (
              <>
                <p>Enhancing runs on this computer with a model, a one-time download of {models.sizeMb} MB.</p>
                <Button autoFocus onClick={() => void downloadEnhanceModel()}>
                  Download
                </Button>
              </>
            )
          ) : (
            <span className="flex items-center gap-2">
              <Loader2 size={15} className="animate-spin" /> Enhancing one frame…
            </span>
          )}
        </div>
      )}
      <div className="flex min-h-8 items-center justify-between gap-4">
        <p role="status" className="tabular flex items-start gap-1.5 text-[13px] text-fg/85">
          {pictures && !pictures.look.helps && <AlertTriangle size={15} className="mt-0.5 shrink-0 text-warn" />}
          {pictures &&
            (pictures.look.helps
              ? `Edges are ${pictures.look.gain.toFixed(1)}× sharper.`
              : "Little difference here. The footage is blurred or already sharp.")}
          {pictures && !on && seconds !== null && seconds > 0 && ` The whole clip takes about ${aboutTime(seconds)}.`}
        </p>
        <div className="flex shrink-0 gap-2">
          <Button pill onClick={onClose}>
            Close
          </Button>
          {!on && pictures && (
            <Button pill variant={pictures.look.helps ? "primary" : "secondary"} disabled={locked || !clip} disabledReason={locked ? lockWhy : "The clip is no longer there"} onClick={start}>
              Enhance clip
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

/** Both pictures on the same spot, the one before left of the line. */
function Wipe({ pictures, zoom }: { pictures: Pictures; zoom: Zoom }) {
  const { width: w, height: h } = pictures.look;
  const frame = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const [split, setSplit] = useState(0.5);
  /** The point of the picture in the middle of the frame, from 0 to 1. */
  const [middle, setMiddle] = useState({ x: 0.5, y: 0.5 });
  const stopDrag = useRef<() => void>(undefined);
  useEffect(() => () => stopDrag.current?.(), []);
  useEffect(() => {
    const el = frame.current!;
    const watch = new ResizeObserver(() => setBox({ w: el.clientWidth, h: el.clientHeight }));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  const scale = zoom === "fit" ? Math.min(box.w / w, box.h / h) : Math.max(1, Math.min(box.w / w, box.h / h));
  const place = (size: number, room: number, at: number) => Math.round(size <= room ? (room - size) / 2 : Math.min(0, Math.max(room - size, room / 2 - at * size)));
  const [left, top] = [place(w * scale, box.w, middle.x), place(h * scale, box.h, middle.y)];
  const pan = (dx: number, dy: number, from = { left, top }) => {
    const at = (offset: number, size: number, room: number) => (size <= room ? 0.5 : Math.min(1 - room / 2 / size, Math.max(room / 2 / size, (room / 2 - offset) / size)));
    setMiddle({ x: at(from.left + dx, w * scale, box.w), y: at(from.top + dy, h * scale, box.h) });
  };
  const loose = w * scale > box.w + 1 || h * scale > box.h + 1;
  const grab = (e: PointerEvent) => {
    if (e.button !== 0 || !loose) return;
    e.preventDefault();
    const from = { left, top };
    const [x, y] = [e.clientX, e.clientY];
    stopDrag.current = followPointer({ move: (m) => pan(m.clientX - x, m.clientY - y, from) });
  };
  const keys = (e: KeyboardEvent) => {
    const by = { ArrowLeft: [PAN_STEP, 0], ArrowRight: [-PAN_STEP, 0], ArrowUp: [0, PAN_STEP], ArrowDown: [0, -PAN_STEP] }[e.key];
    if (!by || !loose || e.target !== e.currentTarget) return;
    e.preventDefault();
    pan(by[0], by[1]);
  };
  const style = { left, top, width: w * scale, height: h * scale };
  return (
    <div
      ref={frame}
      data-wipe
      tabIndex={loose ? 0 : -1}
      role="group"
      aria-label={loose ? "The frame before and after; the arrow keys move it" : "The frame before and after"}
      onPointerDown={grab}
      onKeyDown={keys}
      className={`relative h-[min(540px,calc(100vh-230px))] overflow-hidden rounded-xl bg-black ${loose ? "cursor-grab active:cursor-grabbing" : ""}`}
    >
      <Picture data={pictures.after} style={style} />
      <div className="pointer-events-none absolute inset-0" style={{ clipPath: `inset(0 ${100 - split * 100}% 0 0)` }}>
        <Picture data={pictures.before} style={style} />
      </div>
      <BeforeAfterLine width={box.w} split={split} onSplit={setSplit} title="Drag to compare the frame before and after" />
    </div>
  );
}

function Picture({ data, style }: { data: ImageData; style: { left: number; top: number; width: number; height: number } }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => canvas.current?.getContext("2d")?.putImageData(data, 0, 0), [data]);
  return <canvas ref={canvas} width={data.width} height={data.height} className="absolute max-w-none" style={style} />;
}
