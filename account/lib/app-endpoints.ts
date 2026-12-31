import { getOAuthProviderApi } from "@better-auth/oauth-provider";
import type { BetterAuthPlugin, GenericEndpointContext } from "better-auth";
import { createAuthEndpoint, getIP } from "better-auth/api";
import { requestCounter } from "./limit";

/** Every Nuzky app asks every five minutes, and a team behind one address shares the limit. */
const REQUESTS_PER_MINUTE = 120;

export function answer(body: unknown, status = 200, headers: Record<string, string> = {}): Response {
  return Response.json(body, { status, headers: { "Cache-Control": "no-store", ...headers } });
}

export function unauthorized(): Response {
  return answer({ code: "UNAUTHORIZED" }, 401, { "WWW-Authenticate": 'Bearer error="invalid_token"' });
}

export function invalidRequest(): Response {
  return answer({ code: "INVALID_REQUEST" }, 400);
}

export function unknown(): Response {
  return answer({ code: "NOT_FOUND" }, 404);
}

function tooMany(seconds: number): Response {
  return Response.json(
    { message: "Too many requests. Please try again later." },
    { status: 429, statusText: "Too Many Requests", headers: { "X-Retry-After": String(seconds) } },
  );
}

/** The user whose app `clientId` sent the request, by an access token that has the `nuzky` scope. */
export async function owner(ctx: GenericEndpointContext, clientId: string): Promise<string | null> {
  const token = /^Bearer (\S+)$/.exec(ctx.headers?.get("authorization") ?? "")?.[1];
  const provider = ctx.context.getPlugin("oauth-provider");
  if (!token || !provider?.options) return null;
  try {
    const payload = await getOAuthProviderApi(ctx, provider.options).requireActiveAccessToken(token);
    const scopes = typeof payload.scope === "string" ? payload.scope.split(" ") : [];
    if (payload.client_id !== clientId || !scopes.includes("nuzky") || typeof payload.sub !== "string") return null;
    return payload.sub;
  } catch {
    return null;
  }
}

/** Lets code outside better-auth ask whose app `clientId` sent a request: `auth.api.appOwner({ headers })`. No address leads to it. */
export function appToken(clientId: string) {
  return {
    id: "nuzky-app-token",
    endpoints: { appOwner: createAuthEndpoint.serverOnly({ method: "GET" }, (ctx) => owner(ctx, clientId)) },
  } satisfies BetterAuthPlugin;
}

/** Limits the requests of one address to `paths`, counted in memory so that they write nothing to the database. */
export function limitPerAddress(paths: RegExp): NonNullable<BetterAuthPlugin["onRequest"]> {
  const wait = requestCounter(REQUESTS_PER_MINUTE, 60 * 1000);
  return async (request, ctx) => {
    if (!paths.test(new URL(request.url).pathname)) return;
    const seconds = wait(getIP(request, ctx.options) ?? "");
    if (seconds) return { response: tooMany(seconds) };
  };
}

/** A name to show to a person: 1 to 80 characters. */
export function isName(value: unknown): value is string {
  return typeof value === "string" && value.trim() !== "" && [...value].length <= 80;
}

/** The request's JSON as an object, empty when it is something else. */
export function fields(body: unknown): Record<string, unknown> {
  return typeof body === "object" && body !== null && !Array.isArray(body) ? (body as Record<string, unknown>) : {};
}
