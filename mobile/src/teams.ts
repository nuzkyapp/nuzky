import { router } from 'expo-router';
import { create } from 'zustand';

import type {
  MissingSong,
  OwnStyle,
  OwnStyleRule,
  ShareChoices,
  SharePlan,
  SongSetup,
  Team,
  TeamAdded,
  TeamEntry,
  TeamFontChoice,
  TeamItemKind,
  TeamPeople,
  TeamReady,
  TeamRevision,
  TeamRole,
  TeamStorage,
  TeamStyle,
  TeamStyleAction,
  TeamSuggestion,
  TeamsView,
  TeamView,
  TemplateInfo,
  SoundKind,
} from '../../src/lib/types';
import { call, listen } from '../modules/nuzky-engine';
import { acceptLate, acceptSnapshot, loadProjects, message, openProject, playhead, result, sessionEpoch, useEngine } from './engine';
import { say } from './Messages';
import { setSettings, useSettings } from './settings';
import { closed } from './team/words';
import type { HomeProject, Snapshot } from './types';

/**
 * The teams of the account signed in, as this phone knows them, also without the internet. The engine syncs them by
 * itself while Nuzky is in front and tells every change; a project says which team it is for in `Project.team`.
 */
type Teams = {
  /** Null until the engine answers. */
  view: TeamsView | null;
  /** What each team shares, once `loadTeamItems` asked for it, kept fresh from then on. */
  items: Record<string, TeamEntry[]>;
  /** The style of each team, once `loadTeamStyle` asked for it, kept fresh from then on. */
  styles: Record<string, TeamStyle>;
  error: string | null;
};

export const useTeams = create<Teams>(() => ({ view: null, items: {}, styles: {}, error: null }));

const set = useTeams.setState;
const get = useTeams.getState;

export const teamOf = (view: TeamsView | null, id: string | null | undefined): TeamView | null => view?.teams.find(({ team }) => team.id === id) ?? null;

/** The team a video is for while the account is in it; a video of a team one left counts as personal. */
export const projectTeam = (view: TeamsView | null, project: { team?: { id: string } | null } | null | undefined) => teamOf(view, project?.team?.id);

/** Whether the account has teams at all: an account server from before them offers none. */
export const useTeamsOffered = () => useTeams((s) => !!s.view?.account && (s.view.asked || s.view.teams.length > 0));

/** Nobody without a team sees anything of teams but New team under Account. */
export const useHasTeams = () => useTeams((s) => !!s.view && s.view.teams.length > 0);

/** The team the home screen shows and new projects belong to; null for the personal ones. */
export function useShownTeam(): TeamView | null {
  const shown = useSettings((s) => s.shownTeam);
  return useTeams((s) => teamOf(s.view, shown));
}

export function showTeam(id: string | null) {
  setSettings({ shownTeam: teamOf(get().view, id)?.team.id ?? null });
}

/** Where a new project is made: the team shown now, or none. `createProject` takes it. */
export function inShownTeam(): { account: string; team: string } | null {
  const { view } = get();
  const team = teamOf(view, useSettings.getState().shownTeam)?.team.id;
  return view?.account && team ? { account: view.account, team } : null;
}

/** Whether the home screen lists the project while it shows the team, or the personal ones for null. A video of a team one left is personal. */
export const listedIn = (project: Pick<HomeProject, 'team' | 'teamLeft'>, shown: string | null) =>
  shown ? project.team?.id === shown && !project.teamLeft : !project.team || project.teamLeft;

function take(view: TeamsView) {
  const before = get().view;
  const switched = before?.account !== view.account;
  const still = <T,>(of: Record<string, T>): Record<string, T> => (switched ? {} : Object.fromEntries(Object.entries(of).filter(([team]) => teamOf(view, team))));
  const items = still(get().items);
  set({ view, items, styles: still(get().styles) });
  for (const team of Object.keys(items)) void loadTeamItems(team);
  const ids = (of: TeamsView | null) => (of?.teams ?? []).map(({ team }) => team.id).join();
  // Which team a project belongs to on Home depends on the teams one is in.
  if (ids(before) !== ids(view) && useEngine.getState().projects) loadProjects().catch(() => {});
  tellJoined(view);
  if (before && !switched) tellProposed(before, view);
}

/** Shows Home, whatever screen is open, with a team's projects. */
export function goToTeam(id: string) {
  showTeam(id);
  if (router.canDismiss()) router.dismissAll();
  router.navigate('/');
}

/** A team is being made here, so nobody has to be told that they are in it. */
let making = false;

/** Tells about each team once, as an invitation is accepted in a browser and the team then comes by itself. */
function tellJoined({ teams }: TeamsView) {
  const { knownTeams } = useSettings.getState();
  const fresh = teams.map(({ team }) => team).filter((team) => !knownTeams.includes(team.id));
  if (fresh.length === 0) return;
  setSettings({ knownTeams: [...knownTeams, ...fresh.map((team) => team.id)] });
  if (making) return;
  const [{ id, name }] = fresh;
  say(`You're in ${closed(name)} Its things download by themselves.`, { label: 'Show it', run: () => goToTeam(id) });
}

