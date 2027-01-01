import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { AlertTriangle, Check, ChevronDown, Loader2 } from "lucide-react";
import { api } from "../lib/api";
import { fontCss, useFontFamilies } from "../lib/fonts";
import { DEFAULT_FONT, WEIGHT_NAMES } from "../lib/textStyle";
import { metaText, useOwnShown, useTeamEntries, useTeamFaces, useVideoTeam } from "../lib/teamItems";
import { TeamMark } from "./team/TeamMark";
import { useLockReason } from "./ui";

const MENU_W = 260;
const MENU_H = 360;

/**
 * Font chooser: a button naming the family and the weight, drawn in them, opening a searchable list of the family's
 * weights and then the families. Fonts that ship with Nuzky come first and preview in their face; installed ones follow.
 * `weights` are the ones the text can take, null while they load; `mixed` and `mixedWeight` show "—" for a selection
 * whose texts differ.
 */
export function FontPicker({
  value,
  weight,
  weights,
  mixed = false,
  mixedWeight = false,
  onChange,
  onWeight,
}: {
  value: string | null | undefined;
  weight: number;
  weights: number[] | null;
  mixed?: boolean;
  mixedWeight?: boolean;
  onChange: (family: string) => void;
  onWeight: (weight: number) => void;
}) {
  const lock = useLockReason();
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const { fonts } = useFontFamilies();
  const current = value || DEFAULT_FONT;
  const team = useVideoTeam();
  useTeamFaces(team, useTeamEntries(team, "font"), current);
  const missing = !mixed && !!fonts && !fonts.bundled.includes(current) && !fonts.system.includes(current);
  const shown = weights?.length ? weights.reduce((a, b) => (Math.abs(b - weight) <= Math.abs(a - weight) ? b : a)) : weight;
  const name = mixed ? "—" : mixedWeight ? `${current} —` : `${current} ${WEIGHT_NAMES[shown] ?? shown}`;
  const close = () => {
    setOpen(false);
    trigger.current?.focus();
  };
  return (
    <>
      <button
        ref={trigger}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`Font: ${mixed ? "mixed" : name}`}
        title={lock ?? (missing ? `${current} is not installed on this computer, so ${DEFAULT_FONT} is used` : mixed ? undefined : name)}
        aria-disabled={!!lock || undefined}
        onClick={lock ? undefined : () => setOpen(!open)}
        className={`flex h-7 min-w-0 flex-1 items-center gap-1.5 rounded-lg bg-white/[.05] pr-2 pl-2.5 text-left text-fg transition-colors duration-[120ms] ease-out aria-disabled:cursor-not-allowed aria-disabled:opacity-40 ${
          lock ? "" : "hover:bg-white/[.08]"
        }`}
      >
        <span className="min-w-0 flex-1 truncate text-[13px] leading-5" style={{ fontFamily: mixed ? undefined : fontCss(current), fontWeight: mixed || mixedWeight ? undefined : shown }}>
          {name}
        </span>
        {missing && <AlertTriangle size={14} className="shrink-0 text-warn" aria-label="Not installed" />}
        <ChevronDown size={14} className="shrink-0 text-muted" />
      </button>
      {open && trigger.current && (
        <FontMenu
          anchor={trigger.current}
          value={mixed ? null : current}
          weight={mixed || mixedWeight ? null : shown}
          weights={weights ?? []}
          onPick={(pick) => {
            close();
            if (pick.weight !== undefined) {
              if (mixedWeight || pick.weight !== shown) onWeight(pick.weight);
            } else if (mixed || pick.family !== current) onChange(pick.family);
          }}
          onClose={close}
        />
      )}
    </>
  );
}

type Group = "team" | "own" | "bundled" | "system";
type Item = { family: string; bundled: boolean; group?: Group; weight?: number };

