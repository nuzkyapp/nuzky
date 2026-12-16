import { useRef } from "react";
import { create } from "zustand";
import { followPointer } from "../../lib/drag";
import { DOCK_DEFAULT, DOCK_LABELS, DOCK_MIN, clampFloat, clampWidth, dockMax, useDock, type DockMode, type Rect } from "../../lib/dock";
import { PANE_MIN, setPane } from "../../lib/layout";
import { useReels } from "../../lib/reels";
import { Inspector } from "../inspector/Inspector";
import { Splitter } from "../ui";
import { AiPanel, SharedColumnHeader } from "./AiPanel";

const TOP_BAR = 48;
const GAP = 6;
/** How close to a window edge the pointer must be to dock there. */
const EDGE = 64;

/** While the panel is dragged: where it would land. */
const useDrag = create<{ target: DockMode; zone: Rect } | null>(() => null);

/** The place under the pointer, and the area the panel would take there. */
function targetAt(x: number, y: number, float: Rect, slot: DOMRect | undefined): { target: DockMode; zone: Rect } {
  const w = window.innerWidth;
  const h = window.innerHeight;
  if (dockMax(w) !== null && y > TOP_BAR) {
    const width = clampWidth(useDock.getState().width, w);
    if (x < EDGE) return { target: "left", zone: { x: GAP, y: TOP_BAR, w: width, h: h - TOP_BAR - GAP } };
    if (x > w - EDGE) return { target: "right", zone: { x: w - GAP - width, y: TOP_BAR, w: width, h: h - TOP_BAR - GAP } };
  }
  if (slot && x >= slot.left && x <= slot.right && y >= slot.top && y <= slot.bottom) return { target: "inspector", zone: { x: slot.left, y: slot.top, w: slot.width, h: slot.height } };
  return { target: "float", zone: float };
}

/**
 * Starts moving the panel from a pointer press on its header. A press that does not move is a
 * click (`onClick`). While dragging, the panel follows the pointer at its floating size, a docking
 * place under the pointer shows its outline, and Esc puts the panel back.
 */
export function startMove(e: React.PointerEvent, panel: HTMLElement, onClick?: () => void) {
  if (e.button !== 0) return;
  e.preventDefault();
  const sx = e.clientX;
  const sy = e.clientY;
  const r = panel.getBoundingClientRect();
  const size = clampFloat(useDock.getState().float);
  // The panel keeps the point that was grabbed under the pointer, as far as its floating size allows.
  const grabX = Math.min(sx - r.left, size.w - 24);
  const grabY = Math.min(sy - r.top, 40);
  // A floating panel moves with its frame (shadow and resize edges); a docked one lifts out of its column.
  const box = panel.closest<HTMLElement>("[data-floating]") ?? panel;
  const from = box.getBoundingClientRect();
  const lift: Partial<CSSStyleDeclaration> =
    box === panel
      ? {
          position: "fixed",
          left: `${from.left}px`,
          top: `${from.top}px`,
          width: `${size.w}px`,
          height: `${size.h}px`,
          zIndex: "80",
          boxShadow: "0 18px 50px rgb(0 0 0 / .55)",
          outlineColor: "rgb(255 255 255 / .12)",
        }
      : {};
  // Only what the drag set is taken back, so a left or top React wrote meanwhile stays.
  const cleared = Object.fromEntries([...Object.keys(lift), "transform", "cursor"].map((k) => [k, ""]));
  // Taken before the panel moves: sharing the inspector's column, the panel's own column is the slot.
  const slot = document.querySelector<HTMLElement>("[data-dock-slot=inspector]")?.getBoundingClientRect();
  let moved = false;
  const end = () => {
    useDrag.setState(null, true);
    window.removeEventListener("keydown", onKey, true);
    Object.assign(box.style, cleared);
  };
  const onKey = (k: KeyboardEvent) => {
    if (k.key !== "Escape") return;
    k.preventDefault();
    k.stopPropagation();
    stopFollowing();
    end();
  };
  const stopFollowing = followPointer({
    move: (ev) => {
      if (!moved && Math.hypot(ev.clientX - sx, ev.clientY - sy) < 5) return;
      if (!moved) Object.assign(box.style, lift, { cursor: "grabbing" });
      moved = true;
      // It follows the pointer past the window's edge; dropped, it floats inside the window.
      const x = ev.clientX - grabX;
      const y = ev.clientY - grabY;
      box.style.transform = `translate(${x - from.left}px, ${y - from.top}px)`;
      useDrag.setState(targetAt(ev.clientX, ev.clientY, clampFloat({ x, y, w: size.w, h: size.h }), slot), true);
    },
    up: () => {
      const drop = useDrag.getState();
      end();
      if (!moved) return onClick?.();
      if (!drop) return;
      useDock.setState(drop.target === "float" ? { mode: "float", float: drop.zone, open: true } : { mode: drop.target, open: true });
    },
    cancel: end,
  });
  window.addEventListener("keydown", onKey, true);
}

