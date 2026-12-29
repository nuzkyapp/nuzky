import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { AudioWaveform, Blend, ChevronRight, ClipboardCopy, ClipboardPaste, Copy, FolderSearch, Layers2, LayoutGrid, ListChecks, Paintbrush, Puzzle, Replace, RotateCwSquare, Rows3, Scissors, ScissorsLineDashed, Snowflake, Speech, Trash2, TrianglesCenterlineDashedHorizontal, TrianglesCenterlineDashedVertical, Unlink } from "lucide-react";
import { chose } from "../../lib/exit";
import { shotOf } from "../../lib/shots";
import { pickAndFill, pickAndRelink, pickAndReplace } from "../panel/assets";
import { MAIN_TRACK, addTransition, transitionsInUse, mainCuts, openCut, sameTransition, transitionName, nothingCopied, attributeTargets, canSplitClip, copySelection, cutSelection, deleteSelection, detachAudio, detachBlocker, duplicateAsLayer, duplicateSelection, findClip, flipBlocker, flipSelection, freezeAtPlayhead, freezeBlocker, onVideoTrack, pasteAttributes, pasteAttributesBlocker, pasteClips, replaceBlocker, rotateBlocker, rotateSelection, selectTrack, splitAtPlayhead, splitSoundBlocker, useLockWhy, useEditor } from "../../lib/store";
import { editSpeech, speechOf } from "../../lib/readAloud";
import { SPLITTING, splitSound, useSplitSound } from "../../lib/splitSound";
import type { Clip } from "../../lib/types";
import { useKeyLabels } from "../../lib/keys";
import { KeyCaps, Menu, type MenuEntry } from "../ui";
import { TRANSITION_ICONS } from "../panel/TransitionsTab";
import { copyToTimeline } from "../../lib/timelines";
import { formatTime } from "../../lib/time";
import { FormatShape } from "../FormatShape";

export interface MenuAt {
  clipId: string;
  x: number;
  y: number;
}

function Item({ icon, label, shortcut, disabled, reason, onSelect }: { icon: ReactNode; label: string; shortcut?: string; disabled?: boolean; reason?: string | null; onSelect: () => void }) {
  return (
    // Disabled items stay reachable with ↑/↓, as in other menus, so their reason is read out.
    <button
      type="button"
      role="menuitem"
      aria-disabled={disabled || undefined}
      title={disabled ? (reason ?? undefined) : undefined}
      onClick={
        disabled
          ? undefined
          : (e) => {
              chose(e.currentTarget);
              onSelect();
            }
      }
      className="group flex h-7 w-full items-center gap-2 rounded-md px-2 text-left text-[13px] text-fg hover:bg-white/[.08] focus-visible:bg-white/[.08] aria-disabled:cursor-not-allowed aria-disabled:text-subtle aria-disabled:hover:bg-transparent aria-disabled:focus-visible:bg-white/[.08]"
    >
      <span className="text-muted group-aria-disabled:text-subtle">{icon}</span>
      <span className="min-w-0 flex-1 truncate">{label}</span>
      <KeyCaps chord={shortcut} className="group-aria-disabled:opacity-60" />
    </button>
  );
}

/**
 * Right-click menu for a clip. Every action applies to the selection, which a right-click outside
 * it replaces with the clicked clip; with several clips selected the labels say how many.
 */
