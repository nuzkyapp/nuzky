import type { DatabaseSync } from "node:sqlite";
import type { BetterAuthPlugin } from "better-auth";
import { createAuthEndpoint, createAuthMiddleware } from "better-auth/api";
import { setSessionCookie } from "better-auth/cookies";
import { answer, fields, invalidRequest, isName, limitPerAddress, owner, unauthorized, unknown } from "./app-endpoints";
import { createLink, endLinkedSessions, LINK_SECONDS, linkState, peekLink, rememberLinkSession, useLink } from "./link";

const SECRET = /^[A-Za-z0-9_-]{43}$/;

function isSecret(value: unknown): value is string {
  return typeof value === "string" && SECRET.test(value);
}

/**
 * Signs a phone in with a code shown on a computer where the app `clientId` is signed in. The computer makes one with
 * `POST /link` and asks `GET /link/<id>` whether it was used. The phone shows whose account it is after
 * `POST /link/peek`, and `POST /link/redeem` uses the code up and answers the app's authorization as signing in on the
 * page does: the OAuth provider's hooks check `oauth_query` before the endpoint and continue the authorization after it.
 * The session made for that lives as long as the authorization code, `sessionSeconds`, and ends once the phone has its tokens.
 */
export function link(database: DatabaseSync, clientId: string, sessionSeconds: number) {
  return {
    id: "nuzky-link",
    endpoints: {
      createLink: createAuthEndpoint("/link", { method: "POST", scope: "http" }, async (ctx) => {
        const userId = await owner(ctx, clientId);
        if (!userId) return unauthorized();
        const { computer } = fields(ctx.body);
        if (!isName(computer)) return invalidRequest();
        return answer({ ...createLink(database, userId, computer), expiresIn: LINK_SECONDS });
      }),
      readLink: createAuthEndpoint("/link/:id", { method: "GET", scope: "http" }, async (ctx) => {
        const userId = await owner(ctx, clientId);
        if (!userId) return unauthorized();
        const found = linkState(database, userId, ctx.params?.id ?? "");
        return found ? answer(found) : unknown();
      }),
      peekLink: createAuthEndpoint("/link/peek", { method: "POST", scope: "http" }, async (ctx) => {
        const { secret } = fields(ctx.body);
        if (typeof secret !== "string") return invalidRequest();
        const found = isSecret(secret) && peekLink(database, secret);
        return found ? answer(found) : unknown();
      }),
      redeemLink: createAuthEndpoint("/link/redeem", { method: "POST", scope: "http" }, async (ctx) => {
        const { secret, device, oauth_query: oauthQuery } = fields(ctx.body);
        if (typeof secret !== "string" || !isName(device) || typeof oauthQuery !== "string" || !oauthQuery) return invalidRequest();
        const used = isSecret(secret) && useLink(database, secret, device);
        const user = used && (await ctx.context.internalAdapter.findUserById(used.userId));
        if (!used || !user) return unknown();
        const expiresAt = new Date(Date.now() + sessionSeconds * 1000);
        const session = await ctx.context.internalAdapter.createSession(user.id, false, { expiresAt }, true);
        rememberLinkSession(database, used.id, session.id);
        await setSessionCookie(ctx, { session, user });
        return ctx.json({});
      }),
    },
    hooks: {
      after: [
        {
          matcher: (ctx) => ctx.path === "/oauth2/token",
          handler: createAuthMiddleware(async () => endLinkedSessions(database)),
        },
      ],
    },
    onRequest: limitPerAddress(/^\/api\/auth\/link(\/|$)/),
  } satisfies BetterAuthPlugin;
}
