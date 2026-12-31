import { useEffect, useMemo, useState } from "react";
import { create } from "zustand";
import { api, errorText } from "./api";
import { applyLut, loadLuts } from "./color";
import { forgetFonts } from "./fonts";
import { withSong } from "./songs";
import { loadDownloaded, replacingNow, useSounds } from "./sounds";
import { aiLocked, currentEpoch, showError, soundStartUs, toast, useEditor, whenIdle } from "./store";
import { stored } from "./stored";
import { sentence } from "./teamVideo";
import { asAccount, loadTeamItems, projectTeam, useInVideo as putInVideo, useTeams } from "./teams";
import type { CaptionPreset, TeamEntry, TeamItemKind, TeamView } from "./types";

const NONE: TeamEntry[] = [];

/** The team the open video is for, with what it shares read once something shows it; null in a personal video. */
export function useVideoTeam(): TeamView | null {
  const team = useTeams(projectTeam(useEditor((s) => s.snap?.project)));
  const id = team?.team.id;
  const known = useTeams((s) => !!id && !!s.items[id]);
  useEffect(() => {
    if (id && !known) void loadTeamItems(id);
  }, [id, known]);
  return team;
}

/** What the team shares of `kinds`, the newest first. */
export function useTeamEntries(team: TeamView | null, ...kinds: TeamItemKind[]): TeamEntry[] {
  const items = useTeams((s) => (team ? (s.items[team.team.id] ?? NONE) : NONE));
  const wanted = kinds.join();
  return useMemo(() => items.filter(({ item }) => wanted.split(",").includes(item.kind)), [items, wanted]);
}

/** A text field of an item's `meta`, which comes from other people's apps. */
export const metaText = ({ item }: TeamEntry, field: string) => (typeof item.meta[field] === "string" ? (item.meta[field] as string) : "");
export const metaNumber = ({ item }: TeamEntry, field: string) => (typeof item.meta[field] === "number" ? (item.meta[field] as number) : 0);

const pictures = new Map<string, Promise<string | null>>();

/** The picture of an image of a team; undefined while it is read. */
export function useTeamPicture(team: string, { item, file }: TeamEntry): string | null | undefined {
  const key = file === "here" && item.sha256 ? `${team} ${item.sha256}` : null;
  const [picture, setPicture] = useState<{ key: string; url: string | null } | null>(null);
  useEffect(() => {
    if (!key) return;
    let live = true;
    let reading = pictures.get(key);
    if (!reading) {
      if (pictures.size > 300) pictures.clear();
      reading = asAccount((account) => api.teamPicture(account, team, item.id));
      pictures.set(key, reading);
    }
    reading.then(
      (url) => live && setPicture({ key, url }),
      () => {
        pictures.delete(key);
        if (live) setPicture({ key, url: null });
      },
    );
    return () => {
      live = false;
    };
  }, [key, team, item.id]);
  return picture && picture.key === key ? picture.url : undefined;
}

type Style = { preset: CaptionPreset | null; error: string | null };
const useReady = create<Record<string, Style>>(() => ({}));
const asked = new Set<string>();
const styleKey = ({ item }: TeamEntry) => `${item.id} ${item.revision} ${item.updatedAt} ${item.name}`;

/** The team's caption styles as edits take them; one a newer Nuzky made says why it cannot be used. */
export function useTeamStyles(team: TeamView | null): (Style & { entry: TeamEntry })[] {
  const entries = useTeamEntries(team, "caption-style");
  const ready = useReady();
  const id = team?.team.id;
  useEffect(() => {
    if (!id) return;
    for (const entry of entries) {
      const key = styleKey(entry);
      if (asked.has(key)) continue;
      asked.add(key);
      asAccount((account) => api.teamReadyItem(account, id, entry.item.id)).then(
        (answer) => answer.kind === "caption-style" && useReady.setState({ [key]: { preset: answer.preset, error: null } }),
        (e) => {
          const text = errorText(e);
          if (!text.startsWith("NEWER_NUZKY")) asked.delete(key);
          useReady.setState({ [key]: { preset: null, error: text.startsWith("NEWER_NUZKY") ? "Made in a newer Nuzky. Update Nuzky to use it." : text } });
        },
      );
    }
  }, [id, entries]);
  return entries.map((entry) => ({ entry, ...(ready[styleKey(entry)] ?? { preset: null, error: null }) }));
}

/** Items of teams being put in the video now. */
export const useUsing = create<{ items: string[] }>(() => ({ items: [] }));

