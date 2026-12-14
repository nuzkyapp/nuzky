import { Ellipsis, Plus } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { byPart, deleteLayout, partsOf, placeIn, renameLayout, saveLayout, useSavedLayouts, type LayoutPart, type SavedLayout } from "../../lib/savedLayouts";
import { useEditor } from "../../lib/store";
import type { Clip } from "../../lib/types";
import { IconButton, Menu, PresetTile, lockedProps, useLockReason } from "../ui";
import { NameField } from "./CaptionStyles";

/** A saved layout's parts drawn in the frame's shape, numbered in the order clips fill them, part 1 on top. */
function LayoutDiagram({ parts, aspect }: { parts: LayoutPart[]; aspect: number }) {
  const [w, h] = aspect >= 4 / 3 ? [80, 80 / aspect] : [44 * aspect, 44];
  return (
    <svg aria-hidden className="absolute inset-0 m-auto" width={w} height={h} viewBox={`0 0 ${w} ${h}`}>
      <rect x={0.5} y={0.5} width={w - 1} height={h - 1} rx={2} className="fill-none stroke-white/[.14]" />
      {parts
        .map((part, i) => ({ part, i }))
        .reverse()
        .map(({ part: { rect: [l, t, r, b], shape }, i }) => {
          const [pw, ph] = [Math.max(2, (r - l) * w - 2), Math.max(2, (b - t) * h - 2)];
          const rx = Math.max(2, (shape.radius * Math.min(pw, ph)) / 2);
          return (
            <g key={i}>
              <rect x={l * w + 1} y={t * h + 1} width={pw} height={ph} rx={rx} className="fill-bg" />
              <rect x={l * w + 1} y={t * h + 1} width={pw} height={ph} rx={rx} strokeWidth={1.5} className="fill-white/[.14] stroke-bg" />
              <text x={((l + r) / 2) * w} y={((t + b) / 2) * h} dominantBaseline="central" textAnchor="middle" className="fill-fg/80 text-[10px] font-semibold">
                {i + 1}
              </text>
            </g>
          );
        })}
    </svg>
  );
}

/**
 * The user's own layouts for as many clips as are selected: + saves the selected clips' places and edges under a name,
 * a tile puts the clips in them, the clip on the highest track in part 1.
 */
