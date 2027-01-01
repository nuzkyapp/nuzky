import { Ellipsis, Plus } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { SavedList } from "../../lib/savedList";
import { useEditor } from "../../lib/store";
import { IconButton, Menu, PresetTile, lockedProps, useLockReason } from "../ui";
import { NameField } from "./CaptionStyles";

/**
 * Things of the user's own as tiles, such as My layouts: + saves the current one under a name typed in place, a tile
 * applies it, and its menu renames and deletes it.
 */
export function OwnTiles<T extends { name: string }>({
  list,
  title,
  add: addLabel,
  noAdd = null,
  shown = () => true,
  selected,
  onPick,
  onSave,
  draw,
  short = false,
}: {
  list: SavedList<T>;
  title: string;
  /** What + does. */
  add: string;
  /** Why there is nothing to save now, or null. */
  noAdd?: string | null;
  shown?: (item: T) => boolean;
  selected: (item: T) => boolean;
  onPick: (item: T) => void;
  /** Saves the current one under `name`; returns why not, or null. */
  onSave: (name: string) => string | null;
  draw: (item: T) => ReactNode;
  /** As PresetTile's. */
  short?: boolean;
}) {
  const lock = useLockReason();
  const { what } = list;
  const all = list.useItems();
  const items = all.filter(shown);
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
  const unique = () => {
    for (let n = 1; ; n++) if (!all.some((l) => l.name.toLowerCase() === `my ${what} ${n}`)) return `My ${what} ${n}`;
  };
  const done = (name: string | null) => {
    setNaming(null);
    setFocus({ name });
  };
  const save = (name: string) => {
    const from = naming?.from ?? null;
    if (lock || from === name) return done(from);
    const error = from ? list.rename(from, name) : onSave(name);
    if (error) setNaming({ from, error });
    else done(name);
  };
  const remove = (name: string) => {
    const at = all.findIndex((l) => l.name === name);
    if (at < 0) return;
    const item = all[at];
    list.remove(name);
    const left = items.filter((l) => l.name !== name);
    const index = items.findIndex((l) => l.name === name);
    setFocus({ name: (left[index] ?? left[index - 1])?.name ?? null });
    useEditor.getState().toast({
      kind: "info",
      text: `Deleted “${name}”`,
      action: {
        label: "Undo",
        run: () => {
          const error = list.save(item, Math.min(at, list.items().length));
          if (error) useEditor.getState().toast({ kind: "error", text: error });
        },
      },
    });
  };
  const startNaming = () => setNaming({ from: null });
  const blocked = lock ?? noAdd;

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex min-h-6 items-center justify-between gap-2">
        <span className="text-[12px] text-muted">{title}</span>
        <IconButton ref={add} label={noAdd ?? addLabel} disabled={!!naming || !!noAdd} onClick={startNaming} className="h-6 w-6">
          <Plus size={14} />
        </IconButton>
      </div>
      {naming && (
        <NameField
          key={naming.from ?? ""}
          label={`${what[0].toUpperCase()}${what.slice(1)} name`}
          initial={naming.from ?? unique()}
          error={naming.error}
          onSave={save}
          onCancel={() => done(naming.from)}
        />
      )}
      {items.length > 0 ? (
        <div className="grid grid-cols-3 gap-2" {...{ [`data-my-${what}s`]: "" }}>
          {items.map((l) => {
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
                <PresetTile label={l.name} short={short} selected={selected(l)} onClick={() => onPick(l)}>
                  {draw(l)}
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
          <div className="grid grid-cols-2 gap-2">
            <button
              type="button"
              {...lockedProps(blocked)}
              onClick={blocked ? undefined : startNaming}
              className={`flex min-w-0 items-center justify-center gap-1 whitespace-nowrap rounded-[10px] border border-dashed border-white/[.15] text-[11px] text-muted transition-colors duration-[120ms] hover:border-white/30 hover:text-fg aria-disabled:cursor-not-allowed aria-disabled:opacity-40 ${short ? "h-9" : "aspect-[4/3]"}`}
            >
              <Plus size={12} className="shrink-0" /> Save {what}
            </button>
          </div>
        )
      )}
      {menu && (
        <Menu
          label={`${menu.name} ${what}`}
          at={menu.at}
          keyboard={menu.keyboard}
          onClose={(chose) => {
            if (!chose) setFocus({ name: menu.name });
            setMenu(null);
          }}
          items={[
            { label: "Rename", keys: "F2", run: () => setNaming({ from: menu.name }) },
            { label: "Delete", danger: true, run: () => remove(menu.name) },
          ]}
        />
      )}
    </div>
  );
}