export function moveFloatBy(dx: number, dy: number) {
  const f = clampFloat(useDock.getState().float);
  useDock.setState({ float: clampFloat({ ...f, x: f.x + dx, y: f.y + dy }) });
}

/** The docking place the dragged panel would land in: an outline of that area under the panel, named at its bottom. */
export function DockDragLayer() {
  const drag = useDrag();
  if (!drag || drag.target === "float") return null;
  const { zone, target } = drag;
  return (
    <div
      aria-hidden
      className="pointer-events-none fixed z-[70] flex items-end justify-center rounded-xl border-2 border-accent bg-accent/[.10] pb-4"
      style={{ left: zone.x, top: zone.y, width: zone.w, height: zone.h }}
    >
      <span className="rounded-md bg-black/60 px-2 py-1 text-[12px] font-medium text-fg">{DOCK_LABELS[target]}</span>
    </div>
  );
}

/** A full-height column at the left or right edge, beside the whole editor. */
export function DockedAiPanel({ side, width }: { side: "left" | "right"; width: number }) {
  const panel = useRef<HTMLElement>(null);
  return (
    <div className={`relative flex shrink-0 flex-col pb-1.5 ${side === "right" ? "pr-1.5" : "pl-1.5"}`} style={{ width: width + GAP }}>
      {/* Shows the column's place while the panel is lifted out of it. */}
      <div aria-hidden className={`pane absolute top-0 bottom-1.5 ${side === "right" ? "left-0 right-1.5" : "left-1.5 right-0"}`} />
      <AiPanel panelRef={panel} className="relative min-h-0 flex-1" />
      {/* The 6 px gap between the editor and the column; the panel grows towards the editor. */}
      <Splitter
        what="AI panel"
        axis="x"
        grow={side === "right" ? -1 : 1}
        size={width}
        min={DOCK_MIN}
        max={dockMax(window.innerWidth) ?? DOCK_MIN}
        onResize={(w) => useDock.setState({ width: w })}
        onReset={() => useDock.setState({ width: DOCK_DEFAULT })}
        className={`absolute bottom-1.5 top-0 ${side === "right" ? "-left-2" : "-right-2"}`}
      />
    </div>
  );
}

/**
 * The right column the AI shares with the inspector, as wide as the inspector, which resizing it resizes: a switch in its
 * header shows the conversation or the inspector. Reels hide the inspector, so there it shows the conversation alone.
 */
export function SharedColumn({ width, max }: { width: number; max: number }) {
  const panel = useRef<HTMLElement>(null);
  const column = useDock((s) => s.column);
  const reels = useReels((s) => s.open);
  return (
    <div data-dock-slot="inspector" className="relative flex shrink-0 flex-col pr-1.5 pb-1.5" style={{ width: width + GAP }}>
      <div aria-hidden className="pane absolute top-0 right-1.5 bottom-1.5 left-0" />
      {column === "inspector" && !reels ? (
        <section ref={panel} className="pane relative flex min-h-0 flex-1 flex-col overflow-hidden">
          <SharedColumnHeader panel={panel} />
          <div className="flex min-h-0 flex-1 [&>aside]:min-h-0 [&>aside]:flex-1 [&>aside]:rounded-none [&>aside]:bg-transparent [&>aside]:outline-0">
            <Inspector width={width} />
          </div>
        </section>
      ) : (
        <AiPanel panelRef={panel} shared={!reels} className="relative min-h-0 flex-1" />
      )}
      <Splitter
        what="AI panel"
        axis="x"
        grow={-1}
        size={width}
        min={PANE_MIN.inspector}
        max={max}
        onResize={(w) => setPane("inspector", w)}
        onReset={() => setPane("inspector", null)}
        className="absolute top-0 bottom-1.5 -left-2"
      />
    </div>
  );
}

