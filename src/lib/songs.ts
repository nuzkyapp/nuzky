import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { loadDownloaded, useSounds } from "./sounds";
import { aiLocked, currentEpoch, showError, useEditor, whenIdle } from "./store";
import { bringBackSong } from "./teams";
import type { Asset, Project, SongSetup } from "./types";

const SILENT = /^youtube-([\w-]{11})-silent\.\w+$/;

/** The YouTube video whose song the sound only keeps the place of with silence, or null (`songs::missing` in crates/mcp). */
export const silentSong = (asset: Asset | undefined): string | null => (asset?.kind === "audio" ? (SILENT.exec(asset.path.split(/[\\/]/).pop() ?? "")?.[1] ?? null) : null);

/** The songs the timeline plays as silence, each with its first clip, in the order they come. */
export function silentClips(project: Project) {
  const silent = new Map(project.assets.filter(silentSong).map((asset) => [asset.id, asset]));
  if (silent.size === 0) return [];
  const clips = project.tracks.filter((track) => !track.hidden).flatMap((track) => track.clips);
  const seen = new Set<string>();
  return clips
    .sort((a, b) => a.startUs - b.startUs)
    .flatMap((clip) => {
      const asset = clip.content.type === "media" && clip.content.volume > 0 ? silent.get(clip.content.assetId) : undefined;
      if (!asset || seen.has(asset.id)) return [];
      seen.add(asset.id);
      return [{ clip, asset }];
    });
}

type State = {
  /** The question before the first song downloads: whose the rights are, and the tool that downloads it. */
  asked: { setup: SongSetup; title: string; run: () => Promise<void>; installing: boolean; error: string | null } | null;
  /** The silent asset whose song is on its way. */
  coming: string | null;
  /** Why the song of a silent asset did not come. `gone`: YouTube no longer has it. */
  failed: Record<string, { text: string; gone: boolean }>;
};

export const useSongs = create<State>(() => ({ asked: null, coming: null, failed: {} }));
const set = useSongs.setState;

/** Runs what downloads a song from YouTube, after the one question about the rights and yt-dlp where it is due. */
export async function withSong(title: string, run: () => Promise<void>) {
  try {
    const setup = await api.songSetup();
    if (setup.rights && setup.tool === "ready") return await run();
    set({ asked: { setup, title, run, installing: false, error: null } });
  } catch (e) {
    showError(e);
  }
}

/** Answers that question: agreeing notes the rights and downloads yt-dlp when it is missing, then goes on with the song. */
export async function answerSong(agree: boolean) {
  const { asked } = useSongs.getState();
  if (!asked) return;
  if (!agree) {
    if (asked.installing) void api.soundCancel("yt-dlp");
    return set({ asked: null });
  }
  if (asked.installing) return;
  const still = () => useSongs.getState().asked?.run === asked.run;
  try {
    if (!asked.setup.rights) await api.confirmYoutubeRights();
    if (asked.setup.tool === "download") {
      set({ asked: { ...asked, installing: true, error: null } });
      await api.installYtdlp();
    }
    if (!still()) return;
    set({ asked: null });
    await asked.run();
  } catch (e) {
    const text = errorText(e);
    if (still()) set({ asked: { ...asked, installing: false, error: text.startsWith("CANCELLED") ? null : plainError(text) } });
  } finally {
    useSounds.setState((s) => ({ progress: { ...s.progress, "yt-dlp": 0 } }));
  }
}

/** Puts the song back in place of its silence, with every clip as it was. */
export async function downloadAgain(asset: Asset) {
  if (!silentSong(asset) || aiLocked() || useSongs.getState().coming) return;
  const epoch = currentEpoch();
  const bring = async () => {
    await whenIdle();
    if (currentEpoch() !== epoch) return;
    set((s) => ({ coming: asset.id, failed: Object.fromEntries(Object.entries(s.failed).filter(([id]) => id !== asset.id)) }));
    try {
      await bringBackSong(asset.id);
      void loadDownloaded();
    } catch (e) {
      const text = errorText(e);
      if (!text.startsWith("CANCELLED") && currentEpoch() === epoch) set((s) => ({ failed: { ...s.failed, [asset.id]: { text: plainError(text), gone: text.startsWith("SOUND_UNAVAILABLE") } } }));
    } finally {
      set({ coming: null });
      useSounds.setState((s) => ({ progress: { ...s.progress, [asset.id]: 0 } }));
    }
  };
  try {
    const missing = epoch ? await api.missingSongs(epoch) : [];
    // This computer has it from another video, so there is nothing to ask.
    if (missing.find((song) => song.assetId === asset.id)?.here) return await bring();
  } catch (e) {
    return showError(e);
  }
  await withSong(asset.name, bring);
}

/** Opens Music to choose what plays in place of the sound of `clipId`; from the keyboard, the keys go on into its search. */
export function chooseInstead(clipId: string, name: string, keyboard: boolean) {
  useSounds.setState({ tab: "music", replacing: { clipId, name, epoch: currentEpoch() } });
  useEditor.setState({ panelTab: "audio", libraryOpen: true });
  if (keyboard) requestAnimationFrame(() => document.querySelector<HTMLElement>("#library-panel-audio input")?.focus());
}
