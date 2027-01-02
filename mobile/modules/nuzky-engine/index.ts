import { requireNativeModule, requireNativeViewManager, type EventSubscription } from 'expo-modules-core';
import type { ViewProps } from 'react-native';
import type { ComponentType } from 'react';

type EngineEvent = { kind: string; json: string };

const native = requireNativeModule<{
  call(method: string, args: string): Promise<string>;
  share(uri: string, type: string, apps: string[]): Promise<void>;
  saveDialog(name: string, type: string): Promise<string | null>;
  copyOut(path: string, uri: string): Promise<void>;
  copyText(text: string): Promise<void>;
  holdSides(top: number, bottom: number): Promise<void>;
  askLater(on: boolean): void;
  clock24(): boolean;
  watchHinge(): Promise<void>;
  microphone(on: boolean): Promise<{ granted: boolean; name?: string } | null>;
  importMedia(id: string, folder: string, token: string): Promise<string>;
  pickMedia(media: string, folder: string, token: string, oneVideo: boolean): Promise<string[]>;
  stopImport(token: string): void;
  addListener(name: 'onEngine', listener: (event: EngineEvent) => void): EventSubscription;
}>('NuzkyEngine');

export async function call<T = unknown>(method: string, args: object = {}): Promise<T> {
  const answer = JSON.parse(await native.call(method, JSON.stringify(args)));
  if ('error' in answer) throw new Error(answer.error);
  return answer.ok as T;
}

/** Android: hands a content URI to the first of `apps` that is installed, else to the share sheet; resolves when the
 * user comes back. */
export const share = (uri: string, type: string, apps: string[] = []) => native.share(uri, type, apps);

/** Android: asks in the system's save dialog where a file goes; answers the address of the empty file, or null. */
export const saveDialog = (name: string, type: string) => native.saveDialog(name, type);

/** Android: writes a file of Nuzky's over the one at a content URI, which is deleted when that breaks off. */
export const copyOut = (path: string, uri: string) => native.copyOut(path, uri);

export const copyText = (text: string) => native.copyText(text);

/** Android: a swipe from either side of the screen between `top` and `bottom` is Nuzky's and not the system's Back, until
 * both are 0. The system grants no more than 200 points of a side. */
export const holdSides = (top: number, bottom: number) => native.holdSides(top, bottom);

/** Android: `on`, work in the background does not ask whether it may show in a notification; off, the next one does. */
export const askLater = (on: boolean) => native.askLater(on);

/** Whether the phone shows the time of day as 23:33 rather than 11:33 PM, which its language does not tell. */
export const clock24 = () => native.clock24();

/** From now on `hinge` events say when a phone that folds is `half`-folded, and when it no longer is. On Android they also
 * have the `fold`, in pixels of the window. */
export const watchHinge = () => native.watchHinge();

/** Asks the user for the microphone the first time and readies the phone's sound for recording, or `on` false for playing
 * only. Names the microphone where the system does; fails when iOS does not ready the sound in 5 s. */
export const microphone = (on: boolean) => native.microphone(on);
/** Copies a video or photo of the library, or on Android any content URI, into `folder` and answers its path; `import`
 * events carry `token` and how far it is. */
export const importMedia = (id: string, folder: string, token: string) => native.importMedia(id, folder, token);
/** iOS: opens the system's picker, for any number of files or for `oneVideo`, and copies each picked file into a folder of
 * its own in `media`, named `folder` and its number; answers their paths. `import` events also say which of how many files
 * it is. */
export const pickMedia = (media: string, folder: string, token: string, oneVideo = false) =>
  native.pickMedia(media, folder, token, oneVideo);
export const stopImport = (token: string) => native.stopImport(token);

export function listen(handler: (kind: string, value: any) => void): EventSubscription {
  return native.addListener('onEngine', (event) => handler(event.kind, JSON.parse(event.json)));
}

export const Preview: ComponentType<ViewProps & { ambient?: boolean }> = requireNativeViewManager('NuzkyEngine');
