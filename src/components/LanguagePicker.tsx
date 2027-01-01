import { Fragment, useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Check, ChevronDown } from "lucide-react";
import { useAnchored } from "../lib/anchored";
import { chosenLanguages } from "../lib/chosenLanguages";
import { useFontFamilies } from "../lib/fonts";
import { languageGroups } from "../lib/languages";
import { AUTO, isExperimental, languageName } from "../lib/transcript";

const LIST_W = 280;
const LIST_H = 420;

/** A field with the spoken language, which opens the searchable list of them. */
export function LanguagePicker({ value, label, disabled, title, onChange }: { value: string; label: string; disabled?: boolean; title?: string; onChange: (code: string) => void }) {
  const [open, setOpen] = useState(false);
  const field = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (disabled) setOpen(false);
  }, [disabled]);
  const close = () => {
    setOpen(false);
    field.current?.focus({ preventScroll: true });
  };
  return (
    <>
      <button
        ref={field}
        type="button"
        data-spoken-language={value}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`${label}: ${languageName(value)}${isExperimental(value) ? ", experimental" : ""}`}
        aria-disabled={disabled || undefined}
        title={title}
        onClick={disabled ? undefined : () => setOpen(!open)}
        onKeyDown={(e) => {
          if (disabled || open || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return;
          e.preventDefault();
          setOpen(true);
        }}
        className="flex h-8 w-full min-w-0 items-center gap-2 rounded-lg bg-white/[.09] pr-2.5 pl-2.5 text-left text-[13px] text-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/.06),inset_0_1px_0_rgb(255_255_255/.06)] transition-colors duration-[120ms] ease-out hover:bg-white/[.13] aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-white/[.09]"
      >
        <span className="min-w-0 flex-1 truncate">{languageName(value)}</span>
        {isExperimental(value) && <span className="shrink-0 text-[12px] text-muted">Experimental</span>}
        <ChevronDown size={14} aria-hidden className="shrink-0 text-muted" />
      </button>
      {open && field.current && (
        <LanguageList
          anchor={field.current}
          label={label}
          value={value}
          auto={languageName(AUTO)}
          onPick={(code) => {
            close();
            if (code !== value) onChange(code);
          }}
          onClose={close}
        />
      )}
    </>
  );
}

type Item = { code: string; name: string; native?: string; experimental?: boolean };

/**
 * The spoken languages with a search field at `anchor`: those chosen before and the computer's first, the experimental
 * ones last with what that means. `auto` names the choice to hear the language in each video, when there is one.
 */
export function LanguageList({
  anchor,
  label,
  value = null,
  auto,
  without,
  align,
  onPick,
  onClose,
}: {
  anchor: HTMLElement;
  label: string;
  value?: string | null;
  auto?: string;
  without?: string[];
  align?: "start" | "end";
  onPick: (code: string) => void;
  onClose: () => void;
}) {
  const { ref, search, pos } = useAnchored(anchor, { width: LIST_W, height: LIST_H, align, onClose });
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const [chosen] = useState(chosenLanguages);
  const list = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const id = useId();
  const undrawn = useFontFamilies().fonts?.undrawnLanguages;
  const left = [...(without ?? []), ...(undrawn ?? [])].join(" ");
  const groups = useMemo(() => languageGroups(chosen, navigator.languages, query, left.split(" ")), [chosen, query, left]);
  const hears = !!auto && auto.toLowerCase().includes(query.trim().toLowerCase());
  const items: Item[] = useMemo(() => [...(hears && auto ? [{ code: AUTO, name: auto }] : []), ...groups.flatMap((group) => group.languages)], [groups, hears, auto]);

  useEffect(() => setActive(query ? 0 : Math.max(0, items.findIndex((item) => item.code === value))), [items, query, value]);

  // The list follows the keyboard and the search, not the pointer, which is already over the row it lights.
  useEffect(() => {
    if (follow.current && pos.visibility !== "hidden") list.current?.querySelector(`[data-i="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active, items, pos]);

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    follow.current = true;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (items.length > 0) setActive((a) => (a + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (items[active]) onPick(items[active].code);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    } else if (e.key === "Tab") onClose();
  };

  const option = (item: Item, tagged: boolean) => {
    const i = items.indexOf(item);
    return (
      <div
        key={item.code}
        id={`${id}-${i}`}
        data-i={i}
        data-code={item.code}
        role="option"
        aria-selected={item.code === value}
        onPointerDown={(e) => e.preventDefault()}
        onPointerMove={() => {
          follow.current = false;
          if (active !== i) setActive(i);
        }}
        onClick={() => onPick(item.code)}
        className={`flex h-8 cursor-pointer items-center gap-2 rounded-md px-2 text-[13px] ${i === active ? "bg-white/[.08]" : ""}`}
      >
        <span className="shrink-0 text-fg">{item.name}</span>
        {item.native && item.native !== item.name && (
          <span lang={item.code} dir="auto" className="min-w-0 truncate text-[12px] text-muted">
            {item.native}
          </span>
        )}
        <span className="ml-auto flex shrink-0 items-center gap-2">
          {tagged && item.experimental && <span className="text-[11px] text-muted">Experimental</span>}
          {item.code === value && <Check size={14} className="text-accent" />}
        </span>
      </div>
    );
  };

  return (
    <div ref={ref} data-menu className="overlay overlay-solid menu-in fixed z-[110] flex flex-col overflow-hidden rounded-xl" style={pos}>
      <div className="shrink-0 border-b border-white/[.08] p-1">
        <input
          ref={search}
          type="text"
          role="combobox"
          aria-expanded
          aria-controls={`${id}-list`}
          aria-activedescendant={items[active] ? `${id}-${active}` : undefined}
          aria-label="Search languages"
          placeholder="Search languages"
          value={query}
          onChange={(e) => {
            follow.current = true;
            setQuery(e.target.value);
          }}
          onKeyDown={onKeyDown}
          className="h-8 w-full rounded-lg border border-white/[.08] bg-white/[.055] px-2.5 text-[13px] text-fg outline-offset-0 placeholder:text-muted focus:border-accent"
        />
      </div>
      <div ref={list} id={`${id}-list`} role="listbox" aria-label={label} className="min-h-0 flex-1 overflow-y-auto p-1">
        {hears && option(items[0], false)}
        {groups.map((group) => (
          <Fragment key={group.title}>
            <div className="px-2 pt-2 pb-1 text-[11px] leading-4 text-muted" role="presentation">
              <span className="font-semibold">{group.title}</span>
              {group.experimental && <span className="block">Nobody has properly tried these yet.</span>}
            </div>
            {group.languages.map((language) => option(language, !group.experimental))}
          </Fragment>
        ))}
        {items.length === 0 && <p className="px-2 py-2 text-[12px] text-muted">No language matches “{query.trim()}”</p>}
      </div>
    </div>
  );
}
