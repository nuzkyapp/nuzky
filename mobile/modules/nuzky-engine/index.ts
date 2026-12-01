import { requireNativeModule, requireNativeViewManager, type EventSubscription } from 'expo-modules-core';
import type { ViewProps } from 'react-native';
import type { ComponentType } from 'react';

type EngineEvent = { kind: string; json: string };

const native = requireNativeModule<{
  call(method: string, args: string): Promise<string>;
  addListener(name: 'onEngine', listener: (event: EngineEvent) => void): EventSubscription;
}>('NuzkyEngine');

export async function call<T = unknown>(method: string, args: object = {}): Promise<T> {
  const answer = JSON.parse(await native.call(method, JSON.stringify(args)));
  if ('error' in answer) throw new Error(answer.error);
  return answer.ok as T;
}

export function listen(handler: (kind: string, value: any) => void): EventSubscription {
  return native.addListener('onEngine', (event) => handler(event.kind, JSON.parse(event.json)));
}

export const Preview: ComponentType<ViewProps & { ambient?: boolean }> = requireNativeViewManager('NuzkyEngine');
