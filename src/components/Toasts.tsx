import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type RefObject } from "react";
import { flushSync } from "react-dom";
import { AlertCircle, AlertTriangle, CheckCircle2, ChevronDown, Info, X } from "lucide-react";
import appIcon from "../../src-tauri/icons/128x128.png";
import { useEditor, type Toast } from "../lib/store";
import { useUpdates } from "../lib/updates";

/** How long a toast stays, in ms; errors, warnings and sticky notices stay until dismissed. */
const lifetime = (t: Toast) => (t.kind === "error" || t.kind === "warning" || t.sticky ? null : t.action ? 7000 : 5000);

/** The `overlay` shadow with the hairline in the toast's colour; a border would double the hairline. */
const EDGE = {
  error: "shadow-[inset_0_1px_0_rgb(255_255_255/.12),inset_0_0_0_1px_rgb(255_69_58/.55),0_18px_50px_rgb(0_0_0/.55)]",
  warning: "shadow-[inset_0_1px_0_rgb(255_255_255/.12),inset_0_0_0_1px_rgb(255_159_10/.55),0_18px_50px_rgb(0_0_0/.55)]",
} as const;

const WIDTH = 336;
/** Over the preview, so a sentence stays on one line and the video keeps its size. */
const WIDE = 560;

/** Keeps the toasts above `bar`, the controls at the foot of the library, while it is `shown`, so they never cover them. */
export function useToastsAbove(bar: RefObject<HTMLElement | null>, shown = true) {
  useLayoutEffect(() => {
    const el = bar.current;
    if (!shown || !el) return;
    const lift = () => useEditor.setState({ toastLift: el.offsetHeight });
    lift();
    const resized = new ResizeObserver(lift);
    resized.observe(el);
    el.dataset.belowToasts = "";
    return () => {
      delete el.dataset.belowToasts;
      resized.disconnect();
      useEditor.setState({ toastLift: 0 });
    };
  }, [bar, shown]);
}

/** The toasts a small window keeps behind the newest one. */
type Rest = { count: number; open: boolean; toggle: () => void };

const THANKS_MS = 3000;
/** A toast narrower than this has room for both choices of a request only with smaller gaps. */
const TIGHT = 280;

/** What a request of Nuzky's own holds (`thanks` in the store); always as high, whatever it offers. */
function Request({ toast: t, tight, thanked, onThank, close }: { toast: Toast; tight: boolean; thanked: boolean; onThank: () => void; close: (button: HTMLButtonElement) => void }) {
  const link = "-mx-1.5 -my-1 rounded-md px-1.5 py-1 whitespace-nowrap transition-colors duration-[120ms] ease-out hover:bg-white/[.08]";
  return (
    <>
      <img src={appIcon} alt="" draggable={false} className="-m-0.5 size-11 shrink-0" />
      <div className="min-w-0 flex-1">
        <span className="block text-[14px] leading-[18px] font-semibold tracking-[-0.01em]">{thanked ? t.thanks : t.text}</span>
        {!thanked && (
          <div className={`mt-[3px] flex text-[12px] leading-4 ${tight ? "gap-2.5" : "gap-3.5"}`}>
            {t.action && (
              <button
                type="button"
                className={`${link} font-semibold text-accent`}
                onClick={(e) => {
                  e.currentTarget.blur();
                  t.action?.run();
                  onThank();
                }}
              >
                {t.action.label}
              </button>
            )}
            {t.secondary && (
              <button
                type="button"
                className={`${link} text-muted hover:text-fg`}
                onClick={(e) => {
                  t.secondary?.run();
                  close(e.currentTarget);
                }}
              >
                {t.secondary.label}
              </button>
            )}
          </div>
        )}
      </div>
      {!thanked && (
        <button
          type="button"
          aria-label="Dismiss"
          title="Dismiss (Esc)"
          className="absolute top-2 right-2 flex size-[22px] items-center justify-center rounded-full text-muted transition-colors duration-[120ms] ease-out hover:bg-white/[.08] hover:text-fg"
          onClick={(e) => close(e.currentTarget)}
        >
          <X size={13} />
        </button>
      )}
    </>
  );
}