function tellProposed(before: TeamsView, view: TeamsView) {
  const more = view.teams.find((now) => now.proposals > (teamOf(before, now.team.id)?.proposals ?? now.proposals));
  if (!more) return;
  const { id, name } = more.team;
  say(`AI suggests a change of the style of ${closed(name)}`, { label: 'Review', run: () => router.push({ pathname: '/team-style', params: { team: id } }) });
}

/** Counts the views that came, so an answer older than an event is dropped. */
let came = 0;

export async function loadTeams() {
  const since = came;
  try {
    const view = await result<TeamsView>('teamsView');
    if (since === came) take(view);
  } catch (e) {
    set({ error: message(e) });
  }
}

/**
 * Runs a job of teams for the account shown now, which it names. An answer that comes once another account is signed in
 * is refused instead of being shown there.
 */
async function ask<T = void>(method: string, args: object = {}): Promise<T> {
  const account = get().view?.account;
  if (!account) throw new Error('SIGNED_OUT: nobody is signed in');
  const answer = await result<T>(method, { account, ...args });
  if (get().view?.account !== account) throw new Error('ACCOUNT_CHANGED: You signed out or into another account meanwhile.');
  return answer;
}

const loading = new Map<string, boolean>();

/** Reads what a team shares, the trash left out; from then on every change arrives by itself. */
export async function loadTeamItems(team: string): Promise<void> {
  // Asked again while it reads: once more after it, however often.
  if (loading.has(team)) return void loading.set(team, true);
  loading.set(team, false);
  try {
    const items = await teams.items(team, null, false);
    if (teamOf(get().view, team)) set((s) => ({ items: { ...s.items, [team]: items }, error: null }));
  } catch (e) {
    if (!/(ACCOUNT_CHANGED|NOT_IN_TEAM):/.test(String(e))) set({ error: message(e) });
  } finally {
    const again = loading.get(team);
    loading.delete(team);
    if (again) void loadTeamItems(team);
  }
}

/** Reads a team's style with what agents propose; from then on every change arrives by itself. */
export async function loadTeamStyle(team: string) {
  try {
    const style = await ask<TeamStyle>('teamStyle', { team });
    if (teamOf(get().view, team)) set((s) => ({ styles: { ...s.styles, [team]: style }, error: null }));
  } catch (e) {
    if (!/(ACCOUNT_CHANGED|NOT_IN_TEAM):/.test(String(e))) set({ error: message(e) });
  }
}

/** One change of a team's style by the person; rejects with why it did not happen. */
export async function changeTeamStyle(team: string, action: TeamStyleAction) {
  const style = await ask<TeamStyle>('teamStyleAct', { team, action });
  if (teamOf(get().view, team)) set((s) => ({ styles: { ...s.styles, [team]: style } }));
}

/** What of the person's own style can go to a team, exactly as it would, and giving a team those rules of it they chose. */
export const ownStyle = () => result<OwnStyle>('teamOwnStyle');
export const shareOwnStyle = (team: string, rules: OwnStyleRule[]) => changeTeamStyle(team, { type: 'share', rules });

