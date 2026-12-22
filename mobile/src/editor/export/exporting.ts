import { Directory, File } from 'expo-file-system';
import { requestPermissionsAsync } from 'expo-media-library/next';
import { Platform } from 'react-native';
import { create } from 'zustand';

import { changeOptions, defaultPart, partName, rememberOptions, startOptions, type SavedOptions } from '../../../../src/lib/exportOptions';
import { fileName as nameOf } from '../../../../src/lib/importText';
import type { ExportModels, ExportRequest, ThumbnailFormat, TimeRange, TimelineFormat } from '../../../../src/lib/types';
import { exportedPath } from '../../ai';
import { call, message, result, sessionEpoch, startJob, useEngine, waitJob } from '../../engine';
import { outOfSpace } from '../../errors';
import { fileName, fill, freeName, pickFolder } from '../../files';
import { say } from '../../Messages';
import { confirmCellular } from '../../models';
import { onCellular, setSettings, useSettings } from '../../settings';
import { gallery, time } from '../../theme';
import type { Job, Project } from '../../types';
import { exportFacts, post, saveToPhotos, type Exported } from '../ExportDone';
import type { Without } from '../looks';
import { useEditor } from '../state';
import { fileSize, freeSpace } from './size';

export type What = 'video' | 'audio' | 'recap' | 'timeline';

/** Why an export did not finish, as its notice says it. */
export type Stopped = { why: 'space' | 'failed'; title: string; text: string };

/** How many of a timeline's media files are copied. */
type Copying = { done: number; of: number };

type Exporting = {
  /** The export screen is open. */
  open: boolean;
  what: What;
  /** The settings of a video, with the remembered `.srt`, chapters and HDR also where this project cannot have them. */
  options: ExportRequest | null;
  /** Only this part goes into the file; null is the whole video. */
  part: TimeRange | null;
  /** The part Part starts with. */
  firstPart: TimeRange;
  /** A finger moves the part, so the settings around it hold still. */
  dragging: boolean;
  /** The AI run a recap shows, or null for everything cut since the import. */
  run: string | null;
  /** An export runs, from the press on Export until its file is saved. */
  busy: boolean;
  /** Its job, once the engine started it. */
  job: string | null;
  copying: Copying | null;
  stopped: Stopped | null;
  done: Exported | null;
  /** The cover the done screen exports beside the video. */
  cover: ThumbnailFormat | null;
};

const CLOSED: Omit<Exporting, 'busy' | 'job' | 'copying'> = {
  open: false,
  what: 'video',
  options: null,
  part: null,
  firstPart: { startUs: 0, endUs: 0 },
  dragging: false,
  run: null,
  stopped: null,
  done: null,
  cover: null,
};

export const useExporting = create<Exporting>(() => ({ ...CLOSED, busy: false, job: null, copying: null }));

const set = useExporting.setState;
const get = useExporting.getState;

/** What was chosen and made belongs to the project it was chosen for; an export that runs has its own copy and goes on. */
useEngine.subscribe((now, before) => {
  if (now.snapshot?.sessionEpoch !== before.snapshot?.sessionEpoch) set(CLOSED);
});

/** Whether the export screen or what it ended with covers the editor. */
export const useExportCovers = () => useExporting((s) => s.open || !!s.done || !!s.stopped);

const saved = (): SavedOptions => {
  const { exportResolution: resolution, exportOptions } = useSettings.getState();
  return { ...exportOptions, resolution };
};

/** Opens the export screen on the whole video, with the project's size and rate and what the last export chose. */
export function openExport() {
  const { snapshot, transport } = useEngine.getState();
  if (!snapshot) return;
  const { project } = snapshot;
  const { selection, picked } = useEditor.getState();
  const kept = saved();
  set({
    ...CLOSED,
    open: true,
    options: { ...startOptions(project.canvas, kept, null), srt: !!kept.srt, chapters: !!kept.chapters, hdr: !!kept.hdr },
    firstPart: defaultPart(project, picked ?? (selection ? [selection.clipId] : []), transport.tUs),
  });
  call('pause').catch(() => {});
}

export const closeExport = () => set({ open: false, stopped: null });

/** Changes the video's settings and remembers them for the next export. */
export function choose(patch: Partial<ExportRequest>) {
  const { options } = get();
  const canvas = useEngine.getState().snapshot?.project.canvas;
  if (!options || !canvas) return;
  const next = changeOptions(options, patch);
  set({ options: next });
  const { resolution: _, ...exportOptions } = rememberOptions(canvas, next, patch, saved());
  // Settings names the resolution exports start at, so only picking one changes it.
  setSettings({ exportOptions, ...(patch.resolution && { exportResolution: patch.resolution }) });
}

