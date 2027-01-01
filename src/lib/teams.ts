import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, errorText, plainError, type InTeam } from "./api";
import { refreshLibrary, showHome, useLibrary } from "./library";
import { stored } from "./stored";
import { currentEpoch, toast, useEditor } from "./store";
import type { OwnStyleRule, Project, ProjectTeam, Team, TeamEntry, TeamsView, TeamStyle, TeamStyleAction, TeamView } from "./types";

/** The tabs of Team home, and its Trash. */
export type TeamTab = "everything" | "templates" | "images" | "music" | "style" | "looks" | "people" | "trash" | "largest";

/**
 * The teams of the account signed in, as this computer knows them, also without the internet. The backend syncs them by
 * itself and tells every change; a project says which team it is for in `Project.team`.
 */
type Teams = {
  /** Null until the backend answers. */
  view: TeamsView | null;
  /** The team whose projects and things the home screen shows and new projects belong to; null for the personal ones. */
  shown: string | null;
  /** What each team shares, once `loadTeamItems` asked for it, kept fresh from then on. */
  items: Record<string, TeamEntry[]>;
  /** The style of each team, once `loadTeamStyle` asked for it, kept fresh from then on. */
  styles: Record<string, TeamStyle>;
  /** Teams the account is no longer in, told by the window until `forgetLeft`. */
  left: Team[];
  /** What Team home shows. */
  tab: TeamTab;
  /** The item whose details and earlier versions stand open beside it. */
  item: string | null;
  error: string | null;
};

export const useTeams = create<Teams>(() => ({ view: null, shown: null, items: {}, styles: {}, left: [], tab: "everything", item: null, error: null }));

const set = useTeams.setState;
const get = useTeams.getState;

const NOBODY = "Sign in to your Nuzky account first.";
const shownKey = (account: string) => `nuzky.team.${account}`;

export const teamOf = (view: TeamsView | null, id: string | null | undefined): TeamView | null => view?.teams.find(({ team }) => team.id === id) ?? null;

/** A name at the end of a sentence, whose own full stop is the sentence's, as in Alpine Co. */
export const ended = (name: string) => (name.endsWith(".") ? name : `${name}.`);

/** The team a video is for while the account is in it; a video of a team one left counts as personal. */
export const projectTeam = (project: Project | undefined) => (s: Teams) => teamOf(s.view, project?.team?.id);

/** Whether a project belongs to the personal ones: made for no team, or for one the account is not in. */
export const isPersonal = (project: { team: ProjectTeam | null; teamLeft: boolean }) => !project.team || project.teamLeft;

/** Whether the home screen lists the project while it shows `shown`. */
export const listedIn = (project: { team: ProjectTeam | null; teamLeft: boolean }, shown: string | null) => (shown ? project.team?.id === shown && !project.teamLeft : isPersonal(project));

/** Whether the account has teams at all: an account server from before them offers none. */
export const teamsOffered = (s: Teams) => !!s.view?.account && (s.view.asked || s.view.teams.length > 0);

/** Nobody without a team sees anything of teams but New team in Settings. */
export const hasTeams = (s: Teams) => !!s.view && s.view.teams.length > 0;

function take(view: TeamsView) {
  const before = get().view;
  const switched = before?.account !== view.account;
  const wanted = switched ? (view.account ? stored<string>(shownKey(view.account)) : null) : get().shown;
  const shown = teamOf(view, wanted)?.team.id ?? null;
  const still = <T,>(of: Record<string, T>): Record<string, T> => (switched ? {} : Object.fromEntries(Object.entries(of).filter(([team]) => teamOf(view, team))));
  const items = still(get().items);
  set({ view, shown, items, styles: still(get().styles), ...(switched ? { left: [] } : {}) });
  tellJoined(view);
  for (const team of Object.keys(items)) void loadTeamItems(team);
  // Whose a project is follows from the teams the account is in.
  const inTeams = (of: TeamsView | null) => (of?.teams ?? []).map(({ team }) => team.id).join();
  if (switched || inTeams(before) !== inTeams(view)) void refreshLibrary();
}

