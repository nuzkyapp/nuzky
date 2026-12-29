import { useEffect, useRef, useState } from "react";
import { Captions, Check } from "lucide-react";
import { api } from "../../lib/api";
import { INTRO_STYLES, STAND_IN, chooseStyle, inFirstCaption, lookOf, useIntro } from "../../lib/intro";
import { GAP, RAIL } from "../../lib/layout";
import { scaleStyle } from "../../lib/presets";
import { currentEpoch, sendCaptions, sendPreview, useEditor, useLockWhy } from "../../lib/store";
import { useCanvasRatio, useRestingPlayhead } from "../../lib/tiles";
import type { CaptionPreset, LayerBounds } from "../../lib/types";
import { LockReason, TilePicture, lockedProps } from "../ui";
import { Arrive } from "./IntroEditor";

/** The words of a style's tile, never more than are read at a glance, and how high its text is at least, in px. */
const TILE_WORDS = 3;
const TILE_TEXT = 24;
/** Capitals are lower than letters that reach over and under the line. */
const TILE_CAPITALS = 30;

/** The style as its tile draws it, `width` px across: as in the video, but never too small to be read. */
function tileLook(name: string, width: number) {
  const look = lookOf(name, false);
  const { style } = look;
  const canvas = useEditor.getState().snap?.project.canvas.width ?? 1920;
  const capitals = style.letterCase === "upper" || !!style.fontFamily?.startsWith("Bebas");
  const larger = Math.max(1, ((capitals ? TILE_CAPITALS : TILE_TEXT) * canvas) / width / style.fontSize);
  return { ...look, style: { ...scaleStyle(style, larger), maxWidth: style.maxWidth } };
}

/** A style over the person's own video, with their first words once they are there, and its name under it; a click takes it. */
function StyleTile({ preset, wide, width, onDrawn }: { preset: CaptionPreset; wide: boolean; width: number; onDrawn: () => void }) {
  const current = useIntro((s) => s.style === preset.name);
  const chosen = useIntro((s) => s.chosen && s.style === preset.name);
  const making = useIntro((s) => s.making);
  const ready = useIntro((s) => !!s.captions);
  const atUs = useIntro((s) => s.captions?.list[0]?.startUs ?? inFirstCaption());
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const lock = useLockWhy();
  const look = tileLook(preset.name, width);
  const now = {
    key: `intro ${epoch} ${revision} ${ready} ${atUs} ${JSON.stringify(look)}`,
    scene: () => ({ type: "captions" as const, look, atUs, maxWords: TILE_WORDS, clipIds: null, said: STAND_IN }),
  };
  const source = useRef(now);
  if (!making) source.current = now;
  const [playing, setPlaying] = useState(false);
  const point = (on: boolean) => {
    setPlaying(on && ready);
    useIntro.setState((s) => (on ? { pointed: preset.name } : s.pointed === preset.name ? { pointed: null } : {}));
  };
  return (
    <button
      type="button"
      data-intro-style={preset.name}
      aria-pressed={chosen}
      aria-label={`${preset.name} captions`}
      title={ready ? `Keep the captions in ${preset.name}` : `Use ${preset.name} for the captions`}
      onClick={() => chooseStyle(preset)}
      onPointerEnter={() => point(true)}
      onPointerLeave={() => point(false)}
      onFocus={() => point(true)}
      onBlur={() => point(false)}
      {...lockedProps(lock ?? (making ? "The captions are being made" : null))}
      className="group flex w-full shrink-0 flex-col gap-1.5 rounded-[10px] text-left aria-disabled:cursor-not-allowed"
    >
      <span className={`relative block w-full overflow-hidden rounded-[10px] border bg-bg ${current ? "border-accent shadow-[0_0_0_1px_var(--color-accent)]" : "border-white/[.08] group-hover:border-white/30"}`}>
        <span className="relative block w-full" style={wide ? { paddingTop: `${(120 / 293) * 100}%` } : undefined}>
          <span className={wide ? "absolute inset-x-0 bottom-0" : "block"}>
            <TilePicture source={source.current} playing={playing && !lock} onDrawn={onDrawn} />
          </span>
        </span>
        {chosen && (
          <span aria-hidden className="absolute top-1 right-1 flex h-4 w-4 items-center justify-center rounded-full bg-accent-strong text-white shadow-[0_1px_2px_rgb(0_0_0/.5)]">
            <Check size={11} strokeWidth={3} />
          </span>
        )}
      </span>
      <span className={`truncate text-[11px] leading-[14px] ${current ? "font-medium text-fg" : "text-muted"}`}>{preset.name}</span>
    </button>
  );
}

/** The styles come in once the first of them have pictures, or after this long without. */
const SHOWN_FIRST = 3;
const PICTURES_MS = 600;

/**
 * The library in the intro: its rail with the one item there is a use for, and the caption styles beside it. It draws their
 * pictures while the last pauses still close, and comes in when they are `due` and drawn.
 */
