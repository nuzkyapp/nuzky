import { requireNativeModule, requireNativeViewManager, type EventSubscription } from 'expo-modules-core';
import type { ViewProps } from 'react-native';
import type { ComponentType } from 'react';

type EngineEvent = { kind: string; json: string };

const native = requireNativeModule<{
  call(method: string, args: string): Promise<string>;
  continueInBackground(job: string, title: string): string;
  share(uri: string, type: string, apps: string[]): Promise<void>;
  importMedia(id: string, folder: string, token: string): Promise<string>;
  pickMedia(media: string, folder: string, token: string): Promise<string[]>;
  stopImport(token: string): void;
  addListener(name: 'onEngine', listener: (event: EngineEvent) => void): EventSubscription;
}>('NuzkyEngine');

export async function call<T = unknown>(method: string, args: object = {}): Promise<T> {
  const answer = JSON.parse(await native.call(method, JSON.stringify(args)));
  if ('error' in answer) throw new Error(answer.error);
  return answer.ok as T;
}

/** Lets an export finish after the user leaves Nuzky: iOS 26 answers `gpu`, `cpu` or why not, Android `service`. */
export const continueInBackground = (job: string, title: string) => native.continueInBackground(job, title);

/** Android: hands a content URI to the first of `apps` that is installed, else to the share sheet; resolves when the
 * user comes back. */
export const share = (uri: string, type: string, apps: string[] = []) => native.share(uri, type, apps);

/** Copies a video or photo of the library, or on Android any content URI, into `folder` and answers its path; `import`
 * events carry `token` and how far it is. */
export const importMedia = (id: string, folder: string, token: string) => native.importMedia(id, folder, token);
/** iOS: opens the system's picker and copies each picked file into a folder of its own in `media`, named `folder` and its
 * number; answers their paths. `import` events also say which of how many files it is. */
export const pickMedia = (media: string, folder: string, token: string) => native.pickMedia(media, folder, token);
export const stopImport = (token: string) => native.stopImport(token);

export function listen(handler: (kind: string, value: any) => void): EventSubscription {
  return native.addListener('onEngine', (event) => handler(event.kind, JSON.parse(event.json)));
}

export const Preview: ComponentType<ViewProps & { ambient?: boolean }> = requireNativeViewManager('NuzkyEngine');