type Edges = { l?: true; r?: true; t?: true; b?: true };
const HANDLES: [Edges, string, string][] = [
  [{ l: true }, "left-0 top-3 bottom-3 w-1.5 cursor-ew-resize", ""],
  [{ r: true }, "right-0 top-3 bottom-3 w-1.5 cursor-ew-resize", ""],
  [{ t: true }, "top-0 left-3 right-3 h-1.5 cursor-ns-resize", ""],
  [{ b: true }, "bottom-0 left-3 right-3 h-1.5 cursor-ns-resize", ""],
  [{ l: true, t: true }, "left-0 top-0 h-3 w-3 cursor-nwse-resize", ""],
  [{ r: true, t: true }, "right-0 top-0 h-3 w-3 cursor-nesw-resize", ""],
  [{ l: true, b: true }, "left-0 bottom-0 h-3 w-3 cursor-nesw-resize", ""],
  [{ r: true, b: true }, "right-0 bottom-0 h-3 w-3 cursor-nwse-resize", "Resize AI panel"],
];

function resize(e: React.PointerEvent, edges: Edges, start: Rect) {
  if (e.button !== 0) return;
  e.preventDefault();
  const sx = e.clientX;
  const sy = e.clientY;
  followPointer({
    move: (ev) => {
      const dx = ev.clientX - sx;
      const dy = ev.clientY - sy;
      // A dragged left or top edge moves that edge and keeps the opposite one where it is.
      const w = Math.max(300, start.w + (edges.r ? dx : edges.l ? -dx : 0));
      const h = Math.max(320, start.h + (edges.b ? dy : edges.t ? -dy : 0));
      const x = edges.l ? start.x + start.w - w : start.x;
      const y = edges.t ? start.y + start.h - h : start.y;
      useDock.setState({ float: clampFloat({ x, y, w, h }) });
    },
  });
}

/** Floats over the editor wherever it was dropped; its edges and corners resize it. */
export function FloatingAiPanel({ rect }: { rect: Rect }) {
  const panel = useRef<HTMLElement>(null);
  return (
    <div data-floating className="fixed z-[80] flex rounded-xl shadow-[0_18px_50px_rgb(0_0_0/.55)]" style={{ left: rect.x, top: rect.y, width: rect.w, height: rect.h }}>
      <AiPanel panelRef={panel} className="min-h-0 flex-1 outline-white/[.12]" />
      {HANDLES.map(([edges, cls, label]) => (
        <div
          key={cls}
          onPointerDown={(e) => resize(e, edges, rect)}
          {...(label
            ? {
                role: "separator",
                "aria-label": label,
                tabIndex: 0,
                title: "Drag to resize. With the keyboard, ←/→ change the width and ↑/↓ the height.",
                onKeyDown: (e: React.KeyboardEvent) => {
                  if (!e.key.startsWith("Arrow")) return;
                  e.preventDefault();
                  e.stopPropagation();
                  const step = e.shiftKey ? 96 : 24;
                  const dw = e.key === "ArrowRight" ? step : e.key === "ArrowLeft" ? -step : 0;
                  const dh = e.key === "ArrowDown" ? step : e.key === "ArrowUp" ? -step : 0;
                  useDock.setState({ float: clampFloat({ ...rect, w: rect.w + dw, h: rect.h + dh }) });
                },
              }
            : {})}
          className={`absolute z-10 ${cls} focus-visible:rounded-sm`}
        />
      ))}
    </div>
  );
}