export function IntroCaptions({ width, due }: { width: number; due: boolean }) {
  const wide = useCanvasRatio() > 1.25;
  const room = width - 34;
  const tile = wide ? room : (room - 10) / 2;
  const drawn = useRef(new Set<string>());
  const [pictures, setPictures] = useState(false);
  const shown = useIntro((s) => s.stylesIn);
  useEffect(() => {
    if (!due) return;
    const show = () => useIntro.setState({ stylesIn: true });
    if (pictures) return show();
    const timer = window.setTimeout(show, PICTURES_MS);
    return () => window.clearTimeout(timer);
  }, [due, pictures]);
  useEffect(() => () => useIntro.setState({ stylesIn: false }), []);
  const pane = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!shown) return;
    if (!document.activeElement || document.activeElement === document.body || document.activeElement.closest("[data-pause-button], [data-timeline]")) pane.current?.focus({ preventScroll: true });
  }, [shown]);
  return (
    <LockReason.Provider value={null}>
      <aside aria-label="Library" data-leaves={shown || undefined} className="absolute top-0 bottom-0 left-2 z-20 flex" style={{ gap: GAP }}>
        <Arrive from="left" waits={!shown} className="pane relative shrink-0" style={{ width: RAIL }}>
          <span aria-hidden className="absolute top-[147px] left-1 flex h-[45px] w-14 flex-col items-center justify-center gap-1 rounded-lg bg-white/[.12] text-[11px] leading-[13px] font-medium tracking-[-0.2px] text-fg [@media(max-height:720px)]:top-[104px]">
            <Captions size={18} /> Captions
          </span>
        </Arrive>
        <Arrive from="left" waits={!shown} delay={45} className="pane flex shrink-0 flex-col overflow-hidden" style={{ width }}>
          <header className="flex h-12 shrink-0 items-center border-b border-white/[.07] px-4">
            <h2 className="text-[13px] font-semibold text-fg">Captions</h2>
          </header>
          <div ref={pane} tabIndex={-1} role="group" aria-label="Caption styles" className={`scroll-shown min-h-0 flex-1 gap-2.5 overflow-y-auto p-3 outline-none ${wide ? "flex flex-col" : "grid grid-cols-2 content-start"}`}>
            {INTRO_STYLES.map((s) => (
              <StyleTile
                key={s.name}
                preset={s}
                wide={wide}
                width={tile}
                onDrawn={() => {
                  drawn.current.add(s.name);
                  if (INTRO_STYLES.slice(0, SHOWN_FIRST).every((first) => drawn.current.has(first.name))) setPictures(true);
                }}
              />
            ))}
          </div>
        </Arrive>
      </aside>
    </LockReason.Provider>
  );
}

/**
 * The captions waiting over the video, drawn by the renderer the export uses in the style chosen or pointed at, without a
 * change to the project, inside a dashed box. `width` and `height` are the frame's.
 */
export function WaitingCaption({ width, height }: { width: number; height: number }) {
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const playing = useEditor((s) => s.playing);
  const making = useIntro((s) => s.making);
  const style = useIntro((s) => s.pointed ?? s.style);
  const captions = useIntro((s) => s.captions);
  const at = useRestingPlayhead();
  const [box, setBox] = useState<LayerBounds | null>(null);
  const stands = !captions;
  const standsAt = stands ? at : 0;
  const [drawn, setDrawn] = useState(0);
  useEffect(() => {
    let live = true;
    sendCaptions(lookOf(style), stands ? STAND_IN : null, standsAt, making).then(
      () => live && setDrawn((n) => n + 1),
      () => live && setBox(null),
    );
    return () => {
      live = false;
    };
  }, [style, stands, standsAt, making, epoch, revision]);
  useEffect(() => {
    let live = true;
    api.previewCaptionBounds(at, currentEpoch()).then(
      (b) => live && setBox(b),
      () => live && setBox(null),
    );
    return () => {
      live = false;
    };
  }, [drawn, at]);
  useEffect(() => () => void sendPreview(null), []);
  if (!box || playing || making) return null;
  const k = width / canvas.width;
  const [xs, ys] = [box.corners.map((c) => c[0] * k), box.corners.map((c) => c[1] * k)];
  const pad = { x: Math.max(8, width * 0.022), y: Math.max(5, width * 0.011) };
  const left = Math.max(3, Math.min(...xs) - pad.x);
  const top = Math.max(3, Math.min(...ys) - pad.y);
  const w = Math.min(width - 3, Math.max(...xs) + pad.x) - left;
  const h = Math.min(height - 3, Math.max(...ys) + pad.y) - top;
  return (
    <svg aria-hidden data-waiting-caption width={w} height={h} className="scrim-in pointer-events-none absolute" style={{ left, top, animationDelay: "120ms" }}>
      <rect x={1} y={1} width={Math.max(0, w - 2)} height={Math.max(0, h - 2)} rx={8} fill="none" stroke="#fff" strokeWidth={2} strokeDasharray="9 6" />
    </svg>
  );
}
