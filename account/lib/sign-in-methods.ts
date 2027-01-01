import { isProvider, PROVIDERS } from "./providers";

/** The ways an account signs in, as words for a sentence. */
export function signInMethods(accounts: { providerId: string }[]): { hasPassword: boolean; methods: string } {
  const hasPassword = accounts.some((account) => account.providerId === "credential");
  const linked = accounts.map((account) => account.providerId).filter(isProvider).map((provider) => PROVIDERS[provider]);
  const methods = new Intl.ListFormat("en", { type: "disjunction" }).format([...linked, "an emailed code", ...(hasPassword ? ["a password"] : [])]);
  return { hasPassword, methods };
}