/** Puts an image, a sound or a song in the video at the playhead, or in place of the sound being replaced. */
export async function addTeamItem(team: string, entry: TeamEntry) {
  const { item } = entry;
  if (aiLocked() || useUsing.getState().items.includes(item.id)) return;
  const replacing = item.kind === "image" ? null : replacingNow();
  const at = item.kind === "image" ? useEditor.getState().timeUs : soundStartUs();
  const epoch = currentEpoch();
  const put = async () => {
    useUsing.setState((s) => ({ items: [...s.items, item.id] }));
    try {
      await whenIdle();
      if (currentEpoch() !== epoch) return;
      await putInVideo(team, item.id, at, replacing?.clipId);
      if (replacing) useSounds.setState({ replacing: null });
      if (item.kind === "youtube-song") void loadDownloaded();
    } catch (e) {
      if (!errorText(e).startsWith("CANCELLED")) showError(e);
    } finally {
      useUsing.setState((s) => ({ items: s.items.filter((id) => id !== item.id) }));
      useSounds.setState((s) => ({ progress: { ...s.progress, [item.id]: 0 } }));
    }
  };
  if (item.kind === "youtube-song" && !useSounds.getState().downloaded.some((sound) => sound.id === `youtube:${metaText(entry, "videoId")}`)) return withSong(item.name, put);
  await put();
}

/** Puts a LUT of the team on the clip as one undo step. */
export async function applyTeamLut(team: string, entry: TeamEntry, clipId: string) {
  const epoch = currentEpoch();
  try {
    const ready = await asAccount((account) => api.teamReadyItem(account, team, entry.item.id));
    if (ready.kind !== "lut" || currentEpoch() !== epoch) return;
    await applyLut(clipId, ready.lut);
    void loadLuts();
  } catch (e) {
    showError(e);
  }
}

/** Runs a change of the team's library and reads it again; resolves to whether it went through. */
export async function changeTeam(team: string, run: (account: string) => Promise<unknown>): Promise<boolean> {
  try {
    await asAccount(run);
    await loadTeamItems(team);
    return true;
  } catch (e) {
    showError(e);
    return false;
  }
}

export async function trashTeamItem(team: TeamView, { item }: TeamEntry) {
  const move = (away: boolean) => changeTeam(team.team.id, (account) => api.teamTrashItems(account, team.team.id, [item.id], away));
  if (await move(true))
    toast({ kind: "info", text: sentence(`Moved ${item.name} to the trash of ${team.team.name}`), detail: "Videos that use it keep it. It can come back for 30 days.", action: { label: "Undo", run: () => void move(false) } });
}

const OWN = "nuzky.teamOwn";

/** Whether the person's own things show under the team's in a panel, hidden until they ask. */
export function useOwnShown(panel: "music" | "effect" | "captions" | "luts" | "fonts"): [boolean, () => void] {
  const [shown, setShown] = useState(() => !!stored<Record<string, boolean>>(OWN)?.[panel]);
  return [
    shown,
    () => {
      localStorage.setItem(OWN, JSON.stringify({ ...stored<Record<string, boolean>>(OWN), [panel]: !shown }));
      setShown(!shown);
    },
  ];
}

const faces = new Map<string, Promise<void>>();

/** Lets the page draw the team's fonts by their names, as the pickers preview them, or `only` one family of them. */
export function useTeamFaces(team: TeamView | null, fonts: TeamEntry[], only?: string) {
  const id = team?.team.id;
  useEffect(() => {
    if (!id) return;
    for (const entry of fonts) {
      const { item, file } = entry;
      if (file !== "here" || !item.sha256 || faces.has(item.sha256) || (only && metaText(entry, "family") !== only)) continue;
      const read = asAccount((account) => api.teamFont(account, id, item.id)).then((bytes) =>
        new FontFace(metaText(entry, "family"), bytes, { weight: String(metaNumber(entry, "weight") || 400), style: item.meta.italic ? "italic" : "normal" }).load().then((face) => void document.fonts.add(face)),
      );
      faces.set(item.sha256, read);
      read.catch(() => faces.delete(item.sha256!));
    }
  }, [id, fonts, only]);
}

const seen: Partial<Record<TeamItemKind, string>> = {};
// The engine draws with a team's fonts and LUTs once they are here, so what it lists is read again then.
useTeams.subscribe((s, before) => {
  if (s.items === before.items) return;
  const changed = (kind: TeamItemKind) => {
    const entries = Object.values(s.items).flat();
    const here = entries.flatMap(({ item, file }) => (item.kind === kind && file === "here" ? (item.sha256 ?? []) : []));
    const now = here.sort().join();
    const was = seen[kind] ?? "";
    seen[kind] = now;
    return now !== was;
  };
  if (changed("font")) forgetFonts();
  if (changed("lut")) void loadLuts();
});
