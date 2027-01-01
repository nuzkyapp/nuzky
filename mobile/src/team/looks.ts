import { useEffect, useMemo, useState } from 'react';

import type { LutInfo } from '../../../src/lib/looks';
import type { CaptionPreset, Team, TeamEntry } from '../../../src/lib/types';
import { useEngine } from '../engine';
import { otherFontVersions, projectTeam, teams, useTeams } from '../teams';
import { useTeamItems } from './parts';

const NONE: TeamEntry[] = [];

/** The team the open video is for, while the person is in it, with what it shares. */
export function useVideoTeam(): { team: Team | null; items: TeamEntry[] } {
  const project = useEngine((s) => s.snapshot?.project);
  const team = useTeams((s) => projectTeam(s.view, project))?.team ?? null;
  return { team, items: useTeamItems(team?.id) ?? NONE };
}

type Shared<T> = { entry: TeamEntry; look: T };

/** The caption styles of the video's team, under the names it gives them. */
export function useTeamStyles(): { team: Team | null; styles: Shared<CaptionPreset>[] } {
  const { team, items } = useVideoTeam();
  const styles = useMemo(
    () =>
      items.flatMap((entry) => {
        const preset = entry.item.meta.preset as CaptionPreset | undefined;
        return entry.item.kind === 'caption-style' && preset?.style ? [{ entry, look: { ...preset, name: entry.item.name } }] : [];
      }),
    [items],
  );
  return { team, styles };
}

/** The filters, LUTs, of the video's team that are on this phone, each made ready for clips to name. */
export function useTeamLuts(): { team: Team | null; luts: Shared<LutInfo>[] } {
  const { team, items } = useVideoTeam();
  const [luts, setLuts] = useState<Shared<LutInfo>[]>([]);
  const id = team?.id;
  useEffect(() => {
    if (!id) return setLuts([]);
    let live = true;
    const here = items.filter(({ item, file }) => item.kind === 'lut' && file === 'here');
    void Promise.all(
      here.map((entry) =>
        teams.readyItem(id, entry.item.id).then(
          (ready) => (ready.kind === 'lut' ? [{ entry, look: { ...ready.lut, name: entry.item.name } }] : []),
          () => [],
        ),
      ),
    ).then((all) => live && setLuts(all.flat()));
    return () => {
      live = false;
    };
  }, [id, items]);
  return { team, luts };
}

/** The font families of the video's team, those the person put on the phone themselves, and those of which the phone keeps
 * another version than the team has. */
export function useFontOwners(): { team: Team | null; shared: string[]; own: string[]; others: string[] } {
  const { team, items } = useVideoTeam();
  const [own, setOwn] = useState<string[]>([]);
  const [others, setOthers] = useState<string[]>([]);
  const shared = useMemo(() => [...new Set(items.flatMap(({ item }) => (item.kind === 'font' ? [String(item.meta.family)] : [])))], [items]);
  const id = team?.id;
  useEffect(() => {
    if (!id) return;
    let live = true;
    teams.fontChoices().then(
      (all) => live && setOwn(all.map((font) => font.family)),
      () => {},
    );
    otherFontVersions().then(
      (all) => live && setOthers(all),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [id, shared]);
  const mine = useMemo(() => own.filter((family) => !shared.includes(family)), [own, shared]);
  return { team, shared, own: mine, others };
}