function FontMenu({
  anchor,
  value,
  weight,
  weights,
  onPick,
  onClose,
}: {
  anchor: HTMLElement;
  value: string | null;
  weight: number | null;
  weights: number[];
  onPick: (item: Item) => void;
  onClose: () => void;
}) {
  const { fonts, error } = useFontFamilies();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const [pos, setPos] = useState<CSSProperties>({ visibility: "hidden" });
  const ref = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const id = useId();
  const family = value ?? DEFAULT_FONT;
  const single = weights.length === 1 ? `${family} has only one weight` : undefined;

  // In a video for a team: its fonts first, then the person's own folded to their count, then the built-in ones; the
  // system's say that others may not have them.
  const team = useVideoTeam();
  const shared = useTeamEntries(team, "font");
  useTeamFaces(team, shared);
  const [ownShown, toggleOwn] = useOwnShown("fonts");
  const forTeam = !!team;
  const [installed, setInstalled] = useState<string[]>([]);
  useEffect(() => {
    if (forTeam) void api.teamFontChoices().then((list) => setInstalled(list.map((f) => f.family)), () => {});
  }, [forTeam]);
  const hereFamilies = new Set(shared.filter(({ file }) => file === "here").map((entry) => metaText(entry, "family")));
  const sharedKey = [...new Set(shared.map((entry) => metaText(entry, "family")))].filter(Boolean).sort().join("\n");

  const { items, ownCount } = useMemo<{ items: Item[]; ownCount: number }>(() => {
    const q = query.trim().toLowerCase();
    const match = (f: string) => f.toLowerCase().includes(q);
    const own = weights.filter((w) => match(WEIGHT_NAMES[w] ?? String(w))).map((w) => ({ family, bundled: true, weight: w }));
    if (!fonts) return { items: own, ownCount: 0 };
    const ofTeam = sharedKey ? sharedKey.split("\n") : [];
    const mine = forTeam ? installed.filter((f) => !ofTeam.includes(f)) : [];
    const group = (list: string[], group: Group, bundled: boolean) => list.filter(match).map((f) => ({ family: f, bundled, group }));
    // A team's font is for its own videos.
    const rest = (f: string) => !ofTeam.includes(f) && !mine.includes(f) && (f === family || !fonts.teams.includes(f));
    return {
      items: [...own, ...group(ofTeam, "team", true), ...(ownShown || q ? group(mine, "own", false) : []), ...group(fonts.bundled.filter(rest), "bundled", true), ...group(fonts.system.filter(rest), "system", false)],
      ownCount: mine.length,
    };
  }, [fonts, query, weights, family, forTeam, sharedKey, installed, ownShown]);
  const shades = items.filter((i) => i.weight !== undefined);
  const first = (group: Group) => items.findIndex((i) => i.group === group);
  const heads: Record<number, ReactNode> = {};
  const head = (group: Group, node: ReactNode) => {
    const at = first(group);
    if (at >= 0) heads[at] = node;
  };

  useEffect(() => {
    const i = query ? 0 : items.findIndex((it) => (it.weight !== undefined ? it.weight === weight : it.family === value));
    setActive(Math.max(0, i));
  }, [items, query, value, weight]);

  // The list follows the keyboard and the search, not the pointer, which is already over the row it lights.
  const follow = useRef(true);
  useEffect(() => {
    if (follow.current) list.current?.querySelector(`[data-i="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active, items]);

  // Below the button when there is room, otherwise above; always inside the window.
  useLayoutEffect(() => {
    const r = anchor.getBoundingClientRect();
    const width = Math.max(r.width, MENU_W);
    const left = Math.max(8, Math.min(r.left, window.innerWidth - width - 8));
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    if (below >= 240 || below >= above) setPos({ left, width, top: r.bottom + 4, maxHeight: Math.min(MENU_H, below) });
    else setPos({ left, width, bottom: window.innerHeight - r.top + 4, maxHeight: Math.min(MENU_H, above) });
  }, [anchor]);

  // After positioning: a hidden field cannot take focus.
  useEffect(() => {
    if (pos.visibility !== "hidden") search.current?.focus();
  }, [pos]);

  useEffect(() => {
    const outside = (e: Event) => !ref.current?.contains(e.target as Node) && !anchor.contains(e.target as Node) && onClose();
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", onClose);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("blur", onClose);
    };
  }, [anchor, onClose]);

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    follow.current = true;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (items.length > 0) setActive((a) => (a + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (items[active] && pickable(items[active])) onPick(items[active]);
    } else if (e.key === "Escape") {
      // Esc closes the list only; it must not also clear the clip selection.
      e.preventDefault();
      e.stopPropagation();
      onClose();
    } else if (e.key === "Tab") onClose();
  };

  const pickable = (it: Item) => it.group !== "team" || hereFamilies.has(it.family);
  const optionId = (i: number) => `${id}-${i}`;
  const chosen = (it: Item) => (it.weight !== undefined ? it.weight === weight : it.family === value);
  const option = (it: Item, i: number) => (
    <div
      key={it.weight !== undefined ? `w:${it.weight}` : `${it.group}:${it.family}`}
      id={optionId(i)}
      data-i={i}
      data-weight={it.weight}
      role="option"
      aria-selected={chosen(it)}
      aria-disabled={!pickable(it) || undefined}
      title={it.weight !== undefined ? single : !pickable(it) ? "It comes once it is downloaded" : team && it.group === "system" ? "It came with this computer, so your colleagues may not have it" : undefined}
      onPointerDown={(e) => e.preventDefault()}
      onPointerMove={() => {
        follow.current = false;
        if (active !== i) setActive(i);
      }}
      onClick={() => pickable(it) && onPick(it)}
      className={`flex ${it.weight !== undefined || it.bundled ? "h-8" : "h-7"} cursor-pointer items-center gap-2 rounded-md px-2 ${i === active ? "bg-white/[.08]" : ""}`}
    >
      <span
        className={`min-w-0 flex-1 truncate ${it.weight !== undefined ? "text-[13px]" : it.bundled ? "text-[15px]" : "text-[13px]"} ${chosen(it) ? "text-fg" : "text-fg/90"}`}
        style={it.weight !== undefined ? { fontFamily: fontCss(family), fontWeight: it.weight } : it.bundled ? { fontFamily: fontCss(it.family) } : undefined}
      >
        {it.weight !== undefined ? (WEIGHT_NAMES[it.weight] ?? it.weight) : it.family}
      </span>
      {!pickable(it) && <Loader2 size={13} className="shrink-0 animate-spin text-muted" aria-label="Downloading" />}
      {team && it.group === "system" && (chosen(it) || i === active) && (
        <span className="flex shrink-0 items-center gap-1 text-[11px] text-muted">
          Others may not have it <AlertTriangle size={13} className="text-warn" />
        </span>
      )}
      {chosen(it) && <Check size={14} className="shrink-0 text-accent" />}
    </div>
  );
  const heading = (text: string) => (
    <div className="px-2 pb-1 pt-2 text-[11px] font-semibold text-muted" role="presentation">
      {text}
    </div>
  );

  if (team) head("team", <div className="flex items-center gap-1.5 px-2 pb-1 pt-2 text-[11px] font-semibold text-muted" role="presentation"><TeamMark name={team.team.name} className="size-4 rounded-[4px] text-[10px]" /> {team.team.name}</div>);
  const ownHead = team && ownCount > 0 && !query && (
    <div className="flex items-center justify-between px-2 pb-1 pt-2 text-[11px] font-semibold text-muted" role="presentation">
      <span>
        Your fonts <span className="tabular font-normal">{ownCount}</span>
      </span>
      {/* The keyboard stays in the search field; there, typing finds them folded or not. */}
      <button type="button" tabIndex={-1} aria-expanded={ownShown} onPointerDown={(e) => e.preventDefault()} onClick={toggleOwn} className="font-medium text-accent hover:underline">
        {ownShown ? "Hide" : "Show"}
      </button>
    </div>
  );
  if (query) head("own", heading("Your fonts"));
  head("bundled", heading("Built in"));
  head("system", heading("On this computer"));
  const ownAt = first("own") >= 0 ? first("own") : first("bundled");
  return (
    <div ref={ref} className="overlay fixed z-[110] flex flex-col overflow-hidden rounded-xl" style={pos}>
      <div className="shrink-0 border-b border-white/[.08] p-1">
        <input
          ref={search}
          type="text"
          role="combobox"
          aria-expanded
          aria-controls={`${id}-list`}
          aria-activedescendant={items[active] ? optionId(active) : undefined}
          aria-label="Search fonts and weights"
          placeholder="Search fonts"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
          className="h-8 w-full rounded-lg border border-white/[.08] bg-white/[.055] px-2.5 text-[13px] text-fg outline-offset-0 placeholder:text-muted focus:border-accent"
        />
      </div>
      <div ref={list} id={`${id}-list`} role="listbox" aria-label="Fonts" className="min-h-0 flex-1 overflow-y-auto p-1">
        {shades.length > 0 && (
          <div role="group" aria-label="Weight">
            {heading(value ? `Weight · ${family}` : "Weight")}
            <div className="grid grid-cols-2 gap-x-0.5">{shades.map((it) => option(it, items.indexOf(it)))}</div>
          </div>
        )}
        {!fonts && !error && <p className="px-2 py-2 text-[12px] text-muted">Loading fonts…</p>}
        {error && (
          <p className="flex gap-1.5 px-2 py-2 text-[12px] text-danger" role="alert">
            <AlertTriangle size={14} className="mt-px shrink-0" /> Could not list fonts: {error}
          </p>
        )}
        {fonts && items.length === 0 && <p className="px-2 py-2 text-[12px] text-muted">No font matches “{query.trim()}”</p>}
        {items.map((it, i) =>
          it.weight !== undefined ? null : (
            <div key={`${it.group}:${it.family}`}>
              {i === ownAt && ownHead}
              {heads[i]}
              {option(it, i)}
            </div>
          ),
        )}
      </div>
    </div>
  );
}
