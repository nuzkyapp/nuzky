import type { useRouter } from 'expo-router';
import { Alert } from 'react-native';
import { useEffect } from 'react';
import { create } from 'zustand';

import type { MissingSong } from '../../../src/lib/types';
import { fail, useEngine } from '../engine';
import { bringBackSong, missingSongs } from '../teams';
import type { Clip, Project } from '../types';
import { select } from './state';

type Router = ReturnType<typeof useRouter>;

const NONE: MissingSong[] = [];

/** The songs from YouTube the open project has only silence in place of, as only a computer downloads them. */
const useSongs = create<{ epoch?: string; songs: MissingSong[]; reminded: string | null }>(() => ({ songs: NONE, reminded: null }));

const looksSilent = (project: Project) => project.assets.filter((a) => /youtube-[\w-]{11}-silent/.test(a.path)).map((a) => a.id);

/** Asks the engine only for a project with such a silence, again whenever its files change. */
export function useMissingSongs(): MissingSong[] {
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const silent = useEngine((s) => (s.snapshot ? looksSilent(s.snapshot.project).join() : ''));
  useEffect(() => {
    if (!epoch || !silent) return useSongs.setState({ epoch, songs: NONE });
    let live = true;
    missingSongs().then(
      (songs) => live && useSongs.setState({ epoch, songs }),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [epoch, silent]);
  return useSongs((s) => (s.epoch === epoch ? s.songs : NONE));
}

const plays = (clip: Clip, song: MissingSong) => clip.content.type === 'media' && clip.content.assetId === song.assetId;

/** The song a clip is silent instead of, or null. */
export const useSilentSong = (clip: Clip | undefined) => useSongs((s) => (clip ? (s.songs.find((song) => plays(clip, song)) ?? null) : null));

/** The missing songs that are on the timeline: silence nobody plays needs no word. */
export const heardSongs = (project: Project, songs: MissingSong[]) =>
  songs.filter((song) => project.tracks.some((t) => t.clips.some((c) => plays(c, song))));

/** Opens the sounds to choose another song in place of `missing`, or of the first silence of the project. */
export async function changeSong(router: Router, missing?: MissingSong) {
  const project = useEngine.getState().snapshot?.project;
  if (!project) return;
  const songs = missing ? [missing] : await missingSongs();
  for (const track of project.tracks)
    for (const clip of track.clips)
      if (songs.some((song) => plays(clip, song))) {
        select({ trackId: track.id, clipId: clip.id });
        return router.push({ pathname: '/sounds', params: { as: 'replace' } });
      }
  router.push('/sounds');
}

export const bringBack = (song: MissingSong) => bringBackSong(song.assetId).catch(fail);

/** Says once per project that a song is silent before it is exported; goes on with `go`. */
export function remindSong(project: Project, songs: MissingSong[], router: Router, go: () => void) {
  const epoch = useEngine.getState().snapshot?.sessionEpoch ?? null;
  const heard = heardSongs(project, songs);
  if (heard.length === 0 || useSongs.getState().reminded === epoch) return go();
  useSongs.setState({ reminded: epoch });
  const [{ title }] = heard;
  Alert.alert(
    heard.length === 1 ? `${title} is silent on the phone` : `${heard.length} songs are silent on the phone`,
    `${heard.length === 1 ? 'It is' : 'They are'} from YouTube, so the video has silence there. Choose other music, or export it in Nuzky on your computer.`,
    [
      { text: 'Choose other music', isPreferred: true, onPress: () => void changeSong(router).catch(fail) },
      { text: 'Export anyway', onPress: go },
      { text: 'Cancel', style: 'cancel' },
    ],
  );
}
