import { requireNativeModule, requireNativeViewManager, type EventSubscription } from 'expo-modules-core';
import type { ViewProps } from 'react-native';
import type { ComponentType } from 'react';

type EngineEvent = { kind: string; json: string };

const native = requireNativeModule<{
  call(method: string, args: string): Promise<string>;
  continueInBackground(job: string, title: string): string;
  share(uri: string, type: string, apps: string[]): Promise<void>;
  copyText(text: string): Promise<void>;
  microphone(on: boolean): Promise<{ granted: boolean; name?: string } | null>;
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

export const copyText = (text: string) => native.copyText(text);

/** Asks the user for the microphone the first time and readies the phone's sound for recording, or `on` false for playing
 * only. Names the microphone where the system does. */
export const microphone = (on: boolean) => native.microphone(on);

export function listen(handler: (kind: string, value: any) => void): EventSubscription {
  return native.addListener('onEngine', (event) => handler(event.kind, JSON.parse(event.json)));
}

export const Preview: ComponentType<ViewProps & { ambient?: boolean }> = requireNativeViewManager('NuzkyEngine');