export function ClipMenu({ at, onClose }: { at: MenuAt; onClose: () => void }) {
  const { key } = useKeyLabels();
  const ref = useRef<HTMLDivElement>(null);
  const project = useEditor((s) => s.snap!.project);
  const selection = useEditor((s) => s.selection);
  const missing = useEditor((s) => s.snap!.missing);
  const [pos, setPos] = useState({ x: at.x, y: at.y });
  const [transitions, setTransitions] = useState<{ keyboard: boolean } | null>(null);
  const transitionItem = useRef<HTMLButtonElement>(null);
  const [timelineMenu, setTimelineMenu] = useState<{ keyboard: boolean } | null>(null);
  const timelineItem = useRef<HTMLButtonElement>(null);
  const timelines = useEditor((s) => s.snap!.timelines);
  const found = findClip(project, at.clipId);
  const picked = selection.map((id) => findClip(project, id)?.clip).filter((c): c is Clip => !!c);
  const lockWhy = useLockWhy();
  const locked = lockWhy !== null;
  const clipboard = useEditor((s) => s.clipboard);
  const splittable = useEditor((s) => picked.filter((c) => canSplitClip(c, s.timeUs, project.canvas.fps)).length);
  const atEdge = useEditor((s) => picked.some((c) => s.timeUs >= c.startUs && s.timeUs <= c.startUs + c.durationUs));
  const freezeReason = useEditor((s) =>
    picked.length > 1 ? "select one video clip to freeze its frame" : found ? freezeBlocker(project, selection, Math.round(s.timeUs), found.clip) : null,
  );

  // Focus goes back where it was when the menu opened, unless an action moved it elsewhere.
  const splitting = useSplitSound((s) => !!s.job);
  const [opener] = useState(() => document.activeElement as HTMLElement | null);
  useLayoutEffect(
    () => () => {
      const active = document.activeElement;
      const lost = !active || active === document.body || !!ref.current?.contains(active);
      if (lost && opener?.isConnected && opener !== document.body) opener.focus({ preventScroll: true });
    },
    [opener],
  );

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    // Keep the menu inside the window.
    // Its size before it grows in from 96 % (menu-in).
    setPos({ x: Math.min(at.x, window.innerWidth - el.offsetWidth - 8), y: Math.min(at.y, window.innerHeight - el.offsetHeight - 8) });
    el.querySelector<HTMLElement>("[role=menuitem]:not([aria-disabled=true])")?.focus();
  }, [at]);

  useEffect(() => {
    // The transitions submenu is a menu of its own outside this one, which closes itself on Esc.
    const submenu = (e: Event) => !!(e.target as Element | null)?.closest?.("[data-menu]");
    const close = (e: Event) => !ref.current?.contains(e.target as Node) && !submenu(e) && onClose();
    // Esc closes the menu only, wherever focus is, and never also clears the selection.
    const esc = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || submenu(e)) return;
      e.stopPropagation();
      onClose();
    };
    window.addEventListener("pointerdown", close, true);
    window.addEventListener("wheel", close, true);
    window.addEventListener("blur", onClose);
    window.addEventListener("keydown", esc, true);
    return () => {
      window.removeEventListener("pointerdown", close, true);
      window.removeEventListener("wheel", close, true);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("keydown", esc, true);
    };
  }, [onClose]);

  if (!found || picked.length === 0) return null;
  const { clip } = found;
  const shot = shotOf(project, clip.id);
  const n = picked.length;
  const many = (one: string, verb: string) => (n === 1 ? one : `${verb} ${n} clips`);
  const layers = picked.filter((c) => onVideoTrack(project, c.id)).length;
  const detachable = picked.filter((c) => !detachBlocker(project, c));
  const detachReason = n === 1 ? detachBlocker(project, picked[0]) : "None of the selected clips has sound to detach";
  const splitSounds = picked.filter((c) => !splitSoundBlocker(project, c));
  const replaceReason = replaceBlocker(project, selection);
  const rotateReason = rotateBlocker(project, selection);
  const flipReason = flipBlocker(project, selection);
  const gone = clip.content.type === "media" && missing.includes(clip.content.assetId) ? project.assets.find((a) => clip.content.type === "media" && a.id === clip.content.assetId) : undefined;
  const copies = clipboard?.length ?? 0;
  const looks = attributeTargets(project, selection, clipboard).reduce((sum, g) => sum + g.clipIds.length, 0);
  const run = (fn: () => unknown) => () => {
    onClose();
    fn();
  };
  const others = timelines.filter((t) => !t.open);
  const timelineAnchor = timelineItem.current?.getBoundingClientRect();
  const openTimelines = (keyboard: boolean) => {
    if (locked) return;
    setTransitions(null);
    setTimelineMenu({ keyboard });
  };
  const cut = mainCuts(project).find((c) => c.clipId === clip.id);
  const transitionReason = locked
    ? lockWhy
    : n > 1
      ? "Select one clip on the main track"
      : found.track.id !== MAIN_TRACK
        ? "Transitions go between clips on the main track"
        : !cut
          ? "The first clip has no cut before it"
          : null;
  const offered = [{ kind: "dissolve" as const, look: undefined }, ...transitionsInUse(project).filter((t) => t.look || t.kind !== "dissolve")];
  const transitionMenu: MenuEntry[] = [
    ...offered.map(({ kind, look }) => {
      const Icon = look ? Puzzle : TRANSITION_ICONS[kind];
      const plain = kind === "dissolve" && !look;
      return { label: look?.name ?? transitionName(kind), icon: <Icon size={14} />, keys: plain ? key("addTransition") : undefined, checked: sameTransition(cut?.transition ?? null, { kind, look }), run: () => void addTransition(clip.id, kind, look) };
    }),
    "separator",
    { label: "All transitions…", icon: <LayoutGrid size={14} />, run: () => openCut(clip.id) },
  ];
  const openTransitions = (keyboard: boolean) => {
    if (transitionReason) return;
    setTimelineMenu(null);
    setTransitions({ keyboard });
  };
  const anchor = transitions && transitionItem.current?.getBoundingClientRect();

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    e.stopPropagation();
    if ((e.key === "ArrowRight" || e.key === "Enter" || e.key === " ") && document.activeElement === transitionItem.current) {
      e.preventDefault();
      return openTransitions(true);
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = [...(ref.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLElement);
    items[(i + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]?.focus();
  };

  return (
    <div
      ref={ref}
      data-exit
      role="menu"
      aria-label={n === 1 ? "Clip actions" : `Actions for ${n} clips`}
      onKeyDown={onKeyDown}
      onPointerOver={(e) => {
        // Only another item of this menu closes the submenu: not its padding on the way there, nor the submenu, whose
        // events reach here through React's tree.
        const item = (e.target as Element).closest<HTMLElement>("[role=menuitem]");
        if (!item || !ref.current?.contains(item)) return;
        if (item !== transitionItem.current) setTransitions(null);
        if (item !== timelineItem.current) setTimelineMenu(null);
        if ((transitions && item !== transitionItem.current) || (timelineMenu && item !== timelineItem.current)) item.focus({ preventScroll: true });
      }}
      onContextMenu={(e) => e.preventDefault()}
      className="overlay menu-in fixed z-[110] w-60 rounded-xl p-1"
      style={{ left: pos.x, top: pos.y, transformOrigin: `${at.x - pos.x}px ${at.y - pos.y}px` }}
    >
      {/* Split takes the selected clips under the playhead, like S. */}
      <Item
        icon={<Scissors size={14} />}
        label={n === 1 || splittable === 0 ? "Split at playhead" : splittable === n ? `Split ${n} clips` : `Split ${splittable} of ${n} clips at playhead`}
        shortcut={key("split")}
        disabled={locked || splittable === 0}
        reason={
          locked
            ? lockWhy
            : atEdge
              ? "Move the playhead at least a frame away from the clip's edge to split it"
              : n === 1
                ? "Move the playhead over this clip to split it"
                : "Move the playhead over the selected clips to split them"
        }
        onSelect={run(splitAtPlayhead)}
      />
      <Item
        icon={<Snowflake size={14} />}
        label="Freeze frame"
        shortcut={key("freeze")}
        disabled={locked || !!freezeReason}
        reason={locked ? lockWhy : freezeReason && freezeReason[0].toUpperCase() + freezeReason.slice(1)}
        onSelect={run(() => freezeAtPlayhead(clip))}
      />
      <button
        ref={transitionItem}
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={!!transitions}
        aria-disabled={!!transitionReason || undefined}
        title={transitionReason ?? undefined}
        onPointerEnter={() => openTransitions(false)}
        onClick={() => openTransitions(false)}
        className={`group flex h-7 w-full items-center gap-2 rounded-md px-2 text-left text-[13px] text-fg hover:bg-white/[.08] focus-visible:bg-white/[.08] aria-disabled:cursor-not-allowed aria-disabled:text-subtle aria-disabled:hover:bg-transparent aria-disabled:focus-visible:bg-white/[.08] ${transitions ? "bg-white/[.08]" : ""}`}
      >
        <span className="text-muted group-aria-disabled:text-subtle">
          <Blend size={14} />
        </span>
        <span className="flex-1">Transition in</span>
        <ChevronRight size={14} className="text-muted group-aria-disabled:text-subtle" />
      </button>
      {transitions && anchor && (
        <Menu
          items={transitionMenu}
          label="Transition in"
          keyboard={transitions.keyboard}
          minWidth={200}
          at={anchor.right + 220 > window.innerWidth ? { x: anchor.left - 4, y: anchor.top - 4, align: "end" } : { x: anchor.right + 4, y: anchor.top - 4 }}
          onClose={(chose) => {
            setTransitions(null);
            if (chose) onClose();
            else transitionItem.current?.focus({ preventScroll: true });
          }}
        />
      )}
      <Item icon={<Copy size={14} />} label={many("Duplicate", "Duplicate")} shortcut={key("duplicate")} disabled={locked} reason={lockWhy ?? undefined} onSelect={run(duplicateSelection)} />
      <Item
        icon={<Layers2 size={14} />}
        label={n === 1 || layers === 0 ? "Duplicate as layer" : layers === n ? `Duplicate ${n} clips as layer` : `Duplicate ${layers} of ${n} clips as layer`}
        disabled={locked || layers === 0}
        reason={locked ? lockWhy : n === 1 ? "Only clips on video tracks duplicate as a layer" : "None of the selected clips is on a video track"}
        onSelect={run(duplicateAsLayer)}
      />
      <Item
        icon={<Unlink size={14} />}
        label={n === 1 || detachable.length === 0 ? "Detach audio" : `Detach audio of ${detachable.length} clip${detachable.length === 1 ? "" : "s"}`}
        disabled={locked || detachable.length === 0}
        reason={locked ? lockWhy : detachReason}
        onSelect={run(() => detachAudio(detachable.map((c) => c.id)))}
      />
      <Item icon={<RotateCwSquare size={14} />} label="Rotate 90°" disabled={locked || !!rotateReason} reason={locked ? lockWhy : rotateReason} onSelect={run(rotateSelection)} />
      <Item icon={<TrianglesCenterlineDashedVertical size={14} />} label="Flip horizontally" disabled={locked || !!flipReason} reason={locked ? lockWhy : flipReason} onSelect={run(() => flipSelection("horizontal"))} />
      <Item icon={<TrianglesCenterlineDashedHorizontal size={14} />} label="Flip vertically" disabled={locked || !!flipReason} reason={locked ? lockWhy : flipReason} onSelect={run(() => flipSelection("vertical"))} />
      {n === 1 && speechOf(project, clip) && <Item icon={<Speech size={14} />} label="Change what it says…" disabled={locked} reason={lockWhy ?? undefined} onSelect={run(() => editSpeech(clip.id))} />}
      <Item
        icon={<AudioWaveform size={14} />}
        label={n === 1 || splitSounds.length === 0 ? "Split voice and background" : `Split voice of ${splitSounds.length} clip${splitSounds.length === 1 ? "" : "s"}`}
        disabled={locked || splitting || splitSounds.length === 0}
        reason={locked ? lockWhy : splitting ? SPLITTING : n === 1 ? splitSoundBlocker(project, picked[0]) : "None of the selected clips has sound to split"}
        onSelect={run(() => void splitSound(splitSounds.map((c) => c.id)))}
      />
      {gone && <Item icon={<FolderSearch size={14} />} label="Relink media…" disabled={locked} reason={lockWhy ?? undefined} onSelect={run(() => pickAndRelink(gone))} />}
      <Item
        icon={<Replace size={14} />}
        label={shot ? "Choose a video…" : "Replace media…"}
        disabled={locked || !!replaceReason}
        reason={locked ? lockWhy : replaceReason}
        onSelect={run(() => (shot ? pickAndFill(shot.clip.id, false) : pickAndReplace(clip.id, found.track.kind === "audio")))}
      />
      <Item icon={<ListChecks size={14} />} label="Select all on track" onSelect={run(() => selectTrack(clip.id))} />
      <div className="mx-2 my-1 h-px bg-white/[.08]" />
      <Item icon={<ScissorsLineDashed size={14} />} label={many("Cut", "Cut")} shortcut={key("cut")} disabled={locked} reason={lockWhy ?? undefined} onSelect={run(cutSelection)} />
      <Item icon={<ClipboardCopy size={14} />} label={many("Copy", "Copy")} shortcut={key("copy")} onSelect={run(copySelection)} />
      {others.length > 0 && (
        <button
          ref={timelineItem}
          type="button"
          role="menuitem"
          aria-haspopup="menu"
          aria-expanded={!!timelineMenu}
          aria-disabled={locked || undefined}
          title={locked ? lockWhy : undefined}
          data-copy-to-timeline
          onPointerEnter={() => openTimelines(false)}
          onClick={(e) => openTimelines(e.detail === 0)}
          onKeyDown={(e) => {
            if (e.key !== "ArrowRight") return;
            e.preventDefault();
            e.stopPropagation();
            openTimelines(true);
          }}
          className={`group flex h-7 w-full items-center gap-2 rounded-md px-2 text-left text-[13px] text-fg hover:bg-white/[.08] focus-visible:bg-white/[.08] aria-disabled:cursor-not-allowed aria-disabled:text-subtle aria-disabled:hover:bg-transparent aria-disabled:focus-visible:bg-white/[.08] ${timelineMenu ? "bg-white/[.08]" : ""}`}
        >
          <span className="text-muted group-aria-disabled:text-subtle">
            <Rows3 size={14} />
          </span>
          <span className="flex-1">Copy to timeline</span>
          <ChevronRight size={14} className="text-muted group-aria-disabled:text-subtle" />
        </button>
      )}
      {timelineMenu && timelineAnchor && (
        <Menu
          items={others.map((t) => ({ label: t.name, icon: <FormatShape width={t.width} height={t.height} size={13} />, shortcut: formatTime(t.durationUs), run: () => void copyToTimeline(t) }))}
          label="Copy to timeline"
          keyboard={timelineMenu.keyboard}
          minWidth={200}
          at={timelineAnchor.right + 220 > window.innerWidth ? { x: timelineAnchor.left - 4, y: timelineAnchor.top - 4, align: "end" } : { x: timelineAnchor.right + 4, y: timelineAnchor.top - 4 }}
          onClose={(chose) => {
            setTimelineMenu(null);
            if (chose) onClose();
            else timelineItem.current?.focus({ preventScroll: true });
          }}
        />
      )}
      <Item
        icon={<ClipboardPaste size={14} />}
        label={copies > 1 ? `Paste ${copies} clips at playhead` : "Paste at playhead"}
        shortcut={key("paste")}
        disabled={locked || copies === 0}
        reason={locked ? lockWhy : nothingCopied()}
        onSelect={run(pasteClips)}
      />
      <Item
        icon={<Paintbrush size={14} />}
        label={looks > 1 ? `Paste attributes to ${looks} clips` : "Paste attributes"}
        shortcut={key("pasteAttributes")}
        disabled={locked || looks === 0}
        reason={locked ? lockWhy : pasteAttributesBlocker(project, selection, clipboard)}
        onSelect={run(pasteAttributes)}
      />
      <div className="mx-2 my-1 h-px bg-white/[.08]" />
      <Item icon={<Trash2 size={14} />} label={many("Delete", "Delete")} shortcut={key("delete")} disabled={locked} reason={lockWhy ?? undefined} onSelect={run(deleteSelection)} />
    </div>
  );
}