/** A team is being made here, so nobody has to be told that they are in it. */
let founding = false;

export async function foundTeam(name: string): Promise<Team> {
  founding = true;
  try {
    return await asAccount((account) => api.teamCreate(account, name));
  } finally {
    founding = false;
    if (get().view) tellJoined(get().view!, true);
  }
}

const knownKey = (account: string) => `nuzky.knownTeams.${account}`;

/**
 * Tells about each team once: an invitation is accepted in a browser, and the team then comes by itself. On the home
 * screen its page opens, where its templates are; a person who edits a video is only told.
 */
function tellJoined({ account, teams }: TeamsView, quiet = founding) {
  if (!account) return;
  const known = stored<string[]>(knownKey(account));
  const fresh = teams.map(({ team }) => team).filter(({ id }) => !known?.includes(id));
  if (known && fresh.length === 0) return;
  localStorage.setItem(knownKey(account), JSON.stringify([...(known ?? []), ...fresh.map(({ id }) => id)]));
  if (quiet || fresh.length === 0) return;
  const [team] = fresh;
  const atHome = useEditor.getState().view !== "editor";
  if (known && atHome) openTeamHome(team.id);
  toast({
    kind: "success",
    text: ended(`You're in ${team.name}`),
    detail: "Pick a template and put your videos in. Only you see them.",
    ...(known && atHome ? {} : { action: { label: "Show it", run: () => openTeamHome(team.id) } }),
  });
}

/** Counts the views that came, so an answer older than an event is dropped. */
let came = 0;

export async function loadTeams() {
  const since = came;
  try {
    const view = await api.teamsView();
    if (since === came) take(view);
  } catch (e) {
    set({ error: plainError(errorText(e)) });
  }
}

/** Shows a team's projects and things on the home screen, or with null the personal ones. */
export function showTeam(id: string | null) {
  const { view } = get();
  const shown = teamOf(view, id)?.team.id ?? null;
  if (view?.account) localStorage.setItem(shownKey(view.account), JSON.stringify(shown));
  set({ shown });
}

/** Opens Team home of `team` on `tab`, with the details and earlier versions of `item` beside it when given. */
export function openTeamHome(team: string, tab: TeamTab = "everything", item: string | null = null) {
  showTeam(team);
  if (get().shown !== team) return;
  set({ tab, item });
  useLibrary.setState({ page: "team", filter: "all", selection: [] });
  showHome();
}

/** Where a new project is made: the team shown now, or none. */
export function inShownTeam(): InTeam {
  const { view, shown } = get();
  return view?.account && shown ? { account: view.account, team: shown } : null;
}

/**
 * Runs a command for the account shown now, which it names. An answer that comes once another account is signed in is
 * refused instead of being shown there.
 */
export async function asAccount<T>(run: (account: string) => Promise<T>): Promise<T> {
  const account = get().view?.account;
  if (!account) throw new Error(NOBODY);
  const answer = await run(account);
  if (get().view?.account !== account) throw new Error("ACCOUNT_CHANGED: You signed out or into another account meanwhile.");
  return answer;
}

const loading = new Map<string, boolean>();

/** Reads what a team shares, the trash left out; from then on every change arrives by itself. */
export async function loadTeamItems(team: string): Promise<void> {
  // Asked again while it reads: once more after it, however often.
  if (loading.has(team)) return void loading.set(team, true);
  loading.set(team, false);
  try {
    const items = await asAccount((account) => api.teamItems(account, team, null, false));
    if (teamOf(get().view, team)) set((s) => ({ items: { ...s.items, [team]: items }, error: null }));
  } catch (e) {
    const text = errorText(e);
    if (!/^(ACCOUNT_CHANGED|NOT_IN_TEAM):/.test(text)) set({ error: plainError(text) });
  } finally {
    const again = loading.get(team);
    loading.delete(team);
    if (again) void loadTeamItems(team);
  }
}

