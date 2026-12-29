import { useMemo, useRef, useState, type CSSProperties } from "react";
import { actionLabel, useKeyCapture } from "../../lib/keyCapture";
import { PRESETS, choosePreset, clearKey, keysOf, resetKey, systemKey, useKeys, type ActionId, type Saved } from "../../lib/keys";
import { MAC, WINDOWS } from "../../lib/system";
import { Big, Caps, Question, chosenRow, marks, spoken } from "./parts";
import type { StepProps } from "./Welcome";

type Key = { key: string; w: number; name?: string; mod?: "Ctrl" | "Alt" | "Shift" };
const K = 64;
const letters = (all: string): Key[] => [...all].map((key) => ({ key, w: K }));
const named = (mac: string, other: string) => (MAC ? mac : other);
const ROWS: Key[][] = [
  [...letters("`1234567890-="), { key: "Backspace", w: 134, name: named("delete", "Backspace") }],
  [{ key: "Tab", w: 99, name: named("tab", "Tab") }, ...letters("QWERTYUIOP[]"), { key: "\\", w: 99 }],
  [{ key: "Caps", w: 116.5, name: named("caps", "Caps") }, ...letters("ASDFGHJKL;'"), { key: "Enter", w: 151.5, name: named("return", "Enter") }],
  [{ key: "ShiftLeft", w: 151.5, name: named("shift", "Shift"), mod: "Shift" }, ...letters("ZXCVBNM,./"), { key: "ShiftRight", w: 186.5, name: named("shift", "Shift") }],
  [
    ...(MAC
      ? [{ key: "Fn", w: K, name: "fn" }, { key: "Control", w: K, name: "⌃" }, { key: "AltLeft", w: K, name: "⌥", mod: "Alt" as const }, { key: "CtrlLeft", w: 81.5, name: "⌘", mod: "Ctrl" as const }, { key: "Space", w: 396.5, name: "space" }, { key: "CtrlRight", w: 81.5, name: "⌘" }, { key: "AltRight", w: K, name: "⌥" }]
      : [{ key: "CtrlLeft", w: 81.5, name: "Ctrl", mod: "Ctrl" as const }, { key: "Super", w: K, name: WINDOWS ? "Win" : "Super" }, { key: "AltLeft", w: K, name: "Alt", mod: "Alt" as const }, { key: "Space", w: 466.5, name: "Space" }, { key: "AltRight", w: K, name: "Alt" }, { key: "CtrlRight", w: 81.5, name: "Ctrl" }]),
    { key: "←", w: K },
    { key: "↑↓", w: 46.5, name: "↑↓" },
    { key: "→", w: K },
  ],
];

/** What fits on a key cap. Of the actions on one key the first in this order is the one it says. */
const SHORT: [ActionId, string][] = [
  ["split", "Split"],
  ["deleteLeft", "Trim left"],
  ["deleteRight", "Trim right"],
  ["delete", "Delete clip"],
  ["undo", "Undo"],
  ["cut", "Cut clip"],
  ["copy", "Copy"],
  ["paste", "Paste"],
  ["duplicate", "Duplicate"],
  ["export", "Export"],
  ["import", "Import"],
  ["aiPanel", "AI panel"],
  ["projects", "Projects"],
  ["playPause", "Play or pause"],
  ["mute", "Mute"],
  ["playForward", "Play"],
  ["playBackward", "Reverse"],
  ["stop", "Stop"],
  ["framePrev", "Frame"],
  ["frameNext", "Frame"],
  ["addTransition", "Transition"],
  ["freeze", "Freeze"],
  ["crop", "Crop"],
  ["fullScreen", "Full view"],
  ["loop", "Loop"],
  ["zoomIn", "Zoom in"],
  ["zoomOut", "Zoom out"],
  ["slower", "Slower"],
  ["faster", "Faster"],
  ["cutPrev", "Last cut"],
  ["cutNext", "Next cut"],
  ["pasteAttributes", "Paste look"],
  ["redo", "Redo"],
];
const shortOf = (id: ActionId) => SHORT.find(([a]) => a === id)?.[1] ?? actionLabel(id);
/** The key a symbol typed with Shift sits on. */
const UNDER: Record<string, string> = { "<": ",", ">": ".", "+": "=", Delete: "Backspace" };

