export function signedOAuthQuery(search: string | URLSearchParams): string | null {
  const params = new URLSearchParams(search);
  const signed = new Set(params.getAll("ba_param"));
  if (!params.has("sig") || signed.size === 0) return null;
  const kept = new URLSearchParams();
  for (const [key, value] of params) if (key === "sig" || key === "ba_param" || signed.has(key)) kept.append(key, value);
  return kept.toString();
}

export function withQuery(path: string, query: string | null): string {
  return query ? `${path}?${query}` : path;
}

/** The phone app opened the page, which then leaves Google out: an app that offers it owes the App Store a sign-in that can hide the email address too (guideline 4.8). */
export function fromPhone(search: URLSearchParams): boolean {
  return search.get("app") === "phone";
}

/** What a page hands to the next one: the app's request it signs in for, and whether the phone app asks. */
export type Flow = { oauthQuery: string | null; phone: boolean };

export function readFlow(search: URLSearchParams): Flow {
  return { oauthQuery: signedOAuthQuery(search), phone: fromPhone(search) };
}

export function nextPage(path: string, { oauthQuery, phone }: Flow): string {
  return withQuery(path, oauthQuery ?? (phone ? "app=phone" : null));
}

/** The user's account, where a sign-in that no app waits for ends. */
export function accountPage(phone: boolean): string {
  return nextPage("/account", { oauthQuery: null, phone });
}

export type SearchParams = Promise<Record<string, string | string[] | undefined>>;

export async function readSearch(searchParams: SearchParams): Promise<URLSearchParams> {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(await searchParams)) for (const one of [value ?? []].flat()) search.append(key, one);
  return search;
}
