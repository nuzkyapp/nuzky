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

/** The phone app opened the page. */
export function fromPhone(search: URLSearchParams): boolean {
  return search.get("app") === "phone";
}

/**
 * What a page hands to the next one: the app's request it signs in for, whether the phone app asks, and whether the
 * person came from an invitation to a team, whose secret is in a cookie and never in the address.
 */
export type Flow = { oauthQuery: string | null; phone: boolean; invite: boolean };

export function readFlow(search: URLSearchParams): Flow {
  return { oauthQuery: signedOAuthQuery(search), phone: fromPhone(search), invite: search.get("invite") === "1" };
}

export function nextPage(path: string, { oauthQuery, phone, invite }: Partial<Flow>): string {
  const own = new URLSearchParams({ ...(phone ? { app: "phone" } : {}), ...(invite ? { invite: "1" } : {}) });
  return withQuery(path, oauthQuery ?? (own.toString() || null));
}

/** The user's account, where a sign-in that no app waits for ends. */
export function accountPage(phone: boolean): string {
  return nextPage("/account", { phone });
}

/** Where a sign-in that no app waits for ends: at the invitation it was for, or at the account. */
export function signedInPage({ phone, invite }: Flow): string {
  return invite ? nextPage("/invite", { phone }) : accountPage(phone);
}

export type SearchParams = Promise<Record<string, string | string[] | undefined>>;

export async function readSearch(searchParams: SearchParams): Promise<URLSearchParams> {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(await searchParams)) for (const one of [value ?? []].flat()) search.append(key, one);
  return search;
}
