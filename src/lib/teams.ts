import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, errorText, plainError, type InTeam } from "./api";
import { stored } from "./stored";
import { currentEpoch, useEditor } from "./store";
import type { Project, ProjectTeam, Team, TeamEntry, TeamsView, TeamView } from "./types";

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
  /** Teams the account is no longer in, told by the window until `forgetLeft`. */
  left: Team[];
  error: string | null;
};

export const useTeams = create<Teams>(() => ({ view: null, shown: null, items: {}, left: [], error: null }));

const set = useTeams.setState;
const get = useTeams.getState;

const NOBODY = "Sign in to your Nuzky account first.";
const shownKey = (account: string) => `nuzky.team.${account}`;

export const teamOf = (view: TeamsView | null, id: string | null | undefined): TeamView | null => view?.teams.find(({ team }) => team.id === id) ?? null;

/** The team a video is for while the account is in it; a video of a team one left counts as personal. */
export const projectTeam = (project: Project | undefined) => (s: Teams) => teamOf(s.view, project?.team?.id);

/** Whether a project belongs to the personal ones: made for no team, or for one the account is not in. */
export const isPersonal = (project: { team: ProjectTeam | null; teamLeft: boolean }) => !project.team || project.teamLeft;

/** Whether the home screen lists the project while it shows `shown`. */
export const listedIn = (project: { team: ProjectTeam | null; teamLeft: boolean }, shown: string | null) => (shown ? project.team?.id === shown && !project.teamLeft : isPersonal(project));

/** Nobody without a team sees anything of teams but New team in Settings. */
export const hasTeams = (s: Teams) => !!s.view && s.view.teams.length > 0;

function take(view: TeamsView) {
  const before = get().view;
  const switched = before?.account !== view.account;
  const wanted = switched ? (view.account ? stored<string>(shownKey(view.account)) : null) : get().shown;
  const shown = teamOf(view, wanted)?.team.id ?? null;
  const items = switched ? {} : Object.fromEntries(Object.entries(get().items).filter(([team]) => teamOf(view, team)));
  set({ view, shown, items, ...(switched ? { left: [] } : {}) });
  for (const team of Object.keys(items)) void loadTeamItems(team);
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

export const forgetLeft = () => set({ left: [] });

void listen<TeamsView>("teams-changed", (e) => {
  came++;
  take(e.payload);
});
void listen<Team[]>("teams-left", (e) => set((s) => ({ left: [...s.left, ...e.payload] })));
void loadTeams();