/** One toast. Its time runs only while the stack is neither hovered nor focused. */
function ToastItem({ toast: t, narrow, tight, small, open, paused, hidden, rest, dismiss }: { toast: Toast; narrow: boolean; tight: boolean; small: boolean; open: boolean; paused: boolean; hidden: boolean; rest: Rest | null; dismiss: (id: number) => void }) {
  const onDismiss = useCallback(() => dismiss(t.id), [dismiss, t.id]);
  const left = useRef(lifetime(t));
  const [thanked, setThanked] = useState(false);
  // Before the clock's effect, whose cleanup has taken off the time the request itself was up.
  useEffect(() => {
    if (thanked) left.current = THANKS_MS;
  }, [thanked]);
  useEffect(() => {
    if (paused || left.current === null) return;
    const started = Date.now();
    const timer = window.setTimeout(onDismiss, left.current);
    return () => {
      window.clearTimeout(timer);
      if (left.current !== null) left.current -= Date.now() - started;
    };
  }, [paused, onDismiss, thanked]);
  const action = t.action && (t.action.valid?.() ?? true) ? t.action : null;
  // Two actions, or a long one beside a long text, would leave the text a narrow column; they go under it instead, as
  // any does over a narrow library.
  const stacked = !!t.secondary || (!!action && (narrow || action.label.length >= 12) && t.text.length + action.label.length > 40);
  // A clicked button that goes with its toast would leave the stack thinking it has the focus, and every clock stopped.
  const close = (button: HTMLButtonElement) => {
    if (document.activeElement === button) button.blur();
    onDismiss();
  };
  const choice = (c: { label: string; run: () => void }) => (
    <button
      type="button"
      className="shrink-0 rounded-md px-1.5 py-1 font-semibold text-accent transition-colors duration-[120ms] ease-out hover:bg-white/[.08]"
      onClick={(e) => {
        c.run();
        close(e.currentTarget);
      }}
    >
      {c.label}
    </button>
  );
  // A toast about an action that no longer applies, such as Undo after another change, goes.
  const expired = !!t.action && !action;
  useEffect(() => {
    if (expired) onDismiss();
  }, [expired, onDismiss]);
  const shell = t.thanks
    ? `relative h-16 w-full max-w-[336px]! rounded-[16px] ${tight ? "gap-2.5 px-2.5" : "gap-3 px-3"}`
    : `min-h-12 rounded-[14px] py-2 pr-2 pl-3.5 ${stacked ? "flex-wrap gap-x-2.5 gap-y-0" : "gap-2.5"}`;
  return (
    <div
      data-toast={t.id}
      data-exit="float"
      hidden={hidden}
      tabIndex={-1}
      role={t.kind === "error" ? "alert" : undefined}
      // Only the keyboard (F8, Esc) focuses a toast, so it always shows the focus outline; a click on its text does not focus it.
      onMouseDown={(e) => !(e.target as Element).closest("button") && e.preventDefault()}
      className={`overlay toast-in pointer-events-auto flex max-w-full shrink-0 items-center text-[13px] font-medium text-fg focus:outline-2 focus:outline-offset-1 focus:outline-accent ${shell} ${t.kind === "error" || t.kind === "warning" ? EDGE[t.kind] : ""}`}
    >
      {t.thanks ? (
        <Request toast={t} tight={tight} thanked={thanked} onThank={() => setThanked(true)} close={close} />
      ) : (
        <>
          {t.kind === "error" ? (
            <AlertCircle size={18} className="shrink-0 text-danger" />
          ) : t.kind === "warning" ? (
            <AlertTriangle size={18} className="shrink-0 text-warn" />
          ) : t.kind === "success" ? (
            <CheckCircle2 size={18} className="shrink-0 text-ok" />
          ) : (
            <Info size={18} className="shrink-0 text-muted" />
          )}
          <span className={`min-w-0 flex-1 break-words ${small && !open ? "line-clamp-6" : ""}`} title={small && t.text.length > 60 ? t.text : undefined}>
            {t.text}
            {t.detail && <span className="mt-0.5 block text-[12px] leading-4 font-normal text-muted">{t.detail}</span>}
          </span>
          {action && !stacked && choice(action)}
          {/* After the text, so Tab reaches the actions before Dismiss, which `order` keeps on the first line. */}
          {action && stacked && (
            <div className="order-2 mt-1 flex basis-full flex-wrap justify-end gap-1">
              {t.secondary && choice(t.secondary)}
              {choice(action)}
            </div>
          )}
          {rest && (
            <button
              type="button"
              aria-expanded={rest.open}
              aria-label={rest.open ? "Show only the newest notification" : `Show ${rest.count} more ${rest.count === 1 ? "notification" : "notifications"}`}
              title={rest.open ? "Show only the newest" : `Show ${rest.count} more`}
              className="tabular order-1 flex h-[26px] min-w-[26px] shrink-0 items-center justify-center rounded-full bg-white/[.1] px-1.5 text-[12px] font-semibold text-fg transition-colors duration-[120ms] ease-out hover:bg-white/[.16]"
              onClick={rest.toggle}
            >
              {rest.open ? <ChevronDown size={14} /> : `+${rest.count}`}
            </button>
          )}
          <button
            type="button"
            aria-label="Dismiss"
            title="Dismiss (Esc)"
            className="order-1 flex h-[26px] w-[26px] shrink-0 items-center justify-center rounded-full text-muted transition-colors duration-[120ms] ease-out hover:bg-white/[.08] hover:text-fg"
            onClick={(e) => close(e.currentTarget)}
          >
            <X size={14} />
          </button>
        </>
      )}
    </div>
  );
}

