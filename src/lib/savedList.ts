import { create } from "zustand";
import { refusal } from "./layoutParts";

export interface SavedList<T> {
  what: string;
  useItems: () => T[];
  items: () => T[];
  /** Saves `item` at `at` in the list, by default last; returns why it was refused, or null. */
  save: (item: T, at?: number) => string | null;
  rename: (from: string, to: string) => string | null;
  remove: (name: string) => void;
}

/** Things of the user's own under names, such as layouts, kept on this computer under `key` for every project. */
export function savedList<T extends { name: string }>(key: string, what: string, read: (kept: unknown) => T[]): SavedList<T> {
  const load = () => {
    try {
      return read(JSON.parse(localStorage.getItem(key) ?? "[]"));
    } catch {
      return [];
    }
  };
  const store = create<{ items: T[] }>(() => ({ items: load() }));
  const items = () => store.getState().items;
  const keep = (next: T[]) => {
    store.setState({ items: next });
    localStorage.setItem(key, JSON.stringify(next));
  };
  return {
    what,
    useItems: () => store((s) => s.items),
    items,
    save: (item, at) => {
      const name = item.name.trim();
      const refused = refusal(items(), name, null, what);
      if (refused) return refused;
      const next = [...items()];
      next.splice(at ?? next.length, 0, { ...item, name });
      keep(next);
      return null;
    },
    rename: (from, to) => {
      const name = to.trim();
      const refused = refusal(items(), name, from, what);
      if (!refused) keep(items().map((l) => (l.name === from ? { ...l, name } : l)));
      return refused;
    },
    remove: (name) => keep(items().filter((l) => l.name !== name)),
  };
}
