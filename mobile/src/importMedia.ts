import { getDocumentAsync } from 'expo-document-picker';
import { Directory, File, Paths } from 'expo-file-system';
import { launchImageLibraryAsync, type ImagePickerAsset } from 'expo-image-picker';
import { Asset } from 'expo-media-library/next';
import { Platform } from 'react-native';

import { importMedia as copyIn, listen, pickMedia, stopImport } from '../modules/nuzky-engine';
import { call, localPath } from './engine';

/** A video or photo to copy into Nuzky's folder: one of the library by its id, a file a picker already copied for
 * Nuzky, or on Android a file of another app by its address. */
export type Source = { uri: string; name?: string | null; modified?: number | null };

export type Progress = { index: number; of: number; part: number };

/** An import that was stopped, which is no failure to tell. */
export class Stopped extends Error {
  constructor() {
    super('CANCELLED: stopped');
  }
}

const media = () => new Directory(Paths.document, 'nuzky', 'media');

const freshName = () => `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

/** A new folder of `media`, one for each file, so files of the same name do not meet. */
function freshFolder() {
  const folder = new Directory(media(), freshName());
  folder.create({ intermediates: true });
  return folder;
}

/** Moves a file a picker copied for Nuzky into a folder of its own in Nuzky's folder, under its own name, so the
 * project keeps working after Photos or Files change and the video is not stored twice. */
export async function keep(source: File, name: string, folder = freshFolder()) {
  const target = new File(folder, name.replace(/[/\\:]/g, '-'));
  await source.move(target);
  return localPath(target.uri);
}

/** Moves files an import made into the folder of the first, so a lost file's neighbours are found beside it by their
 * names; one whose name is taken there stays where it is. */
export async function together(paths: string[]): Promise<string[]> {
  const fileAt = (path: string) => new File(encodeURI(`file://${path}`));
  const [first, ...others] = paths;
  const moved = [first];
  for (const path of others) {
    const source = fileAt(path);
    const target = new File(fileAt(first).parentDirectory, source.name);
    if (!target.exists) await source.move(target);
    moved.push(target.exists && !fileAt(path).exists ? localPath(target.uri) : path);
  }
  return moved;
}

/** What a picked item is called. Android's photo picker names it by its number in the library, which knows the real name
 * and tells it where the user let Nuzky see the item. */
export async function pickedName({ fileName, type }: ImagePickerAsset): Promise<string | null | undefined> {
  const [, id, ending] = (Platform.OS === 'android' && /^(\d+)(\.\w+)$/.exec(fileName ?? '')) || [];
  if (!id) return fileName;
  const video = type === 'video';
  const item = new Asset(`content://media/external/${video ? 'video' : 'images'}/media/${id}`);
  return item.getFilename().catch(() => (video ? 'Video' : 'Photo') + ending);
}

const picked = (items: ImagePickerAsset[] | null) =>
  Promise.all((items ?? []).map(async (item) => ({ uri: item.uri, name: await pickedName(item) })));

const inLibrary = (uri: string) => uri.startsWith('ph://') || uri.startsWith('content://media/');

/** One import of several files, in order. The folders of library items are named by the item, so a video used in two
 * projects is stored once; `done` or `discard` ends it. */
export class Import {
  private token = `${Date.now()}${Math.random()}`;
  private stopped = false;
  private held: string[] = [];
  private made: Directory[] = [];

  /** Copies `sources` and answers their paths. Throws `Stopped` after `stop`. */
  async run(sources: Source[], onProgress: (progress: Progress) => void): Promise<string[]> {
    const paths: string[] = [];
    let at: Progress = { index: 0, of: sources.length, part: 0 };
    const hearing = listen((kind, value) => {
      if (kind === 'import' && value.token === this.token) onProgress((at = { ...at, part: value.progress }));
    });
    try {
      for (const [index, source] of sources.entries()) {
        this.check();
        onProgress((at = { index, of: sources.length, part: 0 }));
        paths.push(await this.copy(source));
      }
      this.check();
      return paths;
    } catch (e) {
      throw this.stopped ? new Stopped() : e;
    } finally {
      hearing.remove();
    }
  }

  /**
   * Copies the videos and photos chosen in the system's picker, or `oneVideo`, which needs no access to the library, and
   * answers their paths; none when nothing was chosen. Android's picker says nothing of how far it is.
   */
  async pickPhotos(onProgress: (progress: Progress) => void, oneVideo = false): Promise<string[]> {
    if (Platform.OS === 'android') {
      const { assets } = await launchImageLibraryAsync(
        oneVideo
          ? { mediaTypes: ['videos'] }
          : { mediaTypes: ['images', 'videos'], allowsMultipleSelection: true, selectionLimit: 0, orderedSelection: true },
      );
      return this.run(await picked(assets), onProgress);
    }
    const hearing = listen((kind, value) => {
      if (kind === 'import' && value.token === this.token) onProgress({ index: value.index, of: value.of, part: value.progress });
    });
    try {
      const paths = await pickMedia(localPath(media().uri).replace(/\/$/, ''), freshName(), this.token, oneVideo);
      this.made.push(...paths.map((path) => new File(encodeURI(`file://${path}`)).parentDirectory));
      this.check();
      return paths;
    } catch (e) {
      throw this.stopped ? new Stopped() : e;
    } finally {
      hearing.remove();
    }
  }

  /** Copies one picture chosen in the system's picker. */
  async pickPicture(onProgress: (progress: Progress) => void): Promise<string[]> {
    const { assets } = await launchImageLibraryAsync({ mediaTypes: ['images'] });
    return this.run(await picked(assets), onProgress);
  }

  /** Copies the videos, pictures and sounds chosen in Files, any number of them unless `multiple` is off. Android hands
   * over only their addresses, as a copy made by its picker would show no progress. */
  async pickFiles(onProgress: (progress: Progress) => void, type = ['video/*', 'image/*', 'audio/*'], multiple = true): Promise<string[]> {
    const { assets } = await getDocumentAsync({ type, multiple, copyToCacheDirectory: Platform.OS === 'ios' }).catch((e) => {
      // iOS now and then names a file it did not hand over.
      throw /no such file/.test(String(e)) ? new Error('Files did not hand over what you picked. Pick it again.') : e;
    });
    return this.run(
      (assets ?? []).map((item) => ({ uri: item.uri, name: item.name })),
      onProgress,
    );
  }

  private check() {
    if (this.stopped) throw new Stopped();
  }

  private async copy({ uri, name, modified }: Source) {
    let folder: Directory;
    if (inLibrary(uri)) {
      const id = `${uri.replace(/[^A-Za-z0-9]/g, '')}-${modified ?? 0}`;
      // Before looking whether it is there: Nuzky frees videos no project uses, and leaves a held one.
      await call('holdMedia', { folders: [id], on: true });
      this.held.push(id);
      folder = new Directory(media(), id);
      if (!folder.exists) this.made.push(folder);
    } else {
      folder = freshFolder();
      this.made.push(folder);
      if (uri.startsWith('file:')) return keep(new File(uri), name ?? new File(uri).name, folder);
    }
    return copyIn(uri, localPath(folder.uri).replace(/\/$/, ''), this.token);
  }

  stop() {
    if (this.stopped) return;
    this.stopped = true;
    stopImport(this.token);
  }

  /** The project that names the files is saved. */
  done() {
    if (this.held.length > 0) call('holdMedia', { folders: this.held, on: false }).catch(() => {});
    this.held = [];
    this.made = [];
  }

  /** The files are not needed after all: what this import made goes. */
  discard() {
    for (const folder of this.made) if (folder.exists) folder.delete();
    this.done();
  }
}