export function MyLayouts({ ordered }: { ordered: Clip[] }) {
  const lock = useLockReason();
  const project = useEditor((s) => s.snap!.project);
  const all = useSavedLayouts((s) => s.layouts);
  const layouts = all.filter((l) => l.parts.length === ordered.length);
  const [naming, setNaming] = useState<{ from: string | null; error?: string } | null>(null);
  const [menu, setMenu] = useState<{ name: string; at: { x: number; y: number }; keyboard: boolean } | null>(null);
  const add = useRef<HTMLButtonElement>(null);
  const tiles = useRef(new Map<string, HTMLElement>());
  const [focus, setFocus] = useState<{ name: string | null } | null>(null);
  useEffect(() => {
    if (!focus) return;
    ((focus.name && tiles.current.get(focus.name)?.querySelector("button")) || add.current)?.focus();
    setFocus(null);
  }, [focus]);
  const aspect = project.canvas.width / project.canvas.height;
  const ids = ordered.map((c) => c.id);
  const unique = () => {
    for (let n = 1; ; n++) if (!all.some((l) => l.name.toLowerCase() === `my layout ${n}`)) return `My layout ${n}`;
  };
  const done = (name: string | null) => {
    setNaming(null);
    setFocus({ name });
  };
  const save = (name: string) => {
    const from = naming?.from ?? null;
    if (lock || from === name) return done(from);
    let error: string | null;
    if (from) error = renameLayout(from, name);
    else {
      const parts = partsOf(project, ordered, useEditor.getState().timeUs);
      error = parts ? saveLayout({ name, parts }) : "Bring every selected clip into the frame to save their layout.";
    }
    if (error) setNaming({ from, error });
    else done(name);
  };
  const remove = (name: string) => {
    const at = all.findIndex((l) => l.name === name);
    const layout: SavedLayout | undefined = all[at];
    if (!layout) return;
    deleteLayout(name);
    const shown = layouts.filter((l) => l.name !== name);
    const index = layouts.findIndex((l) => l.name === name);
    setFocus({ name: (shown[index] ?? shown[index - 1])?.name ?? null });
    useEditor.getState().toast({
      kind: "info",
      text: `Deleted “${name}”`,
      action: {
        label: "Undo",
        run: () => {
          const error = saveLayout(layout, Math.min(at, useSavedLayouts.getState().layouts.length));
          if (error) useEditor.getState().toast({ kind: "error", text: error });
        },
      },
    });
  };
  const startNaming = () => setNaming({ from: null });

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex min-h-6 items-center justify-between gap-2">
        <span className="text-[12px] text-muted">My layouts</span>
        <IconButton ref={add} label="Save the layout of the selected clips" disabled={!!naming} onClick={startNaming} className="h-6 w-6">
          <Plus size={14} />
        </IconButton>
      </div>
      {naming && <NameField key={naming.from ?? ""} label="Layout name" initial={naming.from ?? unique()} error={naming.error} onSave={save} onCancel={() => done(naming.from)} />}
      {layouts.length > 0 ? (
        <div className="grid grid-cols-3 gap-2" data-my-layouts>
          {layouts.map((l) => {
            const openMenu = (at: { x: number; y: number }, keyboard: boolean) => !lock && setMenu({ name: l.name, at, keyboard });
            return (
              <div
                key={l.name}
                ref={(el) => void (el ? tiles.current.set(l.name, el) : tiles.current.delete(l.name))}
                className="group/own relative grid min-w-0"
                onContextMenu={(e) => {
                  e.preventDefault();
                  openMenu({ x: e.clientX, y: e.clientY }, false);
                }}
                onKeyDown={(e) => {
                  if (lock) return;
                  if (e.key === "F2") {
                    e.preventDefault();
                    setNaming({ from: l.name });
                  } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
                    e.preventDefault();
                    const r = e.currentTarget.getBoundingClientRect();
                    openMenu({ x: r.left, y: r.bottom + 4 }, true);
                  }
                }}
              >
                <PresetTile label={l.name} selected={!!byPart(project, ordered, l.parts)} onClick={() => placeIn(ids, l.parts)}>
                  <LayoutDiagram parts={l.parts} aspect={aspect} />
                </PresetTile>
                {!lock && (
                  <button
                    type="button"
                    tabIndex={-1}
                    aria-hidden
                    title="More"
                    onClick={(e) => {
                      const r = e.currentTarget.getBoundingClientRect();
                      openMenu({ x: r.left, y: r.bottom + 4 }, false);
                    }}
                    className="absolute top-1 left-1 flex h-5 w-5 items-center justify-center rounded-full bg-black/55 text-fg opacity-0 transition-opacity duration-[120ms] group-hover/own:opacity-100 hover:bg-black/75"
                  >
                    <Ellipsis size={12} />
                  </button>
                )}
              </div>
            );
          })}
        </div>
      ) : (
        !naming && (
          <div className="grid grid-cols-3 gap-2">
            <button
              type="button"
              {...lockedProps(lock)}
              onClick={lock ? undefined : startNaming}
              className="flex aspect-[4/3] min-w-0 items-center justify-center gap-1 whitespace-nowrap rounded-[10px] border border-dashed border-white/[.15] text-[11px] text-muted transition-colors duration-[120ms] hover:border-white/30 hover:text-fg aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
            >
              <Plus size={12} /> Save layout
            </button>
          </div>
        )
      )}
      {menu && (
        <Menu
          label={`${menu.name} layout`}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            if (!chose) setFocus({ name: menu.name });
            setMenu(null);
          }}
          items={[
            { label: "Rename", shortcut: "F2", run: () => setNaming({ from: menu.name }) },
            { label: "Delete", danger: true, run: () => remove(menu.name) },
          ]}
        />
      )}
    </div>
  );
}
