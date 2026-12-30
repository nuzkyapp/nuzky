import type { CSSProperties, ReactNode, Ref } from "react";
import { EDGES, PIECES, TAKE_H, type Layout } from "./layout";
import { LETTERS, LETTER_SIZE, LETTER_TOP, RANGE, RIDERS, SHADOWS, SKYLINE, SLOPE, TRACKS, type Word } from "./scene";

type Box = { x: number; y: number; w: number; h: number };
const px = (z: number, { x, y, w, h }: Box): CSSProperties => ({ left: x * z, top: y * z, width: w * z, height: h * z });

/** One flat picture of the take. */
export function Picture({ z, box, className = "", ...rest }: { z: number; box: Box & { src: string }; className?: string; "data-rider"?: number }) {
  return <img src={box.src} alt="" draggable={false} className={`absolute max-w-none ${className}`} style={px(z, box)} {...rest} />;
}

/** A rider in a pose, about its centre. */
export function Rider({ z, pose, className = "", ref }: { z: number; pose: number; className?: string; ref?: Ref<HTMLImageElement> }) {
  const r = RIDERS[pose];
  return (
    <img
      ref={ref}
      src={r.src}
      alt=""
      draggable={false}
      className={`absolute max-w-none ${className}`}
      style={{ ...px(z, { x: r.x - r.w / 2, y: r.y - r.h / 2, w: r.w, h: r.h }), rotate: r.turn ? `${r.turn}deg` : undefined }}
    />
  );
}

/** The word behind the riders, a letter at a time, so each can move by itself; `from` and `to` leave out letters out of sight. */
export function Letters({ z, word, from = -Infinity, to = Infinity, layer, hidden }: { z: number; word: Word; from?: number; to?: number; layer: string; hidden?: boolean }) {
  return LETTERS[word].map(({ char, x, w }, i) =>
    x + w < from || x > to ? null : (
      <span
        key={`${word}${i}`}
        data-letter={layer}
        data-n={i}
        className="wel-letter absolute"
        style={{ left: x * z, top: LETTER_TOP * z, fontSize: LETTER_SIZE * z, opacity: hidden ? 0 : undefined }}
      >
        {char}
      </span>
    ),
  );
}

/** The sky with the design's own fade at its top. */
export function Sky({ z }: { z: number }) {
  return <div className="wel-sky absolute" style={{ left: "-100vw", right: "-100vw", top: -200 * z, height: (TAKE_H + 220) * z, "--sky-top": `${200 * z}px`, "--sky-fade": `${403 * z}px` } as CSSProperties} />;
}

/** The mountains or the slope, going on mirrored at the sides of a window wider than the take. */
export function Land({ l, box }: { l: Layout; box: Box & { src: string } }) {
  return (
    <>
      <Picture z={l.z} box={box} />
      {l.wider && (
        <>
          <Picture z={l.z} box={{ ...box, x: box.x - box.w + 1 }} className="-scale-x-100" />
          <Picture z={l.z} box={{ ...box, x: box.x + box.w - 1 }} className="-scale-x-100" />
        </>
      )}
    </>
  );
}

export const Shadow = ({ z, which }: { z: number; which: 0 | 1 }) => <div className="wel-shadow absolute" style={{ ...px(z, SHADOWS[which]), filter: `blur(${6 * z}px)` }} />;

/** One layer of the take; the pointer moves the near ones more than the far ones. */
export const Layer = ({ depth, children }: { depth: "far" | "word" | "near" | "rider"; children: ReactNode }) => <div className={`wel-layer wel-${depth}`}>{children}</div>;

const ROUND = 14;
/** The gap at which the pieces' corners are fully round; from there to nothing they turn square. */
export const ROUND_FROM = 24;
/** The corners of pieces standing side by side at the end, as the joints between them have. */
export const ROUND_AT_END = 10 / ROUND;
const CORNERS = { left: [`M0 0H${ROUND}A${ROUND} ${ROUND} 0 0 0 0 ${ROUND}Z`, `M0 ${ROUND}V0A${ROUND} ${ROUND} 0 0 0 ${ROUND} ${ROUND}Z`], right: [`M${ROUND} 0H0A${ROUND} ${ROUND} 0 0 1 ${ROUND} ${ROUND}Z`, `M${ROUND} ${ROUND}V0A${ROUND} ${ROUND} 0 0 1 0 ${ROUND}Z`] };
/** The two round corners a piece has at the side of `cut`, `round` from 0 for square to 1. */
function Corners({ side, cut, round }: { side: "left" | "right"; cut: number; round: number }) {
  return CORNERS[side].map((path, bottom) => (
    <svg
      key={bottom}
      data-corner={cut}
      aria-hidden
      width={ROUND}
      height={ROUND}
      className="wel-corners absolute"
      style={{ [side]: 0, [bottom ? "bottom" : "top"]: 0, transformOrigin: `${side} ${bottom ? "bottom" : "top"}`, transform: `scale(${round})` }}
    >
      <path d={path} />
    </svg>
  ));
}

