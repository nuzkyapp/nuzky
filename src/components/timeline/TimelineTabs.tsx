import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent as ReactPointerEvent } from "react";
import { ArrowLeft, ArrowRight, ChevronDown, Copy, Download, List, Pencil, Plus, Ratio, SquarePlus, Trash2 } from "lucide-react";
import { followPointer } from "../../lib/drag";
import { FORMATS, formatLabel, sameRatio } from "../../lib/presets";
import { AI_EDITING, readOnlyWhy, useAiLocked, useEditor } from "../../lib/store";
import { formatTime } from "../../lib/time";
import { addTimeline, deleteTimeline, duplicateTimeline, exportTimeline, moveTimeline, openTimeline, renameTimeline, switchBlocked, useTimelines } from "../../lib/timelines";
import type { TimelineInfo } from "../../lib/types";
import { useVoiceover } from "../../lib/voiceover";
import { FormatShape } from "../home/Home";
import { IconButton, Menu, type MenuEntry } from "../ui";

const MAX_NAME = 100;
/** How far a tab is dragged before it moves, in px, so a click with a shaky hand stays a click. */
const DRAG_PX = 4;

type At = { x: number; y: number; align?: "end"; above?: true };

const NOTHING_ON_IT = "Add something to this timeline first";

/** Ends what is being typed anywhere, which saves it on the timeline it is for: fields save as they lose the keyboard. */
function commitTyping() {
  const el = document.activeElement;
  if (el instanceof HTMLElement && el.matches("input, textarea, [contenteditable]")) el.blur();
}

const copyAs = (timeline: TimelineInfo): MenuEntry[] =>
  FORMATS.filter((f) => !sameRatio(f, timeline)).map((f) => ({
    label: f.label,
    shortcut: f.hint,
    icon: <FormatShape width={f.width} height={f.height} size={14} />,
    run: () => void duplicateTimeline(timeline, f),
  }));

/** What makes another timeline, from `open`: the same menu beside the tools and after the tabs. */
const newItems = (open: TimelineInfo): MenuEntry[] => {
  const empty = open.clips === 0 ? NOTHING_ON_IT : null;
  return [
    { label: "Empty timeline", icon: <Plus size={14} />, run: () => void addTimeline() },
    "separator",
    { label: "Duplicate this one", icon: <Copy size={14} />, disabled: empty, run: () => void duplicateTimeline(open) },
    ...copyAs(open).map((item) => (item === "separator" ? item : { ...item, label: `Duplicate in ${item.label}`, disabled: empty })),
  ];
};

/** Why timelines cannot change now, and why they cannot be switched. */
function useWhy() {
  const locked = useAiLocked();
  const readOnly = useEditor((s) => (s.snap?.readOnly ? readOnlyWhy(s.snap) : null));
  const recording = useVoiceover((s) => switchBlocked(s.phase));
  const busy = recording ?? (locked && !readOnly ? AI_EDITING : null);
  return { change: readOnly ?? busy, open: busy };
}

/** The first way to a second timeline, beside the timeline's other tools; the tabs take over once there are two. */
export function NewTimelineButton({ className }: { className?: string }) {
  const only = useEditor((s) => (s.snap?.timelines.length === 1 ? s.snap.timelines[0] : null));
  const { change } = useWhy();
  const [menu, setMenu] = useState<{ at: At; keyboard: boolean } | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  if (!only) return null;
  return (
    <>
      <IconButton
        ref={button}
        round
        className={className}
        aria-haspopup="menu"
        aria-expanded={!!menu}
        data-new-timeline
        label={change ? `New timeline: ${change}` : "New timeline"}
        disabled={!!change}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({ at: { x: r.right, y: r.bottom + 4, align: "end" }, keyboard: e.detail === 0 });
        }}
      >
        <SquarePlus size={16} />
      </IconButton>
      {menu && (
        <Menu
          label="New timeline"
          at={menu.at}
          keyboard={menu.keyboard}
          items={newItems(only)}
          onClose={(chose) => {
            setMenu(null);
            if (!chose) button.current?.focus();
          }}
        />
      )}
    </>
  );
}

function NameField({ timeline }: { timeline: TimelineInfo }) {
  const [draft, setDraft] = useState(timeline.name);
  const done = useRef(false);
  const finish = (save: boolean) => {
    if (done.current) return;
    done.current = true;
    if (save && draft.trim() && draft.trim() !== timeline.name) void renameTimeline(timeline.id, draft.trim());
    useTimelines.setState({ renaming: null });
  };
  return (
    <input
      autoFocus
      aria-label="Timeline name"
      maxLength={MAX_NAME}
      value={draft}
      onFocus={(e) => e.currentTarget.select()}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => finish(true)}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(true);
        if (e.key === "Escape") finish(false);
      }}
      className="h-6 w-[160px] rounded-md border border-accent bg-white/[.06] px-1.5 text-[12px] font-medium text-fg"
    />
  );
}

/**
 * The project's timelines as tabs over the timeline's tools, once there are two. The open one is what the preview, the
 * inspector and Export work on. A tab drags along the strip, and its menu holds the rest.
 */
