import type { Config } from "./config";

export const PROVIDERS = { apple: "Apple", google: "Google" } as const;
export type Provider = keyof typeof PROVIDERS;

export function isProvider(value: string | null): value is Provider {
  return value !== null && Object.hasOwn(PROVIDERS, value);
}

/**
 * The companies a person can sign in with. The phone app shows Google only beside Apple: an app that offers another
 * company's sign-in owes the App Store one that can hide the email address too (guideline 4.8).
 */
export function signInOptions(config: Config, phone: boolean): Record<Provider, boolean> {
  const apple = config.apple !== null;
  return { apple, google: apple || !phone };
}
