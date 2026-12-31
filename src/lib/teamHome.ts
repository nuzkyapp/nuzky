import { useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { AUDIO_EXTENSIONS, IMAGE_EXTENSIONS } from "../components/panel/assets";
import { api, errorText, plainError } from "./api";
import { plural } from "./beatText";
import { newProjectFromTemplate } from "./library";
import { fileName } from "./importText";
import { pickFiles } from "./pick";
import { showError, toast, useEditor } from "./store";
import { ruleParts } from "./styleText";
import { NO_VIDEOS, addToTeam, useTeamShare } from "./teamShare";
import { asAccount, changeTeamStyle, ended, loadTeamItems, loadTeamStyle, teamOf, useTeams } from "./teams";
import type { TeamEntry, TeamItemKind, TeamStyleAction, TeamSync, TemplateInfo } from "./types";

// What Team home does (docs/INTERACTION.md, Team home). The library and the style themselves are in lib/teams.ts, adding
// to a team in lib/teamShare.ts.

export type Question = "purge" | "empty" | "leave" | "close" | "rename" | "replace";

type State = {
  /** The item whose name is being typed. */
  renaming: string | null;
  /** The template a project is being made of. */
  opening: string | null;
  /** New team is open. */
  founding: boolean;
  /** The team that gets what the person already has. */
  bringing: string | null;
  /** The team that gets a song from YouTube by its link. */
  linking: string | null;
  /** The person's own templates to share with a team, one after another. */
  sharing: { team: string; ids: string[]; all: number; /** The person confirmed the rights to all of them already. */ rights?: boolean } | null;
  /** The team's template whose songs come from YouTube, asked about before the first of them downloads. */
  songs: TemplateInfo | null;
  /** What is reported to Nuzky's author: an item, or the team itself. */
  reporting: { team: string; item: string | null; name: string } | null;
  asking: { what: Question; team: string; item?: TeamEntry; /** The file that takes the place of the item's. */ path?: string } | null;
  /** Each item's picture by its file, null for one that cannot be drawn. */
  pictures: Record<string, string | null>;
};

export const useTeamHome = create<State>(() => ({
  renaming: null,
  opening: null,
  founding: false,
  bringing: null,
  linking: null,
  sharing: null,
  songs: null,
  reporting: null,
  asking: null,
  pictures: {},
}));

const set = useTeamHome.setState;

/** Whether something of Team home lies over the window, so the keys of the home screen wait. */
export const teamDialogOpen = () => {
  const s = useTeamHome.getState();
  return s.founding || !!s.bringing || !!s.linking || !!s.sharing || !!s.songs || !!s.reporting || !!s.asking;
};

export const openNewTeam = () => set({ founding: true });

// --- Words --------------------------------------------------------------------------------------

export const KIND: Record<TeamItemKind, string> = {
  rule: "Style rule",
  setting: "Style value",
  "caption-style": "Caption style",
  image: "Image",
  sound: "Sound",
  "youtube-song": "Song from YouTube",
  template: "Template",
  font: "Font",
  lut: "Filter",
};

/** A rule in two parts: what it is about, which its text may say itself ("**Covers:** …"), and what it says. */
export function ruleWords(heading: string, text: string): { about: string; text: string } {
  const parts = ruleParts(text);
  return { about: parts.about ?? (heading === "General" ? "" : heading), text: parts.text };
}

const GB = 2 ** 30;
const MB = 2 ** 20;

/** Of a team's storage, whose limit of 1 GB is a power of two. */
export function teamSize(bytes: number): string {
  if (bytes >= GB) return `${(bytes / GB).toFixed(1).replace(".0", "")} GB`;
  if (bytes >= MB) return `${Math.min(1023, Math.round(bytes / MB))} MB`;
  return bytes >= 1024 ? `${Math.round(bytes / 1024)} KB` : bytes > 0 ? "1 KB" : "0 MB";
}

const DAY = 86_400_000;
const TRASH_DAYS = 30;

const wholeDays = (ms: number) => Math.max(0, Math.ceil(ms / DAY));
/** How many days an item stays in the trash. */
export const goneIn = (deletedAt: string, now = Date.now()) => Math.min(TRASH_DAYS, wholeDays(Date.parse(deletedAt) + TRASH_DAYS * DAY - now));
export const daysLeft = (at: string, now = Date.now()) => wholeDays(Date.parse(at) - now);

const text = (value: unknown) => (typeof value === "string" ? value : "");
const number = (value: unknown) => (typeof value === "number" ? value : 0);

export const isMusic = ({ item }: TeamEntry) => item.kind === "youtube-song" || (item.kind === "sound" && item.meta.role !== "effect");
export const durationOf = ({ item }: TeamEntry) => number(item.meta.durationUs);
export const lutId = ({ item }: TeamEntry) => text(item.meta.lutId);
export const family = ({ item }: TeamEntry) => text(item.meta.family);

const WEIGHTS: Record<number, string> = { 100: "Thin", 200: "ExtraLight", 300: "Light", 400: "Regular", 500: "Medium", 600: "SemiBold", 700: "Bold", 800: "ExtraBold", 900: "Black" };
export const cutOf = ({ item }: TeamEntry) => `${WEIGHTS[number(item.meta.weight)] ?? "Regular"}${item.meta.italic ? " Italic" : ""}`;

/** "PNG", from the file's name. */
export const formatOf = ({ item }: TeamEntry) => /\.([a-z0-9]+)$/i.exec(text(item.meta.fileName))?.[1].toUpperCase().replace("JPEG", "JPG") ?? "";
export const pixels = ({ item }: TeamEntry) => (item.meta.width && item.meta.height ? `${number(item.meta.width)} × ${number(item.meta.height)}` : "");

/** Whom to credit for a sound with a licence, "Ketsa, CC BY". */
export function creditOf({ item }: TeamEntry): string | null {
  const credit = item.meta.credit as { author?: string; license?: string } | undefined;
  return credit?.author ? `${credit.author}, ${credit.license === "by" ? "CC BY" : "CC0"}` : null;
}

/** Who has the item as it is now from whom. */
export const byWhom = ({ item }: TeamEntry) => (item.author ? `${item.revision > 1 ? "Changed" : "Added"} by ${item.author}` : "");

/** Everything of a team but the values of its style, which are part of one thing. */
export const thingsOf = (entries: TeamEntry[] | undefined) => (entries ?? []).filter(({ item }) => item.kind !== "setting");

/** What an item's line says in place of who added it, while it is not with the team or not here yet; `bad` for what a person has to look at. */
export function itemState(entry: TeamEntry, sync: TeamSync, here: string): { text: string; bad?: boolean } | null {
  if (entry.refused) return { text: sync.refused.find((r) => r.itemId === entry.item.id)?.code === "STORAGE_FULL" ? `Only ${here} until there is space for it` : `Only ${here}. ${entry.refused}`, bad: true };
  if (entry.file === "unusable") return { text: "Nuzky can't use this file", bad: true };
  if (entry.waiting && sync.state === "offline") return { text: "Goes out once you're online" };
  if (entry.file === "coming") return { text: sync.state === "offline" ? "Comes once you're online" : "Downloading…" };
  return null;
}

/** Why nothing of the team can be changed now, or null. */
export const teamBlocked = (sync: TeamSync | undefined): string | null => (sync?.state === "blocked" ? "This team can't be used now." : null);

/** `text` while there is no internet, which it is about, else null. */
export const needsNet = (sync: TeamSync | undefined, text: string): string | null => (sync?.state === "offline" ? text : null);

// --- Pictures -----------------------------------------------------------------------------------

const asked = new Set<string>();

const keep = (pictures: Record<string, string | null>) => set((s) => ({ pictures: { ...s.pictures, ...pictures } }));

/** Reads the pictures at these paths, which the backend drew, each once. */
export function loadThumbnails(paths: (string | null)[]) {
  const wanted = paths.filter((path): path is string => !!path && !asked.has(path));
  if (wanted.length === 0) return;
  wanted.forEach((path) => asked.add(path));
  api.teamThumbnails(wanted).then(
    (urls) => keep(Object.fromEntries(wanted.map((path, i) => [path, urls[i]]))),
    () => wanted.forEach((path) => asked.delete(path)),
  );
}

/** The picture of an image or a filter, drawn when it is first shown; undefined until it is there. */
export function useItemPicture(entry: TeamEntry): string | null | undefined {
  const { item, file, thumbnail } = entry;
  const key = thumbnail ?? `${item.kind}:${item.sha256}`;
  const url = useTeamHome((s) => s.pictures[key]);
  const team = useTeams((s) => s.shown);
  useEffect(() => {
    if (thumbnail) return loadThumbnails([thumbnail]);
    if (file !== "here" || !team || asked.has(key)) return;
    asked.add(key);
    asAccount((account) => api.teamPicture(account, team, item.id)).then(
      (picture) => keep({ [key]: picture }),
      () => keep({ [key]: null }),
    );
  }, [key, thumbnail, file, team, item.id]);
  return url;
}

// --- Reading ------------------------------------------------------------------------------------

/** What `read` answers, read again whenever `key`, which names what it asks, or `fresh` changes; kept while a newer answer is on its way. */
export function useAnswer<T>(key: string, read: () => Promise<T>, fresh?: unknown) {
  const latest = useRef(read);
  useEffect(() => {
    latest.current = read;
  });
  const [state, setState] = useState<{ key: string; value: T | null; error: string | null }>({ key: "", value: null, error: null });
  const [turn, setTurn] = useState(0);
  useEffect(() => {
    let live = true;
    latest.current().then(
      (value) => live && setState({ key, value, error: null }),
      (e) => live && setState((s) => ({ key, value: s.key === key ? s.value : null, error: plainError(errorText(e)) })),
    );
    return () => {
      live = false;
    };
  }, [key, turn, fresh]);
  return { ...state, set: (value: T) => setState({ key, value, error: null }), again: () => setTurn((n) => n + 1) };
}

// --- Changing -----------------------------------------------------------------------------------

/** One change of the team's library by the person; tells what went wrong, and whether it went well. */
export async function change(team: string, run: (account: string) => Promise<unknown>): Promise<boolean> {
  try {
    await asAccount(run);
    return true;
  } catch (e) {
    if (!errorText(e).startsWith("CANCELLED")) showError(e);
    return false;
  } finally {
    void loadTeamItems(team);
    if (useTeams.getState().styles[team]) void loadTeamStyle(team);
  }
}

export async function renameItem(team: string, { item }: TeamEntry, name: string) {
  set({ renaming: null });
  if (name.trim() && name.trim() !== item.name) await change(team, (account) => api.teamRenameItem(account, team, item.id, name.trim()));
}

export async function trashItem(team: string, { item }: TeamEntry) {
  if (!(await change(team, (account) => api.teamTrashItems(account, team, [item.id], true)))) return;
  if (useTeams.getState().item === item.id) useTeams.setState({ item: null });
  toast({ kind: "info", text: `Moved “${item.name}” to the team's Trash. Videos that use it keep it.`, action: { label: "Undo", run: () => void restoreItem(team, item.id) } });
}

export const restoreItem = (team: string, item: string) => change(team, (account) => api.teamTrashItems(account, team, [item], false));

const files = (): Partial<Record<TeamItemKind, [string, string[]]>> => ({
  image: ["Images", IMAGE_EXTENSIONS],
  sound: ["Audio", AUDIO_EXTENSIONS],
  font: ["Fonts", ["ttf", "otf", "TTF", "OTF"]],
  lut: ["LUT", ["cube", "CUBE"]],
});

/** Whether a file stands behind the item that another one can replace. */
export const replaceable = ({ item }: TeamEntry) => item.kind in files();

/** Asks for the file that takes the place of the item's, and for one with rights to it whether the person has them. */
export async function replaceFile(team: string, entry: TeamEntry) {
  const { item } = entry;
  const [name, extensions] = files()[item.kind] ?? ["", []];
  const picked = await pickFiles({ multiple: false, title: `Replace ${item.name}`, filters: [{ name, extensions }] });
  if (typeof picked !== "string") return;
  if (item.kind === "sound" || item.kind === "font") return set({ asking: { what: "replace", team, item: entry, path: picked } });
  await putFile(team, entry, picked, false);
}

export async function putFile(team: string, { item }: TeamEntry, path: string, rights: boolean) {
  if (await change(team, (account) => api.teamReplaceFile(account, team, item.id, path, rights))) toast({ kind: "success", text: `Replaced the file of “${item.name}”. Videos that use the old one keep it.` });
}

const TEAM_FILES = /\.(png|jpe?g|heic|heif|webp|gif|bmp|mp3|wav|m4a|aac|flac|ogg|opus|aiff?|wma|caf|amr|ttf|otf|cube)$/i;
/** Whether a file dropped on Team home is of a kind a team shares. */
export const forTeams = (path: string) => TEAM_FILES.test(path);

/** Adds files dropped on Team home, each kind with its own question about the rights. */
export async function dropOnTeam(team: string, paths: string[]) {
  const kindOf = (path: string): TeamItemKind | undefined => (Object.entries(files()) as [TeamItemKind, [string, string[]]][]).find(([, [, extensions]]) => extensions.includes(path.split(".").pop()?.toLowerCase() ?? ""))?.[0];
  const kinds = new Map<TeamItemKind, string[]>();
  for (const path of paths) {
    const kind = kindOf(path);
    if (kind) kinds.set(kind, [...(kinds.get(kind) ?? []), path]);
  }
  if (kinds.size === 0) return toast({ kind: "info", text: NO_VIDEOS });
  for (const [kind, list] of kinds) {
    await addToTeam({ team, kind, names: list.map((path) => fileName(path).replace(/\.[^.]+$/, "")), rights: kind === "sound" || kind === "font", paths: list });
    await shareAnswered();
  }
}

/** Once no question about adding to a team stands open, so the next one does not take its place. */
const shareAnswered = () =>
  new Promise<void>((resolve) => {
    if (!useTeamShare.getState().asked) return resolve();
    const off = useTeamShare.subscribe((s) => {
      if (s.asked) return;
      off();
      resolve();
    });
  });

/** One change of the team's style; tells what went wrong, and whether it went well. */
export async function restyle(team: string, action: TeamStyleAction): Promise<boolean> {
  try {
    await changeTeamStyle(team, action);
    void loadTeamItems(team);
    return true;
  } catch (e) {
    const text = errorText(e);
    if (text.startsWith("STYLE_CHANGED")) toast({ kind: "info", text: "Someone changed the team's style meanwhile. This is how it is now." });
    else showError(e);
    void loadTeamStyle(team);
    return false;
  }
}

// --- A video from a template --------------------------------------------------------------------

export const TEAM_TEMPLATE = "team:";
export const itemOfTemplate = (template: TemplateInfo) => template.id.slice(TEAM_TEMPLATE.length);

let startedAt = 0;

/** A new project of the team from its template. The first time songs from YouTube would download, it asks about them once. */
export async function startFromTeamTemplate(template: TemplateInfo) {
  if (template.error) return toast({ kind: "error", text: plainError(template.error) });
  // A double click is one project.
  if (useTeamHome.getState().opening || Date.now() - startedAt < 1000) return;
  startedAt = Date.now();
  try {
    if (template.songs.some((song) => !song.here)) {
      const setup = await api.songSetup();
      if (!setup.rights || setup.tool === "download" || setup.tool === "install") return set({ songs: template });
    }
  } catch (e) {
    return showError(e);
  }
  makeFromTemplate(template);
}

export function makeFromTemplate(template: TemplateInfo) {
  const { team } = template;
  if (!team) return;
  newProjectFromTemplate(
    template.name,
    async () => {
      set({ opening: template.id });
      try {
        return await asAccount((account) => api.teamNewProject(account, team, itemOfTemplate(template)));
      } finally {
        set({ opening: null });
      }
    },
    () => {
      useEditor.setState({ panelTab: "media" });
      // The moment of the card's picture (`poster_time` in the library), so the template's title shows at once.
      useEditor.getState().seek(Math.min(template.durationUs / 10, 1_500_000));
      if (template.missing.length > 0) toast({ kind: "warning", text: template.missing.join(" ") });
    },
  );
}

// --- Leaving ------------------------------------------------------------------------------------

/** After leaving or closing a team: its videos are among the personal ones. */
export function tellLeft(name: string, videos: number, closed: boolean) {
  toast({ kind: "info", text: `${closed ? "Closed" : "You left"} ${ended(name)}${videos > 0 ? ` Your ${plural(videos, "video")} made for it ${videos === 1 ? "is" : "are"} among the personal ones.` : ""}` });
}

export const teamName = (id: string | null | undefined) => teamOf(useTeams.getState().view, id)?.team.name ?? "the team";
