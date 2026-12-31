import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, errorText } from "./api";
import { copyText } from "./clipboard";
import { fileName } from "./importText";
import { offersSong } from "./nextMove";
import { aiLocked, currentEpoch, findClip, soundStartUs, useEditor } from "./store";
import { loadElevenLabs } from "./elevenlabs";
import type { Sound, SoundKind, SoundMaker } from "./types";

export type AudioTab = "project" | "music" | "effects";

export type Search = {
  query: string;
  sounds: Sound[];
  page: number;
  more: boolean;
  /** "Openverse" or "Freesound", once results came. */
  service: string | null;
  loading: boolean;
  error: string | null;
};

const EMPTY: Search = { query: "", sounds: [], page: 0, more: false, service: null, loading: false, error: null };

/** A pasted YouTube link and the video it points at, once looked up. */
export type Link = { url: string; sound: Sound | null; loading: boolean; error: string | null };

const NO_LINK: Link = { url: "", sound: null, loading: false, error: null };
const waitsForYtdlp = (link: Link) => !!link.error?.startsWith("YTDLP_");

/** What the user asks to have made: `closed` until they open it, `done` once it was made, so the new sound shows right under it. */
export type Draft = { state: "closed" | "open" | "done"; description: string; seconds: number };

export const MAKER_NAMES: Record<SoundMaker, string> = { chatgpt: "ChatGPT", openrouter: "OpenRouter", elevenlabs: "ElevenLabs" };

type State = {
  tab: AudioTab;
  builtIn: Sound[];
  /** Songs from YouTube links, sounds made by AI and the user's own, already in the sound library, from any project. */
  downloaded: Sound[];
  /** The user's own files being copied into the library. */
  importing: { key: number; kind: SoundKind; names: string[] }[];
  draft: Record<SoundKind, Draft>;
  /** Who makes sounds, as the user chose last; null before they did. */
  maker: SoundMaker | null;
  /** What is being made now, one sound at a time. */
  making: { kind: SoundKind; maker: SoundMaker; description: string; startedAt: number } | null;
  /** Why the last sound was not made. */
  makeError: { kind: SoundKind; maker: SoundMaker; text: string } | null;
  search: Record<SoundKind, Search>;
  /** The sound playing, or still loading to play. */
  preview: { id: string; loading: boolean } | null;
  /** Download progress of a sound being fetched, 0 to 1. */
  progress: Record<string, number>;
  /** Sounds being added to the timeline. */
  adding: string[];
  link: Link;
  /** The link waiting for the user to read, once, that the music's rights are theirs. */
  rightsFor: string | null;
  /** yt-dlp is downloading. */
  installing: boolean;
  /** The clip whose sound the next one added takes the place of. */
  replacing: { clipId: string; name: string; epoch: string | undefined } | null;
  /** Why the last yt-dlp download ended without it; `CANCELLED: …` when it was stopped. */
  installError: string | null;
};

const MAKER_KEY = "nuzky.soundMaker";
const savedMaker = () => {
  const saved = localStorage.getItem(MAKER_KEY);
  return saved === "chatgpt" || saved === "elevenlabs" ? saved : null;
};

export const useSounds = create<State>(() => ({
  tab: "project",
  builtIn: [],
  downloaded: [],
  importing: [],
  draft: { effect: { state: "closed", description: "", seconds: 5 }, music: { state: "closed", description: "", seconds: 30 } },
  maker: savedMaker(),
  making: null,
  makeError: null,
  search: { music: EMPTY, effect: EMPTY },
  preview: null,
  progress: {},
  adding: [],
  link: NO_LINK,
  rightsFor: null,
  installing: false,
  installError: null,
  replacing: null,
}));

export function useReplacing() {
  useSounds((s) => s.replacing);
  return useEditor((s) => (s.snap ? replacingNow() : null));
}

/** The clip whose sound is being replaced, while it is in the open project. */
export function replacingNow() {
  const { replacing } = useSounds.getState();
  const { snap } = useEditor.getState();
  return replacing && replacing.epoch === currentEpoch() && snap && findClip(snap.project, replacing.clipId) ? replacing : null;
}

