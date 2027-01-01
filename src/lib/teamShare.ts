import { create } from "zustand";
import { formatBytes } from "../components/settings/parts";
import { AUDIO_EXTENSIONS, IMAGE_EXTENSIONS } from "../components/panel/assets";
import { api, errorText, plainError } from "./api";
import { fileName } from "./importText";
import { pickFiles } from "./pick";
import { showError, toast } from "./store";
import { asAccount, ended, loadTeamItems, openTeamHome, teamOf, useTeams } from "./teams";
import type { SoundKind, TeamAdded, TeamItemKind } from "./types";

/** Why a video stays out of a team, where adding one is offered for other things. */
export const NO_VIDEOS = "Teams don't share videos. In a template, make it an empty shot that everyone fills.";

/** What goes to a team: things the person has, by the ids `api.teamAddOwn` takes, files from the disk, or a YouTube link. */
export type ToShare = {
  team: string;
  kind: TeamItemKind;
  /** What the person reads in the question and the answer. */
  names: string[];
  /** Asks the person first to confirm that they may share it. */
  rights: boolean;
} & ({ ids: string[] } | { paths: string[]; role?: SoundKind } | { link: string });

type Asked = { what: ToShare; question: "rights" | "replace"; /** The ids whose name the team has already. */ exists?: string[] };

/** The question open now, and whether its things are on their way. */
export const useTeamShare = create<{ asked: Asked | null; busy: boolean }>(() => ({ asked: null, busy: false }));

export const PLURAL: Record<TeamItemKind, string> = {
  rule: "rules",
  setting: "settings",
  "caption-style": "caption styles",
  image: "images",
  sound: "sounds",
  "youtube-song": "songs",
  template: "templates",
  font: "fonts",
  lut: "filters",
};

export const nameOf = ({ names, kind }: ToShare) => (names.length === 1 ? names[0] : `${names.length} ${PLURAL[kind]}`);

/** Adds things to a team, after the question about the rights to them where one is due. The answer comes as a message with Undo. */
export async function addToTeam(what: ToShare) {
  if (what.rights) return useTeamShare.setState({ asked: { what, question: "rights" }, busy: false });
  await send(what, false, false);
}

/** Asks for files and adds them to the team. */
export async function pickForTeam(team: string, kind: "image" | "sound" | "lut" | "font", role?: SoundKind) {
  const [name, extensions] = { image: ["Images", IMAGE_EXTENSIONS], sound: ["Audio", AUDIO_EXTENSIONS], lut: ["LUT", ["cube", "CUBE"]], font: ["Fonts", ["ttf", "otf", "TTF", "OTF"]] }[kind] as [string, string[]];
  const picked = await pickFiles({ multiple: true, filters: [{ name, extensions }] });
  if (!picked?.length) return;
  await addToTeam({ team, kind, names: picked.map((path) => fileName(path).replace(/\.[^.]+$/, "")), rights: kind === "sound" || kind === "font", paths: picked, role });
}

/** Answers the question; without agreeing nothing is shared, and what is on its way stops. */
export async function answerShare(agree: boolean) {
  const { asked, busy } = useTeamShare.getState();
  if (!asked || (busy && agree)) return;
  if (!agree) {
    if (busy) void api.teamCancel();
    return useTeamShare.setState({ asked: null, busy: false });
  }
  useTeamShare.setState({ busy: true });
  const { what, question, exists } = asked;
  await send(exists ? { ...what, ids: exists } : what, true, question === "replace");
}

async function send(what: ToShare, rights: boolean, replace: boolean) {
  const { team } = what;
  const asked = useTeamShare.getState().asked;
  /** Cancel closes the question while its things are on their way; what needed no question goes on. */
  const wanted = () => !asked || useTeamShare.getState().asked === asked;
  const done = () => asked && wanted() && useTeamShare.setState({ asked: null, busy: false });
  try {
    const had = new Set((await asAccount((account) => api.teamItems(account, team, null, false))).map(({ item }) => item.id));
    if (!wanted()) return;
    const added: TeamAdded = await asAccount(async (account) =>
      "ids" in what
        ? api.teamAddOwn(account, team, what.ids, rights, replace)
        : "link" in what
          ? { items: [await api.teamAddSong(account, team, what.link, rights)], failed: [], exists: [] }
          : api.teamAddFiles(account, team, what.kind, what.paths, rights, what.role ?? null),
    );
    const still = wanted();
    done();
    void loadTeamItems(team);
    if (added.exists.length > 0 && !still) return;
    if (added.exists.length > 0) return useTeamShare.setState({ asked: { what: { ...what, names: added.exists.map((id) => id.split(":").slice(1).join(":")) }, question: "replace", exists: added.exists }, busy: false });
    await tell(what, added, had, replace);
  } catch (e) {
    done();
    if (!errorText(e).startsWith("CANCELLED")) showError(e);
  }
}

/** Says what came of it: added with Undo, there already, no room for it, or why it could not be added. */
async function tell(what: ToShare, added: TeamAdded, had: Set<string>, replaced: boolean) {
  const team = teamOf(useTeams.getState().view, what.team)?.team;
  if (!team) return;
  for (const text of added.failed) toast({ kind: "error", text: plainError(text) });
  const fresh = added.items.filter((id) => !had.has(id));
  const entries = await asAccount((account) => api.teamItems(account, team.id, null, false));
  const waiting = entries.filter((entry) => entry.waiting);
  const sizeOf = (list: typeof entries) => list.reduce((sum, { item }) => sum + (item.size ?? 0), 0);
  const mine = waiting.filter(({ item }) => fresh.includes(item.id) && item.size);
  const left = team.limitBytes - team.usedBytes - sizeOf(waiting.filter((entry) => !mine.includes(entry)));
  if (mine.length > 0 && sizeOf(mine) > left) {
    for (const { item } of mine) await asAccount((account) => api.teamDiscardChange(account, team.id, item.id));
    void loadTeamItems(team.id);
    return toast({
      kind: "warning",
      text: `${nameOf(what)} needs ${formatBytes(sizeOf(mine))} and the team has ${formatBytes(Math.max(0, left))} left.`,
      detail: "ids" in what && what.kind === "sound" ? "It stays in your own music." : "It wasn't shared.",
      action: { label: "See what takes space", run: () => openTeamHome(team.id, "people") },
    });
  }
  const names = what.names.length === 1 ? what.names[0] : null;
  if (fresh.length === 0) {
    if (added.items.length > 0) toast({ kind: replaced ? "success" : "info", text: replaced ? `${team.name} has your version of ${nameOf(what)} now.` : ended(`${team.name} already has ${names ?? "them"}`) });
    return;
  }
  toast({
    kind: "success",
    text: ended(fresh.length === 1 ? `${names ?? entries.find(({ item }) => item.id === fresh[0])?.item.name ?? "It"} is in ${team.name}` : `${fresh.length} ${PLURAL[what.kind]} are in ${team.name}`),
    action: { label: "Undo", run: () => void asAccount((account) => api.teamTrashItems(account, team.id, fresh, true)).then(() => loadTeamItems(team.id), showError) },
  });
}