/** Reads a team's style with what agents propose; from then on every change arrives by itself. */
export async function loadTeamStyle(team: string) {
  try {
    const style = await asAccount((account) => api.teamStyle(account, team));
    if (teamOf(get().view, team)) set((s) => ({ styles: { ...s.styles, [team]: style }, error: null }));
  } catch (e) {
    const text = errorText(e);
    if (!/^(ACCOUNT_CHANGED|NOT_IN_TEAM):/.test(text)) set({ error: plainError(text) });
  }
}

/** One change of a team's style by the person; rejects with why it did not happen. */
export async function changeTeamStyle(team: string, action: TeamStyleAction) {
  const style = await asAccount((account) => api.teamStyleAct(account, team, action));
  if (teamOf(get().view, team)) set((s) => ({ styles: { ...s.styles, [team]: style } }));
}

export const confirmProposal = (team: string, proposal: string) => changeTeamStyle(team, { type: "confirm", proposal });
export const refuseProposal = (team: string, proposal: string) => changeTeamStyle(team, { type: "refuse", proposal });

/** Gives a team the rules the person chose of `api.teamOwnStyle`, word for word. */
export const shareOwnStyle = (team: string, rules: OwnStyleRule[]) => changeTeamStyle(team, { type: "share", rules });

/** The proposals that wait in all teams or one, for the count beside Team home. */
export const waitingProposals = (team?: string) => (s: Teams) => (s.view?.teams ?? []).filter((of) => !team || of.team.id === team).reduce((sum, of) => sum + of.proposals, 0);

/**
 * Makes the open video one of a team, or a personal one with null, which is no undo step. Resolves with the team it was
 * in before, for the Undo of the message, or `undefined` when nothing changed.
 */
export async function moveVideo(team: string | null): Promise<string | null | undefined> {
  const { snap } = useEditor.getState();
  const epoch = currentEpoch();
  const before = snap?.project.team?.id ?? null;
  if (!snap || !epoch || before === team) return undefined;
  const next = team === null ? await api.setProjectTeam(null, epoch) : await asAccount((account) => api.setProjectTeam({ account, team }, epoch));
  if (currentEpoch() !== epoch) return undefined;
  useEditor.getState().setSnap(next);
  return before;
}

/** Puts an item of a team in the open video as one undo step: at `startUs`, or in place of what the clip plays. */
export async function useInVideo(team: string, item: string, startUs: number, clipId?: string) {
  const epoch = currentEpoch();
  if (!epoch) return;
  const snap = await asAccount((account) => api.teamUseItem(account, team, item, startUs, epoch, clipId));
  if (currentEpoch() === epoch) useEditor.getState().setSnap(snap, false);
}

/** Puts a song in place of the silence the open video plays instead, as one undo step. */
export async function bringBackSong(assetId: string) {
  const epoch = currentEpoch();
  if (!epoch) return;
  const snap = await api.bringBackSong(assetId, epoch);
  if (currentEpoch() === epoch) useEditor.getState().setSnap(snap);
}

export const forgetLeft = () => set({ left: [] });

/** Teams the person is leaving or closing here, which nobody has to tell them about. */
const leaving = new Set<string>();

export const expectLeft = (team: string, on: boolean) => void (on ? leaving.add(team) : leaving.delete(team));

void listen<TeamsView>("teams-changed", (e) => {
  came++;
  take(e.payload);
});
void listen<Team[]>("teams-left", (e) => set((s) => ({ left: [...s.left, ...e.payload.filter(({ id }) => !leaving.has(id))] })));
void listen("team-style-changed", () => {
  for (const team of Object.keys(get().styles)) void loadTeamStyle(team);
});
void loadTeams();