let listening = false;
/** Download progress and finished previews come as events; the timeline starting to play stops a preview. */
function listenOnce() {
  if (listening) return;
  listening = true;
  listen<{ id: string; progress: number }>("sound-progress", (e) =>
    useSounds.setState((s) => ({ progress: { ...s.progress, [e.payload.id]: e.payload.progress } })),
  );
  listen<string>("sound-preview-ended", (e) => {
    if (useSounds.getState().preview?.id === e.payload) useSounds.setState({ preview: null });
  });
  useEditor.subscribe((s, prev) => {
    if (s.playing && !prev.playing && useSounds.getState().preview) stopPreview();
  });
}

export async function loadBuiltIn() {
  listenOnce();
  if (useSounds.getState().builtIn.length === 0) useSounds.setState({ builtIn: await api.soundLibrary() });
}

let reads = 0;
/** An answer that comes after a later read was asked for is dropped, as it may miss what was added since. */
export async function loadDownloaded() {
  const mine = ++reads;
  const downloaded = await api.soundDownloaded();
  if (mine === reads) useSounds.setState({ downloaded });
}

export const madeByAi = (sound: Sound) => /^(openai|openrouter|elevenlabs):/.test(sound.id);

export const isOwn = (sound: Sound) => sound.id.startsWith("own:");

let imports = 0;
/** Copies the user's sound files into the library, where they lead the user's own, to be played and added in every project. */
export async function importOwn(kind: SoundKind, paths: string[]) {
  const { toast } = useEditor.getState();
  const mine = { key: ++imports, kind, names: paths.map(fileName) };
  useSounds.setState((s) => ({ importing: [...s.importing, mine] }));
  try {
    const { failed } = await api.soundImport(paths, kind);
    await loadDownloaded();
    if (failed.length > 0) toast({ kind: "error", text: failed.join(" ") });
  } catch (e) {
    toast({ kind: "error", text: errorText(e) });
  } finally {
    useSounds.setState((s) => ({ importing: s.importing.filter((i) => i !== mine) }));
  }
}

/** Takes the user's own sound off the library at once; the toast's Undo puts it back. Projects that use it keep it. */
export async function removeOwn(sound: Sound) {
  const { toast } = useEditor.getState();
  const list = async (listed: boolean) => {
    try {
      await api.soundListOwn(sound.id, listed);
      await loadDownloaded();
      return true;
    } catch (e) {
      toast({ kind: "error", text: errorText(e) });
      return false;
    }
  };
  if (useSounds.getState().preview?.id === sound.id) stopPreview();
  if (await list(false)) toast({ kind: "info", text: `Removed ${sound.title} from your sounds. Videos that use it keep it.`, action: { label: "Undo", run: () => void list(true) } });
}

export function setDraft(kind: SoundKind, change: Partial<Draft>) {
  useSounds.setState((s) => ({ draft: { ...s.draft, [kind]: { ...s.draft[kind], ...change } } }));
}

export function pickMaker(maker: SoundMaker) {
  localStorage.setItem(MAKER_KEY, maker);
  useSounds.setState({ maker, makeError: null });
}

/** Whether the panel shows where a sound of this kind is made. */
const makerShown = (kind: SoundKind) => useEditor.getState().view === "editor" && !!document.querySelector(`[data-make-sound="${kind}"]`);

/** Has `maker` make what the draft describes; it then leads the sounds made by AI, to be played and added like any other. */
export async function makeSound(kind: SoundKind, maker: SoundMaker) {
  if (useSounds.getState().making) return;
  const { description: typed, seconds } = useSounds.getState().draft[kind];
  const description = typed.trim();
  const { toast } = useEditor.getState();
  useSounds.setState({ making: { kind, maker, description, startedAt: Date.now() }, makeError: null });
  try {
    const sound = await api.soundMake(maker, description, kind, seconds);
    useSounds.setState((s) => ({ downloaded: [sound, ...s.downloaded.filter((d) => d.id !== sound.id)] }));
    setDraft(kind, { state: "done" });
    if (!makerShown(kind)) toast({ kind: "success", text: `${MAKER_NAMES[maker]} made “${sound.title}”. Play it in the sound library.` });
  } catch (e) {
    const text = errorText(e);
    if (text.startsWith("CANCELLED")) return;
    useSounds.setState({ makeError: { kind, maker, text } });
    if (!makerShown(kind)) toast({ kind: "error", text: `${MAKER_NAMES[maker]} did not make “${description}”: ${text}` });
  } finally {
    useSounds.setState({ making: null });
    if (maker === "elevenlabs") void loadElevenLabs();
  }
}

