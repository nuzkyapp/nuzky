import { useEffect } from 'react';
import { create } from 'zustand';

import type { TeamEntry, TemplateInfo } from '../../../src/lib/types';
import { fail, openProject, result } from '../engine';
import { discardProject } from '../library';
import { inShownTeam, teams } from '../teams';

type Templates = {
  /** The person's own templates, then those made by Nuzky; null until read. */
  own: TemplateInfo[] | null;
  /** What each team's templates hold, by team. */
  of: Record<string, TemplateInfo[]>;
  /** The picture of each card, by the template's id and version; null for one that cannot be drawn. */
  posters: Record<string, string | null>;
};

export const useTemplates = create<Templates>(() => ({ own: null, of: {}, posters: {} }));
const set = useTemplates.setState;

/** The item of a team a template's id names. */
export const itemOf = ({ id }: Pick<TemplateInfo, 'id'>) => id.replace(/^team:/, '');

/** Reads the person's own templates and Nuzky's again, as after one was saved, renamed or deleted. */
export const loadOwnTemplates = () =>
  result<TemplateInfo[]>('templates')
    .then((now) => set({ own: now }))
    .catch(fail);

export function useOwnTemplates() {
  const own = useTemplates((s) => s.own);
  useEffect(() => void loadOwnTemplates(), []);
  return own;
}

/** The templates of a team, read again whenever the items of the team that are templates change. */
export function useTeamTemplates(team: string | undefined, items: TeamEntry[] | null) {
  const key = items?.flatMap(({ item, file }) => (item.kind === 'template' ? [`${item.id} ${item.name} ${item.revision} ${item.updatedAt} ${file}`] : [])).join();
  useEffect(() => {
    if (!team || key === undefined) return;
    let live = true;
    teams.templates(team).then(
      (now) => live && set((s) => ({ of: { ...s.of, [team]: now } })),
      (e) => live && !/(ACCOUNT_CHANGED|NOT_IN_TEAM):/.test(String(e)) && fail(e),
    );
    return () => {
      live = false;
    };
  }, [team, key]);
  return useTemplates((s) => (team ? s.of[team] : undefined)) ?? null;
}

const drawing = new Set<string>();

/** The picture of a template's card: undefined until it is drawn, null when it cannot be. */
export function usePoster(template: TemplateInfo) {
  const { id, team } = template;
  const key = `${template.id} ${template.modifiedMs} ${template.error === null}`;
  const poster = useTemplates((s) => s.posters[key]);
  useEffect(() => {
    if (useTemplates.getState().posters[key] !== undefined || drawing.has(key)) return;
    drawing.add(key);
    const drawn = team
      ? teams.picture(team, itemOf({ id })).then((path) => path && `file://${path}`)
      : result<string | null>('templatePoster', { id });
    drawn
      .catch(() => null)
      .then((uri) => set((s) => ({ posters: { ...s.posters, [key]: uri } })))
      .finally(() => drawing.delete(key));
  }, [key, id, team]);
  return poster;
}

/** What this phone lacks for a template beside its songs, which are told where they can be changed. */
export const lacking = ({ missing }: TemplateInfo) =>
  missing.filter((line) => !line.startsWith('The song “')).map((line) => line.replace('this computer', 'this phone').replace('in Filters', 'in Adjust, LUTs'));

/**
 * Makes a project from the template and opens it, its shots empty: one of the template's team, else of the one shown.
 * Resolves with its path, or null when it was no longer `wanted` once it was there.
 */
export async function startFrom(template: TemplateInfo, wanted: () => boolean): Promise<string | null> {
  const path = template.team ? await teams.newProject(template.team, itemOf(template)) : await result<string>('templateNewProject', { id: template.id, ...inShownTeam() });
  if (wanted()) await openProject(path);
  if (wanted()) return path;
  await discardProject(path);
  return null;
}
