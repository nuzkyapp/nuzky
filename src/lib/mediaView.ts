import { useEffect } from "react";
import { create } from "zustand";
import { api } from "./api";
import type { Asset } from "./types";

export const KINDS: { value: Asset["kind"]; label: string }[] = [
  { value: "video", label: "Videos" },
  { value: "image", label: "Images" },
  { value: "audio", label: "Audio" },
];

export const PERIODS = [
  { value: "any", label: "Any time", short: "Any time" },
  { value: "today", label: "Recorded today", short: "Today" },
  { value: "week", label: "Recorded in the last 7 days", short: "Last 7 days" },
  { value: "month", label: "Recorded in the last 30 days", short: "Last 30 days" },
] as const;

export const SORTS = [
  { value: "added", label: "Import order" },
  { value: "newest", label: "Newest first" },
  { value: "oldest", label: "Oldest first" },
  { value: "name", label: "Name A–Z" },
  { value: "nameDesc", label: "Name Z–A" },
  { value: "kind", label: "Kind" },
] as const;

type Period = (typeof PERIODS)[number]["value"];
type Sort = (typeof SORTS)[number]["value"];

interface MediaView {
  /** The project this is the view of; another one starts with everything in import order. */
  epoch: string | undefined;
  kind: Asset["kind"] | null;
  period: Period;
  sort: Sort;
  /** When each file was recorded, by path, in Unix milliseconds; null when nothing says so. */
  dates: Record<string, number | null>;
}

const fresh = (epoch?: string): MediaView => ({ epoch, kind: null, period: "any", sort: "added", dates: {} });

/** What Media shows of the project's files and in which order. Nothing of it is saved with the project. */
export const useMediaView = create<MediaView>(() => fresh());

export const showAllMedia = () => useMediaView.setState({ kind: null, period: "any" });

const DAY_MS = 86_400_000;

function since(period: Period) {
  if (period === "today") return new Date().setHours(0, 0, 0, 0);
  return Date.now() - (period === "week" ? 7 : 30) * DAY_MS;
}

const { compare } = new Intl.Collator("en", { numeric: true, sensitivity: "base" });
const byName = (a: Asset, b: Asset) => compare(a.name, b.name);
const place = (a: Asset) => KINDS.findIndex((k) => k.value === a.kind);

/** The `assets` to show and in which order. Files whose date is not known come last by date. */
export function viewed(assets: Asset[], { kind, period, sort, dates }: MediaView): Asset[] {
  const at = (a: Asset) => dates[a.path] ?? null;
  const from = period === "any" ? null : since(period);
  const shown = assets.filter((a) => (!kind || a.kind === kind) && (from === null || (at(a) ?? 0) >= from));
  const byDate = (newest: boolean) => (a: Asset, b: Asset) => {
    const [x, y] = [at(a), at(b)];
    if (x === null || y === null) return Number(x === null) - Number(y === null) || byName(a, b);
    return (newest ? y - x : x - y) || byName(a, b);
  };
  switch (sort) {
    case "added":
      return shown;
    case "newest":
      return shown.sort(byDate(true));
    case "oldest":
      return shown.sort(byDate(false));
    case "name":
      return shown.sort(byName);
    case "nameDesc":
      return shown.sort((a, b) => byName(b, a));
    case "kind":
      return shown.sort((a, b) => place(a) - place(b));
  }
}

/** The view of the project `epoch`, with the files' dates read once something asks for them. `ready` is false until the first are there. */
export function useViewOf(assets: Asset[], epoch: string | undefined) {
  const state = useMediaView();
  const view = state.epoch === epoch ? state : fresh(epoch);
  useEffect(() => {
    if (useMediaView.getState().epoch !== epoch) useMediaView.setState(fresh(epoch));
  }, [epoch]);
  const dated = view.period !== "any" || view.sort === "newest" || view.sort === "oldest";
  const unread = dated ? assets.filter((a) => !(a.path in view.dates)) : [];
  const waiting = JSON.stringify(unread.map((a) => [a.id, a.path]));
  useEffect(() => {
    const files = JSON.parse(waiting) as [id: string, path: string][];
    if (files.length === 0) return;
    let current = true;
    const keep = (found: Record<string, string | number | null>) => {
      if (!current) return;
      const read = files.map(([id, path]) => {
        const ms = new Date(found[id] ?? NaN).getTime();
        return [path, Number.isNaN(ms) ? null : ms] as const;
      });
      useMediaView.setState((s) => (s.epoch === epoch ? { dates: { ...s.dates, ...Object.fromEntries(read) } } : s));
    };
    api.mediaDates(files.map(([id]) => id), epoch).then(keep, () => keep({}));
    return () => {
      current = false;
    };
  }, [waiting, epoch]);
  return { view, ready: unread.length === 0 || unread.length < assets.length };
}