const searches: Record<SoundKind, number> = { music: 0, effect: 0 };
const setSearch = (kind: SoundKind, next: Partial<Search>) => useSounds.setState((s) => ({ search: { ...s.search, [kind]: { ...s.search[kind], ...next } } }));

/** Page 1 replaces the results, a later page adds to them. An answer to an older search is dropped. */
export async function searchSounds(kind: SoundKind, query: string, page = 1) {
  const seq = ++searches[kind];
  const text = query.trim();
  if (!text) {
    setSearch(kind, { ...EMPTY, query });
    return;
  }
  setSearch(kind, { query, loading: true, error: null, ...(page === 1 ? { sounds: [], page: 0, more: false } : {}) });
  try {
    const found = await api.soundSearch(text, kind, page);
    if (seq !== searches[kind]) return;
    const before = page === 1 ? [] : useSounds.getState().search[kind].sounds;
    setSearch(kind, { sounds: [...before, ...found.sounds], page, more: found.more, service: found.service, loading: false });
  } catch (e) {
    if (seq === searches[kind]) setSearch(kind, { loading: false, error: errorText(e) });
  }
}

let links = 0;
let rightsRead = false;
/**
 * What the user asked of the linked song when their own yt-dlp could not get it, done once Nuzky has its own:
 * adding it where and in the project it was asked, else playing it.
 */
let afterYtdlp: { sound: Sound; add: { timeUs: number; epoch: string | undefined } | null } | null = null;

/** Looks up the video of a YouTube link; the first time, the user reads whose the music's rights are. */
export async function openLink(url: string) {
  const text = url.trim();
  const { link, adding, preview } = useSounds.getState();
  if (link.sound && text === link.url) return;
  // Another link takes the row and its Stop away, so its download stops with it; one from Get set up has no row here.
  if (useSounds.getState().installing && waitsForYtdlp(link)) api.soundCancel("yt-dlp");
  if (link.sound) {
    if (adding.includes(link.sound.id)) api.soundCancel(link.sound.id);
    if (preview?.id === link.sound.id) stopPreview();
  }
  const seq = ++links;
  if (!text) return useSounds.setState({ link: NO_LINK, rightsFor: null });
  useSounds.setState({ link: { ...NO_LINK, url: text, loading: true } });
  try {
    rightsRead ||= (await api.soundSettings()).youtubeRights;
    if (seq !== links) return;
    if (!rightsRead) return useSounds.setState({ link: { ...NO_LINK, url: text }, rightsFor: text });
    const sound = await api.soundLink(text);
    if (seq === links) useSounds.setState({ link: { ...NO_LINK, url: text, sound } });
  } catch (e) {
    if (seq === links) useSounds.setState({ link: { ...NO_LINK, url: text, error: errorText(e) } });
  }
}

/** Answers the notice about rights: agreeing looks the link up, Cancel leaves it unlooked. */
export async function answerRights(agree: boolean) {
  const url = useSounds.getState().rightsFor;
  useSounds.setState({ rightsFor: null });
  if (!agree || !url) return;
  try {
    rightsRead = (await api.confirmYoutubeRights()).youtubeRights;
    await openLink(url);
  } catch (e) {
    useSounds.setState({ link: { ...NO_LINK, url, error: errorText(e) } });
  }
}

/**
 * Downloads yt-dlp and looks a link waiting for it up again. Music's own download then plays or adds the song when
 * that is what failed; one from Get set up drops that request, as nobody there asked for the song. Stopped, the link
 * still offers the download.
 */
