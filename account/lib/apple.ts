import { createPrivateKey, sign } from "node:crypto";
import type { BetterAuthPlugin } from "better-auth";
import { decryptOAuthToken } from "better-auth/oauth2";
import type { GenericOAuthConfig } from "better-auth/plugins";
import type { Config } from "./config";

type Apple = NonNullable<Config["apple"]>;

const AUDIENCE = "https://appleid.apple.com";
const CLIENT_SECRET_SECONDS = 5 * 60;
const LONGEST_NAME = 100;
const REVOCATION_MS = 4000;

function encoded(value: unknown): string {
  return Buffer.from(JSON.stringify(value)).toString("base64url");
}

/** The client secret Apple wants: a JWT signed with the team's key, made anew for each token request since Apple takes none older than 6 months. */
function clientSecret({ clientId, teamId, keyId, privateKey }: Apple): string {
  const now = Math.floor(Date.now() / 1000);
  const claims = { iss: teamId, iat: now, exp: now + CLIENT_SECRET_SECONDS, aud: AUDIENCE, sub: clientId };
  const unsigned = `${encoded({ alg: "ES256", kid: keyId })}.${encoded(claims)}`;
  const signature = sign("sha256", Buffer.from(unsigned), { key: createPrivateKey(privateKey), dsaEncoding: "ieee-p1363" });
  return `${unsigned}.${signature.toString("base64url")}`;
}

/** The name Apple's page posts beside the code, only the first time someone signs in. */
function postedName(user: unknown): string {
  const { firstName, lastName } = (user as { name?: { firstName?: unknown; lastName?: unknown } } | undefined)?.name ?? {};
  return [firstName, lastName]
    .filter((part) => typeof part === "string")
    .join(" ")
    .trim()
    .slice(0, LONGEST_NAME);
}

/** Sign in with Apple. Asking for the name and email makes Apple answer with a form its page posts to the callback. */
export function appleProvider(apple: Apple): GenericOAuthConfig<"apple"> {
  return {
    providerId: "apple",
    name: "Apple",
    clientId: apple.clientId,
    discoveryUrl: apple.discoveryUrl,
    scopes: ["openid", "name", "email"],
    responseMode: "form_post",
    pkce: true,
    requireIdTokenVerification: true,
    tokenEndpointAuth: {
      method: "custom",
      customizeRequest: ({ body }) => {
        body.set("client_id", apple.clientId);
        body.set("client_secret", clientSecret(apple));
      },
    },
    getUserInfo: async (tokens) => {
      const claims = JSON.parse(Buffer.from(tokens.idToken?.split(".")[1] ?? "", "base64url").toString("utf8"));
      return {
        sub: claims.sub,
        email: claims.email,
        emailVerified: claims.email_verified,
        name: postedName((tokens as { user?: unknown }).user),
      };
    },
  };
}

async function revoke(apple: Apple, token: string, signal: AbortSignal) {
  const discovery = await fetch(apple.discoveryUrl, { signal });
  const { revocation_endpoint: endpoint } = (await discovery.json()) as { revocation_endpoint?: unknown };
  if (typeof endpoint !== "string") throw new Error("Apple names no address for it");
  const body = new URLSearchParams({ client_id: apple.clientId, client_secret: clientSecret(apple), token, token_type_hint: "refresh_token" });
  const response = await fetch(endpoint, { method: "POST", body, redirect: "error", signal });
  if (!response.ok) throw new Error(`Apple answered ${response.status}`);
}

/**
 * Ends the account's authorization at Apple before the account is deleted, as App Review guideline 5.1.1(v) asks.
 * The deletion goes on when Apple refuses or does not answer within REVOCATION_MS.
 */
export function appleRevocation(apple: Apple) {
  return {
    id: "nuzky-apple-revocation",
    init: (ctx) => ({
      options: {
        user: {
          deleteUser: {
            beforeDelete: async ({ id }) => {
              const signal = AbortSignal.timeout(REVOCATION_MS);
              const linked = (await ctx.internalAdapter.findAccounts(id)).filter(({ providerId }) => providerId === "apple");
              const revoked = linked.map(async ({ refreshToken }) => {
                if (!refreshToken) throw new Error("no refresh token is kept");
                await revoke(apple, await decryptOAuthToken(refreshToken, ctx), signal);
              });
              for (const result of await Promise.allSettled(revoked))
                if (result.status === "rejected")
                  console.error("Revoking Apple's tokens of a deleted account failed:", result.reason instanceof Error ? result.reason.message : "unknown");
            },
          },
        },
      },
    }),
  } satisfies BetterAuthPlugin;
}