type Lit = { id: ActionId; chord: string };
/** The keys that do something in `s`, by the key they sit on. */
function litKeys(s: Saved): Map<string, Lit> {
  const lit = new Map<string, Lit>();
  for (const [id] of SHORT)
    for (const chord of keysOf(id, s)) {
      const { key } = marks(chord);
      const at = UNDER[key] ?? key;
      if (!lit.has(at)) lit.set(at, { id, chord });
    }
  return lit;
}

const centres = new Map(
  ROWS.flatMap((row, y) => {
    let x = 0;
    return row.map((k): [string, { x: number; y: number }] => {
      const at = x + k.w / 2;
      x += k.w + 6;
      return [k.key, { x: at / 70, y }];
    });
  }),
);
const WAVE_MS = 46;
/** When the dark keyboard has come in and the wave starts. */
const BOARD_STANDS_MS = 330;

/** The keyboard with every key that does something in the chosen set; a click on one waits for new keys, as in Settings › Keyboard. */
export function KeysStep({ l, next, back, delay }: StepProps) {
  const s = useKeys();
  const { recording, pending, note, wait, record, released, stop, clear, take } = useKeyCapture();
  const [shown, setShown] = useState<ActionId>("split");
  const [before, setBefore] = useState<Saved | null>(null);
  const board = useRef<HTMLDivElement>(null);
  const lit = useMemo(() => litKeys(s), [s]);
  const preset = PRESETS[s.preset].name;
  const own = s.preset === "nuzky";
  const changed = Object.keys(s.changed).length > 0;

  const gap = l.compact ? 4 : 6;
  const [from] = useState(delay + BOARD_STANDS_MS);
  const undo = changed ? null : before;

  const chord = pending?.chord ?? keysOf(shown, s)[0];
  const pressed = chord ? marks(chord).key : null;
  const at = pressed && (UNDER[pressed] ?? pressed);
  const mods = chord ? chord.split(/\+(?!$)/).slice(0, -1) : [];
  const start = centres.get([...lit].find(([, v]) => v.id === "split")?.[0] ?? "B") ?? { x: 7, y: 3 };
  const others = keysOf(shown, s).slice(1).map(spoken);
  const focusKey = () => board.current?.querySelector<HTMLElement>("[data-shown]")?.focus();

  return (
    <>
      <Question title={own ? "Your keys are ready." : `Your ${preset} keys are ready.`} compact={l.compact}>
        The light keys edit. Click one to change it.
      </Question>
      <div ref={board} role="group" aria-label="Keyboard" className="flex flex-col" style={{ gap, "--wave-from": `${from}ms` } as CSSProperties}>
        {ROWS.map((row, y) => {
          const rowWidth = row.reduce((sum, k) => sum + k.w, 0);
          return (
            <div key={y} data-in className="flex" style={{ gap }}>
              {row.map((k) => {
                const here = lit.get(k.key);
                const active = k.key === at || (!!k.mod && mods.includes(k.mod));
                const on = !!here || active;
                const centre = centres.get(k.key)!;
                const away = Math.hypot(centre.x - start.x, (centre.y - start.y) * 0.9);
                const face = (
                  <>
                    <span aria-hidden className={`wel-dark absolute inset-0 ${l.compact ? "rounded-[10px]" : "rounded-[11px]"}`} />
                    {on && <span aria-hidden className={`wel-key absolute inset-0 ${active ? "wel-key-blue" : ""} ${l.compact ? "rounded-[10px]" : "rounded-[11px]"}`} />}
                    <span className={`relative flex w-full items-center justify-between leading-none font-semibold ${k.name && k.name.length > 1 ? "text-[12px]" : "text-[16px]"} ${active ? "text-white" : on ? "text-[#101114]" : "text-subtle"}`}>
                      {k.name ?? k.key}
                      {here && <span className={`font-medium ${l.compact && here.chord.split(/\+(?!$)/).length > 2 ? "text-[10px]" : "text-[12px]"} ${active ? "text-white" : "text-[#5c5f66]"}`}>{marks(here.chord).mods.map((m) => (m === "Shift" ? "⇧" : m)).join("")}</span>}
                    </span>
                    {here && <span className={`relative -mr-1.5 overflow-hidden leading-[14px] font-semibold whitespace-nowrap ${l.compact ? "text-[10.5px] tracking-[-.4px]" : "text-[11px] tracking-[-.2px]"} ${active ? "text-white" : "text-[#33363d]"}`}>{shortOf(here.id)}</span>}
                  </>
                );
                const look = `relative flex shrink-0 flex-col justify-between text-left ${l.compact ? "h-12 rounded-[10px] p-1.5" : "h-[60px] rounded-[11px] px-[7px] py-2"}`;
                const style = { width: `calc((100% - ${(row.length - 1) * gap}px) * ${k.w / rowWidth})`, "--wave": `${Math.round(away * WAVE_MS)}ms` } as CSSProperties;
                return here ? (
                  <button
                    key={k.key}
                    type="button"
                    data-key={k.key}
                    data-lit
                    data-shown={here.id === shown || undefined}
                    aria-label={recording === here.id ? `${actionLabel(here.id)}: press the new keys, Esc cancels` : `${actionLabel(here.id)}: ${systemKey(here.chord)}. Change`}
                    onClick={(e) => {
                      e.currentTarget.focus();
                      setShown(here.id);
                      wait(recording === here.id ? null : here.id);
                    }}
                    onKeyDown={(e) => recording === here.id && record(here.id, e)}
                    onKeyUp={released}
                    onBlur={() => recording === here.id && stop()}
                    className={`wel-press ${look}`}
                    style={style}
                  >
                    {face}
                  </button>
                ) : (
                  <span key={k.key} aria-hidden data-key={k.key} className={look} style={style}>
                    {face}
                  </span>
                );
              })}
            </div>
          );
        })}
      </div>
      <div
        data-in
        data-shortcut
        onKeyDown={(e) => {
          if (e.key !== "Escape" || !pending) return;
          e.preventDefault();
          e.stopPropagation();
          clear();
          focusKey();
        }}
        role={pending || note ? "alert" : "status"}
        className={`flex items-center gap-[18px] rounded-[12px] px-4 ${l.compact ? "py-2.5" : "py-3.5"} ${recording || pending ? chosenRow : "bg-white/[.05]"}`}
      >
        <Caps chord={chord} />
        <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
          <span className="truncate text-[15px] leading-[18px] font-semibold text-fg">
            {pending ? `${spoken(pending.chord)} is the key of ${shortOf(pending.from)}. Use it for ${shortOf(pending.id)} instead?` : actionLabel(shown)}
          </span>
          <span className={`text-[13px] leading-4 ${note ? "text-warn" : "text-muted"}`}>
            {pending
              ? keysOf(pending.from, s).length === 1
                ? `${shortOf(pending.from)} would have no key.`
                : `${shortOf(pending.from)} keeps ${keysOf(pending.from, s).filter((c) => c !== pending.chord).map(spoken).join(" and ")}.`
              : note
                ? note.text
                : `${recording ? "Press the keys you want instead." : chord ? "Click the key to change it." : "It has no key now."}${others.length ? ` ${others.join(" and ")} ${others.length === 1 ? "works" : "work"} too.` : ""}`}
          </span>
        </div>
        {pending ? (
          <span className="flex shrink-0 gap-2.5">
            <Big
              small
              onClick={() => {
                clear();
                focusKey();
              }}
            >
              Keep {shortOf(pending.from)}
            </Big>
            <Big
              small
              variant="primary"
              autoFocus
              onClick={() => {
                take();
                focusKey();
              }}
            >
              Use for {shortOf(pending.id)}
            </Big>
          </span>
        ) : recording || !chord ? (
          <Big
            small
            onPointerDown={(e) => e.preventDefault()}
            onClick={() => {
              if (chord) clearKey(shown);
              else resetKey(shown);
              stop();
            }}
          >
            {chord ? "Clear" : "Put it back"}
          </Big>
        ) : null}
      </div>
      <div data-in className="flex items-center gap-2.5">
        <Big variant="primary" data-continue onClick={next}>
          Continue
        </Big>
        <Big onClick={back}>Back</Big>
        <span className="flex-1" />
        <Big
          variant="ghost"
          disabled={!changed && !undo}
          disabledReason="Every key is as in the set you chose"
          onClick={() => {
            clear();
            if (undo) useKeys.setState(undo, true);
            else choosePreset(s.preset);
            setBefore(undo ? null : s);
          }}
        >
          {undo ? "Undo the reset" : `Reset to ${preset}`}
        </Big>
      </div>
    </>
  );
}