export function TimelineTabs() {
  const timelines = useEditor((s) => s.snap?.timelines);
  const renaming = useTimelines((s) => s.renaming);
  const why = useWhy();
  const strip = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<{ id: string; at: At; keyboard: boolean } | null>(null);
  /** The tab being dragged and the place it would take. */
  const [drag, setDrag] = useState<{ id: string; to: number } | null>(null);
  const openId = timelines?.find((t) => t.open)?.id;
  const tabOf = (id: string) => strip.current?.querySelector<HTMLElement>(`[data-timeline-tab="${id}"]`);

  useLayoutEffect(() => {
    if (openId) tabOf(openId)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [openId]);
  // Renamed from the keyboard, the tab keeps it; after a double click the keys stay the editor's, so Delete never
  // takes a timeline in place of the selected clip.
  const named = useRef<string | null>(null);
  useEffect(() => {
    if (named.current && !renaming) {
      if (document.activeElement === document.body) tabOf(named.current)?.focus();
      named.current = null;
    }
  }, [renaming]);
  /** The tabs do not all fit, so a list of them stands at their end. */
  const [cut, setCut] = useState(false);
  useLayoutEffect(() => {
    const el = strip.current;
    if (!el) return;
    const measure = () => setCut(el.scrollWidth > el.clientWidth + 1);
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [timelines, renaming]);
  const [more, setMore] = useState<{ what: "new" | "all"; at: At; keyboard: boolean } | null>(null);

  if (!timelines || timelines.length < 2) return null;

  const rename = (id: string, keyboard: boolean) => {
    if (why.change) return;
    named.current = keyboard ? id : null;
    useTimelines.setState({ renaming: id });
  };
  const under = (e: MouseEvent<HTMLElement>): At => {
    const r = e.currentTarget.getBoundingClientRect();
    return { x: r.left, y: r.bottom + 6 };
  };
  /** Over the tab, as under it there is no room for the menu in a low window. */
  const over = (el: Element): At => {
    const r = el.getBoundingClientRect();
    return { x: r.left, y: r.top - 6, above: true };
  };
  const move = (id: string, by: 1 | -1) => {
    const to = timelines.findIndex((t) => t.id === id) + by;
    if (to >= 0 && to < timelines.length && !why.change) void moveTimeline(id, to);
  };

  const onKey = (e: KeyboardEvent, t: TimelineInfo, i: number) => {
    const by = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
    if (by && e.altKey) move(t.id, by);
    else if (by && !e.ctrlKey && !e.metaKey && !e.shiftKey) tabOf(timelines[(i + by + timelines.length) % timelines.length].id)?.focus();
    else if (e.key === "Home" || e.key === "End") tabOf(timelines[e.key === "Home" ? 0 : timelines.length - 1].id)?.focus();
    else if (e.key === "F2") rename(t.id, true);
    else if ((e.key === "Delete" || e.key === "Backspace") && !why.change) void deleteTimeline(t);
    else if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
      setMenu({ id: t.id, at: over(e.currentTarget), keyboard: true });
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };

  const startDrag = (e: ReactPointerEvent, id: string) => {
    if (e.button !== 0 || why.change) return;
    const from = e.clientX;
    let to: number | null = null;
    followPointer({
      move: (ev) => {
        if (to === null && Math.abs(ev.clientX - from) < DRAG_PX) return;
        const others = timelines.filter((t) => t.id !== id).map((t) => tabOf(t.id)!.getBoundingClientRect());
        to = others.filter((r) => ev.clientX > r.left + r.width / 2).length;
        setDrag({ id, to });
      },
      up: () => {
        setDrag(null);
        if (to !== null && to !== timelines.findIndex((t) => t.id === id)) void moveTimeline(id, to);
      },
      cancel: () => setDrag(null),
    });
  };

  const shown = drag
    ? (() => {
        const rest = timelines.filter((t) => t.id !== drag.id);
        rest.splice(drag.to, 0, timelines.find((t) => t.id === drag.id)!);
        return rest;
      })()
    : timelines;
  const of = menu && timelines.find((t) => t.id === menu.id);
  const at = of ? timelines.indexOf(of) : 0;
  const items = (t: TimelineInfo): MenuEntry[] => [
    { label: "Rename", keys: "F2", icon: <Pencil size={14} />, disabled: why.change, run: () => rename(t.id, !!menu?.keyboard) },
    { label: "Duplicate", icon: <Copy size={14} />, disabled: why.change, run: () => void duplicateTimeline(t) },
    { label: "Duplicate in", icon: <Ratio size={14} />, disabled: why.change, submenu: copyAs(t) },
    { label: "Export…", icon: <Download size={14} />, disabled: t.clips === 0 ? NOTHING_ON_IT : why.open, run: () => void exportTimeline(t.id) },
    "separator",
    { label: "Move left", icon: <ArrowLeft size={14} />, disabled: why.change ?? (at === 0 ? "It is the first" : null), run: () => move(t.id, -1) },
    { label: "Move right", icon: <ArrowRight size={14} />, disabled: why.change ?? (at === timelines.length - 1 ? "It is the last" : null), run: () => move(t.id, 1) },
    "separator",
    { label: "Delete", icon: <Trash2 size={14} />, danger: true, disabled: why.change, run: () => void deleteTimeline(t) },
  ];

  return (
    <div className="flex h-8 shrink-0 items-center gap-0.5 border-b border-white/[.06] px-2.5 [@media(max-height:720px)]:h-7" data-timelines>
      <div ref={strip} role="tablist" aria-label="Timelines" className="no-scrollbar flex min-w-0 items-center gap-0.5 overflow-x-auto">
        {shown.map((t, i) =>
          renaming === t.id ? (
            <NameField key={t.id} timeline={t} />
          ) : (
            <div key={t.id} className={`group relative flex shrink-0 items-center rounded-md outline-accent has-[[role=tab]:focus-visible]:outline-2 has-[[role=tab]:focus-visible]:outline-offset-[-2px] ${t.open ? "seg-on" : "hover:bg-white/[.05]"} ${drag?.id === t.id ? "opacity-60" : ""}`}>
              <button
                type="button"
                role="tab"
                data-timeline-tab={t.id}
                aria-selected={t.open}
                aria-disabled={(!t.open && !!why.open) || undefined}
                tabIndex={t.open ? 0 : -1}
                title={t.open || !why.open ? `${t.name} · ${formatLabel(t.width, t.height)} · ${formatTime(t.durationUs)}` : why.open}
                // A click leaves the keyboard on the clips, as Delete on a focused tab deletes the timeline.
                onMouseDown={(e) => {
                  e.preventDefault();
                  commitTyping();
                }}
                onPointerDown={(e) => startDrag(e, t.id)}
                onClick={() => void openTimeline(t.id)}
                onDoubleClick={() => rename(t.id, false)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setMenu({ id: t.id, at: { x: e.clientX, y: e.clientY }, keyboard: false });
                }}
                onKeyDown={(e) => onKey(e, t, i)}
                className={`flex h-6 max-w-[200px] items-center gap-1.5 rounded-md pl-2 text-[12px] font-medium transition-colors duration-[120ms] ease-out focus-visible:outline-none aria-disabled:cursor-not-allowed ${t.open ? "pr-0.5 text-fg" : "pr-2 text-muted group-hover:text-fg aria-disabled:opacity-50"}`}
              >
                <span className="flex w-3.5 shrink-0 justify-center" aria-hidden>
                  <FormatShape width={t.width} height={t.height} size={12} />
                </span>
                <span className="truncate">{t.name}</span>
              </button>
              {t.open && (
                <button
                  type="button"
                  aria-haspopup="menu"
                  aria-expanded={menu?.id === t.id}
                  aria-label={`Options of ${t.name}`}
                  title="Rename, duplicate, export or delete this timeline"
                  data-timeline-menu
                  onClick={(e) => {
                    setMenu(menu ? null : { id: t.id, at: over(e.currentTarget.parentElement!), keyboard: e.detail === 0 });
                  }}
                  className="flex h-6 w-5 items-center justify-center rounded-md text-muted hover:text-fg focus-visible:outline-offset-[-2px]"
                >
                  <ChevronDown size={13} />
                </button>
              )}
            </div>
          ),
        )}
      </div>
      {cut && (
        <IconButton label="All timelines" aria-haspopup="menu" aria-expanded={more?.what === "all"} data-all-timelines className="h-6! w-6! shrink-0" onClick={(e) => setMore({ what: "all", at: under(e), keyboard: e.detail === 0 })}>
          <List size={14} />
        </IconButton>
      )}
      <IconButton
        label={why.change ? `New timeline: ${why.change}` : "New timeline"}
        aria-haspopup="menu"
        aria-expanded={more?.what === "new"}
        disabled={!!why.change}
        data-add-timeline
        className="h-6! w-6! shrink-0"
        onClick={(e) => setMore({ what: "new", at: under(e), keyboard: e.detail === 0 })}
      >
        <Plus size={14} />
      </IconButton>
      {more && (
        <Menu
          key={more.what}
          label={more.what === "new" ? "New timeline" : "All timelines"}
          at={more.at}
          keyboard={more.keyboard}
          items={
            more.what === "new"
              ? newItems(timelines.find((t) => t.open)!)
              : timelines.map((t) => ({ label: t.name, shortcut: formatTime(t.durationUs), checked: t.open, disabled: t.open ? null : why.open, run: () => void openTimeline(t.id) }))
          }
          onClose={(chose) => {
            const back = strip.current?.parentElement?.querySelector<HTMLElement>(more.what === "new" ? "[data-add-timeline]" : "[data-all-timelines]");
            setMore(null);
            if (!chose) back?.focus();
          }}
        />
      )}
      {menu && of && (
        <Menu
          key={menu.id}
          label={of.name}
          at={menu.at}
          keyboard={menu.keyboard}
          items={items(of)}
          onClose={(chose) => {
            setMenu(null);
            if (!chose && menu.keyboard) tabOf(menu.id)?.focus();
          }}
        />
      )}
    </div>
  );
}