/** The mountains alone, cut out along their skyline, for letters to stand behind. */
export function Ridge({ z }: { z: number }) {
  const mountains = `polygon(${SKYLINE.map(([x, y]) => `${(x - RANGE.x) * z}px ${(y - RANGE.y) * z}px`).join(", ")}, ${RANGE.w * z}px ${RANGE.h * z}px, 0 ${RANGE.h * z}px)`;
  return (
    <div style={{ clipPath: mountains, left: RANGE.x * z, top: RANGE.y * z, width: RANGE.w * z, height: RANGE.h * z }} className="absolute">
      <Picture z={z} box={{ ...RANGE, x: 0, y: 0 }} />
    </div>
  );
}

/** A piece goes on this far under the next one, so no seam shows while they move as one, in px. */
const OVERLAP = 2;

/** The six pieces of the take. In one piece they are the uncut picture; setup moves them apart as wholes. */
export function Take({ l, cut, word, turning, atEnd, hidden, ref }: { l: Layout; cut: number | undefined; word: Word; turning: boolean; /** All six stand side by side with joints between them. */ atEnd: boolean; hidden: boolean; ref: Ref<HTMLDivElement> }) {
  const shifts = l.shifts(cut);
  const { z } = l;
  const roundAt = (edge: number) => (atEnd ? ROUND_AT_END : edge === cut ? 1 : 0);
  return (
    <div ref={ref} aria-hidden data-take className="wel-take pointer-events-none absolute inset-x-0 top-0 overflow-hidden" style={{ height: l.stage, visibility: hidden ? "hidden" : undefined }}>
      {PIECES.map((piece) => {
        const first = piece === 0;
        const last = piece === PIECES.length - 1;
        const beyond = first || last ? l.w : 0;
        const from = l.edges[piece] - (first ? beyond : 0);
        const to = l.edges[piece + 1] + (last ? beyond : OVERLAP);
        const reach = 14;
        return (
          <div
            key={piece}
            data-piece={piece}
            className="absolute overflow-hidden"
            style={{ left: l.x + from, top: 0, width: to - from, height: l.stage, transform: `translate3d(${shifts[piece]}px, 0, 0)` }}
          >
            <div className="absolute" style={{ left: -from, top: l.y }}>
              <Layer depth="far">
                <Sky z={z} />
                <Land l={l} box={RANGE} />
              </Layer>
              {turning && (
                <>
                  <Layer depth="word">
                    <Letters z={z} word="ONE TAKE" from={EDGES[piece] - reach} to={EDGES[piece + 1] + reach} layer="old-behind" hidden />
                    <Letters z={z} word={word} from={EDGES[piece] - reach} to={EDGES[piece + 1] + reach} layer="new-behind" hidden />
                  </Layer>
                  <Layer depth="far">
                    <Ridge z={z} />
                  </Layer>
                </>
              )}
              <Layer depth="word">
                {turning && <Letters z={z} word="ONE TAKE" from={EDGES[piece] - reach} to={EDGES[piece + 1] + reach} layer="old" hidden />}
                <Letters z={z} word={word} from={EDGES[piece] - reach} to={EDGES[piece + 1] + reach} layer="word" />
              </Layer>
              <Layer depth="near">
                <Land l={l} box={SLOPE} />
                {first && <Picture z={z} box={TRACKS[0]} />}
                {last && <Picture z={z} box={TRACKS[1]} />}
              </Layer>
              <Layer depth="rider">
                {first && <Shadow z={z} which={0} />}
                {last && <Shadow z={z} which={1} />}
                <div data-rider={piece} style={{ transformOrigin: `${RIDERS[piece].x * z}px ${RIDERS[piece].y * z}px` }}>
                  <Rider z={z} pose={piece} />
                </div>
              </Layer>
            </div>
            {!last && <Corners side="right" cut={piece} round={roundAt(piece)} />}
            {!first && <Corners side="left" cut={piece - 1} round={roundAt(piece - 1)} />}
          </div>
        );
      })}
    </div>
  );
}

/** A cut between two clips that stand side by side: a line in the window's colour with the clips' round corners. */
export function Joint({ x, height, radius, top = 0 }: { x: number; height: number; radius: number; top?: number }) {
  const r = radius;
  const w = 2 * r + 4;
  return (
    <svg data-joint aria-hidden width={w} height={height} className="wel-joint absolute" style={{ left: x - r - 2, top }}>
      <path d={`M0 0A${r} ${r} 0 0 1 ${r} ${r}V${height - r}A${r} ${r} 0 0 1 0 ${height}H${w}A${r} ${r} 0 0 1 ${w - r} ${height - r}V${r}A${r} ${r} 0 0 1 ${w} 0Z`} />
    </svg>
  );
}