export async function installYtdlp(finishAsked: boolean) {
  if (useSounds.getState().installing) return;
  // Get set up can start this before the sound library ever opened.
  listenOnce();
  const { link: asked, installError } = useSounds.getState();
  // A link whose download of yt-dlp failed, as when GitHub could not be reached, still waits for yt-dlp.
  const waits = (link: Link) => waitsForYtdlp(link) || (link.url === asked.url && !!installError && asked.error === installError);
  useSounds.setState({ installing: true, installError: null });
  try {
    await api.installYtdlp();
    useSounds.setState({ installing: false });
    const next = finishAsked ? afterYtdlp : null;
    afterYtdlp = null;
    const { link } = useSounds.getState();
    if (waits(link)) await openLink(link.url);
    if (!next || useSounds.getState().link.sound?.id !== next.sound.id) return;
    if (!next.add) await togglePreview(next.sound);
    else if (next.add.epoch === currentEpoch()) await addSound(next.sound, next.add.timeUs);
  } catch (e) {
    const text = errorText(e);
    useSounds.setState((s) => ({ installing: false, installError: text, link: !text.startsWith("CANCELLED") && waits(s.link) ? { ...s.link, error: text } : s.link }));
  } finally {
    useSounds.setState((s) => ({ progress: { ...s.progress, "yt-dlp": 0 } }));
  }
}

/** When the user's own yt-dlp could not download the linked song, the link offers Nuzky's copy in its place. */
function offerOwnYtdlp(sound: Sound, text: string, add: { timeUs: number; epoch: string | undefined } | null) {
  const { link } = useSounds.getState();
  // A double click plays and adds at once; whichever fails second still counts, and adding wins.
  const offered = afterYtdlp?.sound.id === sound.id && !!link.error?.startsWith("YTDLP_OUTDATED");
  if (!text.startsWith("YTDLP_OUTDATED") || (link.sound?.id !== sound.id && !offered)) return false;
  if (!offered || add) afterYtdlp = { sound, add };
  useSounds.setState({ link: { ...NO_LINK, url: link.url, error: text } });
  return true;
}

export function stopPreview() {
  useSounds.setState({ preview: null });
  api.soundStop();
}

/** Plays the sound, or stops it when it is the one playing. The timeline pauses meanwhile. */
export async function togglePreview(sound: Sound) {
  if (useSounds.getState().preview?.id === sound.id) return stopPreview();
  await previewSound(sound.id, () => api.soundPreview(sound.id), (text) => offerOwnYtdlp(sound, text, null));
}

/** Plays the sound `play` starts under the name `id`, in the place of the one playing. `failed` may take care of a failure. */
export async function previewSound(id: string, play: () => Promise<unknown>, failed?: (text: string) => boolean) {
  listenOnce();
  const { playing, toast } = useEditor.getState();
  if (playing) await api.pause();
  useSounds.setState({ preview: { id, loading: true } });
  try {
    await play();
    if (useSounds.getState().preview?.id === id) useSounds.setState({ preview: { id, loading: false } });
  } catch (e) {
    const text = errorText(e);
    if (useSounds.getState().preview?.id !== id || text.startsWith("CANCELLED")) return;
    useSounds.setState({ preview: null });
    if (!failed?.(text)) toast({ kind: "error", text });
  }
}

/** Adds the sound at the playhead, or at `timeUs`, or in place of the one being replaced, downloading it first when needed. */
export async function addSound(sound: Sound, timeUs = soundStartUs()) {
  if (aiLocked() || useSounds.getState().adding.includes(sound.id)) return;
  const { setSnap, toast } = useEditor.getState();
  const epoch = currentEpoch();
  const replacing = replacingNow();
  useSounds.setState((s) => ({ adding: [...s.adding, sound.id] }));
  try {
    setSnap(await api.soundAdd(sound.id, timeUs, !replacing && sound.kind === "music" && offersSong(useEditor.getState().snap), epoch, replacing?.clipId));
    if (replacing) useSounds.setState({ replacing: null });
  } catch (e) {
    const text = errorText(e);
    if (!text.includes("CANCELLED") && !offerOwnYtdlp(sound, text, { timeUs, epoch })) toast({ kind: "error", text: `Could not add ${sound.title}: ${text}` });
  } finally {
    useSounds.setState((s) => ({ adding: s.adding.filter((id) => id !== sound.id), progress: { ...s.progress, [sound.id]: 0 } }));
  }
}

export async function copyCredits() {
  const { toast } = useEditor.getState();
  try {
    const text = await api.soundCredits(currentEpoch());
    if (!text) return toast({ kind: "info", text: "Nothing in the video needs credit." });
    await copyText(text, "The clipboard is not available. Export the video: its credits are saved beside it.");
    toast({ kind: "success", text: "Credits copied. Paste them into the video's description." });
  } catch (e) {
    toast({ kind: "error", text: errorText(e) });
  }
}