/** What a person does with teams; `src/lib/api.ts` says more of each. All reject with why it did not work. */
export const teams = {
  syncNow: () => call<void>('teamsSyncNow'),
  create: async (name: string) => {
    making = true;
    try {
      const team = await ask<Team>('teamCreate', { name });
      await loadTeams();
      return team;
    } finally {
      making = false;
    }
  },
  rename: (team: string, name: string) => ask<TeamsView>('teamRename', { team, name }),
  delete: (team: string) => ask<TeamsView>('teamDelete', { team }),
  leave: (team: string) => ask<TeamsView>('teamLeave', { team }),
  people: (team: string) => ask<TeamPeople>('teamPeople', { team }),
  setRole: (team: string, member: string, role: TeamRole) => ask<TeamPeople>('teamSetRole', { team, member, role }),
  removeMember: (team: string, member: string) => ask<TeamPeople>('teamRemoveMember', { team, member }),
  invite: (team: string, email: string) => ask<TeamPeople>('teamInvite', { team, email }),
  withdrawInvite: (team: string, invite: string) => ask<TeamPeople>('teamWithdrawInvite', { team, invite }),
  report: (team: string, item: string | null, reason: string) => ask('teamReport', { team, item, reason }),
  items: (team: string, kind: TeamItemKind | null, trashed: boolean) => ask<TeamEntry[]>('teamItems', { team, kind, trashed }),
  storage: (team: string) => ask<TeamStorage>('teamStorage', { team }),
  /** The path of the picture of an image or a template. */
  picture: (team: string, item: string) => ask<string | null>('teamPicture', { team, item }),
  /** The path of a sound, which `playSound` plays. */
  soundFile: (team: string, item: string) => ask<string>('teamSoundFile', { team, item }),
  addFiles: (team: string, kind: TeamItemKind, paths: string[], rights: boolean, role: SoundKind | null = null) => ask<TeamAdded>('teamAddFiles', { team, kind, paths, rights, role }),
  addSong: (team: string, link: string, rights: boolean) => ask<string>('teamAddSong', { team, link, rights }),
  suggestions: (team: string) => ask<TeamSuggestion[]>('teamSuggestions', { team }),
  addOwn: (team: string, ids: string[], rights: boolean, replace = false) => ask<TeamAdded>('teamAddOwn', { team, ids, rights, replace }),
  renameItem: (team: string, item: string, name: string) => ask('teamRenameItem', { team, item, name }),
  trashItems: (team: string, items: string[], away: boolean) => ask('teamTrashItems', { team, items, away }),
  purgeItem: (team: string, item: string) => ask('teamPurgeItem', { team, item }),
  emptyTrash: (team: string) => ask('teamEmptyTrash', { team }),
  history: (team: string, item: string) => ask<TeamRevision[]>('teamItemHistory', { team, item }),
  revertItem: (team: string, item: string, revision: number) => ask('teamRevertItem', { team, item, revision }),
  retry: (team: string) => ask('teamRetry', { team }),
  discardChange: (team: string, item: string) => ask('teamDiscardChange', { team, item }),
  /** The font families the person put on this phone themselves. */
  fontChoices: () => result<TeamFontChoice[]>('teamFontChoices'),
  /** The team's templates with ids `team:<item>`; `newFromTeamTemplate` takes the bare item. */
  templates: (team: string) => ask<TemplateInfo[]>('teamTemplates', { team }),
  sharePlan: (team: string, id: string, choices: ShareChoices) => ask<SharePlan>('teamSharePlan', { team, id, choices }),
  shareTemplate: (team: string, id: string, choices: ShareChoices, rights: boolean, replace = false) => ask<string>('teamShareTemplate', { team, id, choices, rights, replace }),
  readyItem: (team: string, item: string) => ask<TeamReady>('teamReadyItem', { team, item }),
};

/** Puts an image or a sound of a team in the open project as one undo step: at `startUs`, or in the clip in place of what
 * it plays. Resolves with the project after it, or null when another one is open by then. */
export async function putInVideo(team: string, item: string, { clipId, startUs = playhead() }: { clipId?: string; startUs?: number } = {}) {
  const after = await ask<Snapshot>('teamUseItem', { team, item, startUs, clipId, epoch: sessionEpoch() });
  return acceptLate(after) ? after : null;
}

/** Makes a project from a template of the team and opens it, its shots empty. */
export async function newFromTeamTemplate(team: string, item: string) {
  await openProject(await ask<string>('teamNewProject', { team, item }));
}

/**
 * Makes the open video one of a team, or a personal one with null, which is no undo step. Resolves with the team it was
 * in before, for the Undo of the message, or `undefined` when nothing changed.
 */
export async function moveVideo(team: string | null): Promise<string | null | undefined> {
  const { snapshot } = useEngine.getState();
  const before = snapshot?.project.team?.id ?? null;
  if (!snapshot || before === team) return undefined;
  acceptSnapshot(await call<Snapshot>('setProjectTeam', { account: get().view?.account, team, epoch: snapshot.sessionEpoch }));
  return before;
}

/** The songs of the open project with silence in their place; `here` ones come back without a computer. */
export const missingSongs = () => call<MissingSong[]>('missingSongs', { epoch: sessionEpoch() });
export const songSetup = () => result<SongSetup>('songSetup');

/** Puts a song this phone has in place of its silence as one undo step; the others come only on a computer (SONG_ON_COMPUTER). */
export async function bringBackSong(assetId: string) {
  acceptLate(await result<Snapshot>('bringBackSong', { assetId, epoch: sessionEpoch() }));
}

/** The fonts of the open project of which this phone keeps another version than its team's. */
export const otherFontVersions = () => call<string[]>('otherFontVersions', { epoch: sessionEpoch() });

/** Somebody took the person out, or the team was closed: it stays on screen until read. */
function tellLeft(teams: Team[]) {
  const names = teams.map((team) => team.name).join(' and ');
  if (!names) return;
  const them = teams.length === 1 ? 'it' : 'them';
  setSettings({ knownTeams: useSettings.getState().knownTeams.filter((id) => !teams.some((team) => team.id === id)) });
  useEngine.setState({
    info: `You're no longer in ${closed(names)} Your videos for ${them} are with your personal ones and still open and export.`,
    offer: null,
    infoStays: true,
  });
}

listen((kind, value) => {
  if (kind === 'teams') {
    came++;
    take(value);
  } else if (kind === 'teamStyleChanged') {
    for (const team of Object.keys(get().styles)) void loadTeamStyle(team);
  } else if (kind === 'teamsLeft') tellLeft(value);
});