/** `name` without what would end a file's address or start a code in it. */
const plainAddress = (name: string) => name.replace(/[#?%]/g, ' ');

/** A new folder for one export, so the file in it, which other apps get, is named after the project alone. */
function newFolder() {
  const path = exportedPath(String(Date.now()));
  folderOf(path).create({ intermediates: true, idempotent: true });
  return path;
}

/** Why an export failed: a sentence, with a file's name in place of its path and FFmpeg's reasons in plain words. */
const reason = (error: string) =>
  message(error)
    .replace(/Cannot open .*\/([^/]+): No such file or directory$/, '$1 is missing. Find it again in Add media, then try again')
    .replace(/Cannot open .*\/([^/]+): Invalid data found when processing input$/, '$1 is damaged, so Nuzky cannot read it')
    .replace(/Cannot open .*\/([^/]+): /, 'Cannot open $1: ')
    .replace(/\.?$/, '.');

/** Tells how an export of the project `epoch` ended other than well, unless the user stopped it. */
function stop(error: string, epoch: string, job?: Job) {
  const closed = !!job && useEngine.getState().expired === job.id;
  if (job?.cancelled && !closed) return;
  if (epoch !== sessionEpoch()) return useEngine.setState({ error: message(error) });
  if (outOfSpace(error)) return set({ stopped: { why: 'space', title: 'Not enough space', text: message(error) } });
  if (!job && !get().copying) return set({ stopped: { why: 'failed', title: "The export didn't start", text: reason(error) } });
  const system = Platform.OS === 'ios' ? 'iOS' : 'Android';
  const text = closed
    ? `${system} closed Nuzky while it was saving. Your project is safe. Keep Nuzky open until the export finishes.`
    : `${reason(error)} Your project is safe.`;
  set({ stopped: { why: 'failed', title: 'Export stopped', text } });
}

let last = () => {};

/** Starts the export again that a notice says did not finish. */
export const tryAgain = () => last();

/** Runs one export at a time; what stops it is told in a notice. */
async function alone(work: (project: Project, epoch: string) => Promise<void>) {
  const snapshot = useEngine.getState().snapshot;
  if (get().busy || !snapshot) return;
  last = () => alone(work);
  set({ busy: true, job: null, copying: null, stopped: null });
  try {
    await work(snapshot.project, snapshot.sessionEpoch);
  } catch (e) {
    stop(String(e instanceof Error ? e.message : e), snapshot.sessionEpoch);
  } finally {
    set({ busy: false, job: null, copying: null });
  }
}

/** Runs the export `method` and resolves with its result, or null when it did not finish. */
async function run<T>(method: string, args: object, epoch: string): Promise<T | null> {
  const id = await startJob(method, { ...args, epoch });
  set({ job: id });
  const job = await waitJob(id);
  if (!job.error) return job.result;
  stop(job.error, epoch, job);
  return null;
}

/** Asks for Photos before the export, not after minutes of it; a refusal only leaves the file out of Photos. */
async function askPhotos() {
  if (useSettings.getState().saveToAlbum) await requestPermissionsAsync(true).catch(() => {});
}

/** Over mobile data the user agrees to the models an export downloads first. */
async function allowModels(name: string, epoch: string) {
  if (!(await onCellular())) return true;
  const { models } = await result<{ models: ExportModels }>('exportOffers', { name, epoch });
  return models.sizeMb === 0 || confirmCellular(models.sizeMb * 1e6);
}

type Written = {
  path: string;
  bytes: number;
  durationUs: number;
  width: number;
  height: number;
  fps: number;
  codec: string | null;
  without: Without;
  beside: string[];
};

/** Shows a finished file, saved to Photos first when the settings say so and it is no sound; a video with the project's cover. */
async function finish(file: Exported, project: Project, epoch: string, kind: 'video' | 'sound' | 'recap') {
  const kept = kind === 'sound' ? {} : await saveToPhotos(file.path);
  if (epoch !== sessionEpoch()) {
    if (kept.photo) say(`${project.name} is saved to ${gallery}.`);
    return;
  }
  const extras = kind === 'video' ? call<Pick<Exporting, 'cover'>>('exportExtras') : null;
  const cover = (await extras?.catch(() => null))?.cover ?? null;
  if (epoch === sessionEpoch()) set({ open: false, done: { ...file, ...kept }, cover });
}

/** The shape of the card that plays the sound alone. */
const SOUND_CARD = 1.6;

/** Exports the video, or its sound alone in `sound`'s format, with `request`. */
export const exportFile = (request: ExportRequest, sound: string | null) =>
  alone(async (project, epoch) => {
    const name = partName(fileName(project.name), request.range ?? null);
    if (!sound) {
      if (!(await allowModels(name, epoch))) return;
      await askPhotos();
    }
    const path = `${newFolder()}/${plainAddress(name)}.${sound ?? 'mp4'}`;
    const made = await run<Written>('export', { path, options: request }, epoch);
    if (!made) return;
    const { width, height, durationUs, fps, codec, bytes, without, beside } = made;
    const meta = codec
      ? exportFacts(width, height, durationUs, fps, codec, bytes)
      : [sound?.toUpperCase(), time(durationUs), fileSize(bytes, 1)].join('  ·  ');
    await finish(
      { path: made.path, without, beside, meta, aspect: codec ? width / height : SOUND_CARD, durationUs, whole: !request.range },
      project,
      epoch,
      sound ? 'sound' : 'video',
    );
  });

export const exportRecap = () =>
  alone(async (project, epoch) => {
    await askPhotos();
    const { recapEndCard: endCard } = useSettings.getState();
    const args = { path: `${newFolder()}/${plainAddress(fileName(project.name))} recap.mp4`, runId: get().run, endCard };
    const made = await run<Pick<Written, 'path' | 'bytes' | 'durationUs'>>('exportRecap', args, epoch);
    if (!made) return;
    const { path, bytes, durationUs } = made;
    const meta = ['1080 × 1920', time(durationUs), fileSize(bytes, 1)].join('  ·  ');
    await finish({ path, meta, aspect: 9 / 16, durationUs }, project, epoch, 'recap');
  });

type TimelineFiles = { texts: string[]; media: { path: string; name: string }[]; mediaDir: string };

/** Android would add an extension of its own to a file whose type it knows by another. */
const ANY = 'application/octet-stream';
const fileOf = (path: string) => new File(encodeURI(`file://${path}`));
const folderOf = (path: string) => new Directory(encodeURI(`file://${path}`));

/** Writes the cut for another editor into a folder the user picks: the timeline, its captions and copies of its media. */
export const saveTimeline = (format: TimelineFormat, bytes: number) =>
  alone(async (project, epoch) => {
    const folder = await pickFolder();
    if (!folder) return;
    // On an iPhone a copy on the phone takes no room of its own; on Android it does.
    const free = Platform.OS === 'android' && folder.uri.includes('primary%3A') ? freeSpace() : null;
    if (free !== null && free < bytes) throw new Error(`NO_SPACE: ${bytes} ${free}`);
    const name = fileName(project.name);
    const dir = newFolder();
    const made = await run<TimelineFiles>('exportTimeline', { name, format, dir }, epoch);
    if (!made) return;
    set({ job: null, copying: { done: 0, of: made.media.length } });
    const target = folder.createDirectory(freeName(folder, name));
    try {
      for (const path of made.texts) await fill(target.createFile(nameOf(path), ANY), path);
      const media = target.createDirectory(made.mediaDir);
      for (const [i, file] of made.media.entries()) {
        if (!get().copying) break;
        await fill(media.createFile(file.name, ANY), file.path);
        if (get().copying) set({ copying: { done: i + 1, of: made.media.length } });
      }
      const captions = made.texts.length > 1 ? ', its captions' : '';
      if (get().copying) say(`Saved the timeline${captions} and its media to Files.`);
      else target.delete();
    } catch (e) {
      if (target.exists) target.delete();
      throw e;
    } finally {
      folderOf(dir).delete();
    }
  });

/** Hands the cut for another editor on as one file with its captions and media in it. */
export const shareTimeline = (format: TimelineFormat) =>
  alone(async (project, epoch) => {
    const name = fileName(project.name);
    const at = newFolder();
    // The other app names the file it gets after this one.
    const zip = `${at}/${plainAddress(name)}.zip`;
    const made = await run<TimelineFiles>('exportTimeline', { name, format, dir: `${at}/files`, zip }, epoch);
    if (!made || epoch !== sessionEpoch()) return;
    await post('more', { path: zip });
    // Android's share sheet says nothing of when the other app has read the file.
    if (Platform.OS === 'ios') folderOf(at).delete();
  });

/** Stops the running export. Copied media stops at the end of a file. */
export function stopExport() {
  const { job, copying } = get();
  if (copying) set({ copying: null });
  else if (job) call('cancel', { id: job }).catch((e) => useEngine.setState({ error: message(e) }));
}

/** Leaves the finished file, whose copy in Nuzky goes, back in the settings or in the editor. */
export function leaveDone(open: boolean) {
  const { done } = get();
  const folder = done && fileOf(done.path).parentDirectory;
  if (folder?.exists) folder.delete();
  set({ done: null, open });
}