/**
 * Bottom-left above the timeline, over the library beside the rail and no wider than it, so they never
 * cover the video frame or the transport. While the AI panel is docked and the library folds into its rail, they sit
 * over the timeline beside its track headers instead; docked on the left, they move right with the editor. On the
 * home screen they sit at the grid's left edge. As many of the newest show whole as fit half of the height
 * there and the older ones scroll, so they never reach the controls above it. What scrolls under them (`toast-room` in
 * index.css) gets their height at its end, so its controls come out from under them.
 * A `small` window has nothing to spare under them, so they lie over nothing: only the newest shows, the others wait
 * behind its count, and what is there gives up their room (index.css). With the library folded they sit `top`, over the
 * preview's column.
 * The stack is a polite live region; errors are alerts. F8 moves focus to the newest toast, Esc there dismisses it.
 */
export function Toasts({
  bottom,
  left,
  height,
  room = WIDTH,
  small,
  makesRoom,
  top,
}: {
  small: boolean;
  /** Whether what they lie over gives up their room in a small window. */
  makesRoom: boolean;
  /** From the window's top edge, instead of `bottom`. */
  top?: number;
  bottom: number;
  /** From the window's left edge: the editor's library, or the home screen's grid. */
  left: number;
  /** Of the place they sit over: the library, the timeline under a folded library, or the home screen. */
  height: number;
  /** The library's width inside its margins. */
  room?: number;
}) {
  const width = Math.min(top === undefined ? WIDTH : WIDE, room);
  const toasts = useEditor((s) => s.toasts);
  const lift = useEditor((s) => (s.view === "home" || top !== undefined ? 0 : s.toastLift));
  const dismiss = useEditor((s) => s.dismissToast);
  // An action checks what it depends on each render, so it goes once it no longer applies: Undo once the history moved on,
  // Restart now once work started, Update once the update downloads.
  useEditor((s) => s.toasts.map((t) => t.action?.valid?.() ?? true).join());
  useUpdates((s) => s.install?.stage);
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [opened, setOpened] = useState(false);
  const collapsed = small && !opened;
  if (opened && toasts.length < 2) setOpened(false);
  const stack = useRef<HTMLDivElement>(null);
  /** Where focus was before F8, so it goes back there once the toasts are done with. */
  const back = useRef<HTMLElement | null>(null);
  /** Each toast's top in the window after the last change of the stack. */
  const tops = useRef(new Map<string, number>());
  const newest = useRef(0);
  const atEnd = useRef(true);

  // A toast that goes fades out where it was (exit.ts, from `data-exit-rect`), and the others slide to their new places
  // instead of jumping there; a moved or resized stack moves them at once.
  const ids = toasts.map((t) => t.id).join();
  const stays = toasts.some((t) => lifetime(t) === null);
  const overPreview = top !== undefined;
  // Opened over the preview, the older ones cover it for a moment rather than make the video small.
  const newestOnly = small && (collapsed || overPreview);
  const isAtEnd = (host: HTMLElement) => host.scrollTop + host.clientHeight >= host.scrollHeight - 1;
  /** Shows as many whole toasts as fit half of the place, and a new one, unless the person is at the stack. */
  const fit = (small: boolean, stays: boolean, newestOnly: boolean, overPreview: boolean, makesRoom: boolean) => {
    const host = stack.current!;
    const items = [...host.querySelectorAll<HTMLElement>("[data-toast]:not([hidden])")];
    const scrolledTo = host.scrollTop;
    const half = parseFloat(host.style.getPropertyValue("--half"));
    host.style.maxHeight = `${half}px`;
    host.toggleAttribute("data-over", host.scrollHeight > half);
    const heightFrom = (el: HTMLElement) => host.scrollHeight - el.offsetTop;
    const oldestWhole = items.find((el) => heightFrom(el) <= half) ?? items.at(-1);
    if (oldestWhole) host.style.maxHeight = `${heightFrom(oldestWhole)}px`;
    const last = Number(items.at(-1)?.dataset.toast ?? 0);
    const personIsHere = host.matches(":hover, :focus-within");
    const toEnd = last > newest.current ? !personIsHere : atEnd.current;
    host.scrollTop = toEnd ? host.scrollHeight : scrolledTo;
    items.find((el) => el.contains(document.activeElement))?.scrollIntoView({ block: "nearest" });
    newest.current = Math.max(last, newest.current);
    atEnd.current = isAtEnd(host);
    const root = document.documentElement;
    if (items.length === 0) delete root.dataset.toasts;
    else root.dataset.toasts = makesRoom ? "library" : overPreview && stays ? "preview" : "";
    root.style.setProperty("--toasts", `${newestOnly ? (items.at(-1)?.offsetHeight ?? 0) : host.offsetHeight}px`);
    // The room they took may have pushed the control the person is on out of view.
    const at = document.activeElement;
    if (small && items.length > 0 && at?.closest(".toast-room")) at.scrollIntoView({ block: "nearest" });
  };
  /** Where each toast sits in the window, leaving out the motion it may be in. */
  const place = (slide: boolean) => {
    const host = stack.current!;
    const box = host.getBoundingClientRect();
    const placed = new Map<string, number>();
    for (const el of host.querySelectorAll<HTMLElement>("[data-toast]:not([hidden])")) {
      const top = box.top + el.offsetTop - host.scrollTop;
      const inView = top + el.offsetHeight > box.top && top < box.bottom;
      if (inView) el.dataset.exit = "float";
      else delete el.dataset.exit;
      el.dataset.exitRect = `${box.left + el.offsetLeft} ${top} ${el.offsetWidth}`;
      const was = tops.current.get(el.dataset.toast!);
      // A script animation, which the reduced-motion rule in index.css does not reach.
      if (slide && was !== undefined && was !== top && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
        el.getAnimations().forEach((a) => a instanceof CSSAnimation || a.cancel());
        el.animate([{ transform: `translateY(${was - top}px)` }, { transform: "none" }], { duration: 200, easing: "cubic-bezier(0.32, 0.72, 0, 1)" });
      }
      placed.set(el.dataset.toast!, top);
    }
    tops.current = placed;
  };
  useLayoutEffect(() => {
    fit(small, stays, newestOnly, overPreview, makesRoom);
    place(true);
  }, [ids, small, stays, newestOnly, overPreview, makesRoom]);
  useLayoutEffect(() => {
    fit(small, stays, newestOnly, overPreview, makesRoom);
    place(false);
  }, [bottom, top, left, lift, width, height, collapsed, small, stays, newestOnly, overPreview, makesRoom]);
  const toggle = () => {
    atEnd.current = true;
    setOpened(!opened);
  };
  // Opened, the older ones cover what is under them only until the person goes back to it.
  useEffect(() => {
    if (!opened) return;
    const close = (e: PointerEvent) => !stack.current?.contains(e.target as Node) && setOpened(false);
    window.addEventListener("pointerdown", close, true);
    return () => window.removeEventListener("pointerdown", close, true);
  }, [opened]);

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "F8") return;
      const newest = [...(stack.current?.querySelectorAll<HTMLElement>("[data-toast]") ?? [])].pop();
      if (!newest) return;
      e.preventDefault();
      if (!stack.current?.contains(document.activeElement)) back.current = document.activeElement as HTMLElement | null;
      newest.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Esc dismisses the focused toast; focus moves to the next one, or back to where it came from.
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "Escape") return;
    const item = (e.target as HTMLElement).closest<HTMLElement>("[data-toast]");
    const t = item && toasts[[...(stack.current?.querySelectorAll("[data-toast]") ?? [])].indexOf(item)];
    if (!t) return;
    e.stopPropagation();
    const rest = [...(stack.current?.querySelectorAll<HTMLElement>("[data-toast]") ?? [])].filter((el) => el !== item);
    // The next one may show only once this one is gone.
    flushSync(() => dismiss(t.id));
    const next = rest.pop() ?? back.current;
    next?.focus();
  };

  return (
    <div
      ref={stack}
      role="region"
      aria-label="Notifications"
      aria-live="polite"
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onFocus={() => setFocused(true)}
      onBlur={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setFocused(false)}
      onKeyDown={onKeyDown}
      className="scroll-shown pointer-events-none fixed z-[90] flex flex-col items-start gap-2 data-over:pointer-events-auto data-over:overflow-y-auto"
      onScroll={(e) => {
        atEnd.current = isAtEnd(e.currentTarget);
        place(false);
      }}
      style={{ bottom: top === undefined ? bottom + lift : undefined, top, left, width, "--half": `${opened ? height - lift - 48 : (height - lift) / 2}px` } as CSSProperties}
    >
      {toasts.map((t, i) => {
        const last = i === toasts.length - 1;
        const rest = small && last && i > 0 ? { count: i, open: opened, toggle } : null;
        return <ToastItem key={t.id} toast={t} narrow={width < WIDTH} tight={width < TIGHT} small={small} open={opened} paused={hovered || focused || (collapsed && !last)} hidden={collapsed && !last} rest={rest} dismiss={dismiss} />;
      })}
    </div>
  );
}
