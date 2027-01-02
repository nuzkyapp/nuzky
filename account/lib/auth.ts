import type { DatabaseSync } from "node:sqlite";
import { oauthProvider } from "@better-auth/oauth-provider";
import { hash, verify, type Options as ArgonOptions } from "@node-rs/argon2";
import { betterAuth, type GenericEndpointContext } from "better-auth";
import { APIError, createAuthMiddleware, getSessionFromCtx } from "better-auth/api";
import { emailOTP, genericOAuth, haveIBeenPwned, jwt } from "better-auth/plugins";
import { appToken } from "./app-endpoints";
import { appleProvider, appleRevocation } from "./apple";
import type { Config } from "./config";
import { devices } from "./device-endpoints";
import { FRESH_SIGN_IN_SECONDS } from "./fresh";
import { requestCounter } from "./limit";
import { link } from "./link-endpoints";
import { codeMessage, type Mailer } from "./mail";
import { sync } from "./sync-endpoints";
import { onlyAdminOf } from "./teams";

export const CLIENT_ID = "nuzky-desktop";
export const SCOPES = ["openid", "email", "profile", "offline_access", "nuzky"];
export const REDIRECT_URI = "http://127.0.0.1/auth/callback";
const LOOPBACK_CALLBACK = /^http:\/\/127\.0\.0\.1:([1-9]\d{0,4})\/auth\/callback$/;
const AUTHORIZATION_CODE_SECONDS = 120;
const SIGN_IN_PAGE_SECONDS = 15 * 60;
const MAILED_CODES = new Set(["/email-otp/send-verification-otp", "/email-otp/request-password-reset"]);
const CODES_PER_HOUR = 20;

const ARGON2ID: ArgonOptions = { algorithm: 2, memoryCost: 19456, timeCost: 2, parallelism: 1 };

export function isLoopbackCallback(uri: string): boolean {
  const match = LOOPBACK_CALLBACK.exec(uri);
  return match !== null && Number(match[1]) <= 65535;
}

function isAuthorizationCode(value: string): boolean {
  try {
    return JSON.parse(value)?.type === "authorization_code";
  } catch {
    return false;
  }
}

/** An account without the ID token, which nothing reads after the sign-in and better-auth would keep as plain text. */
function withoutIdToken<T extends { idToken?: string | null }>(account: T): T {
  return "idToken" in account ? { ...account, idToken: null } : account;
}

/** Google's picture also for an account made another way, which better-auth leaves without one when Google joins it. */
async function keepGooglePicture(account: { providerId?: string; idToken?: string | null; userId?: string }, ctx: GenericEndpointContext | null) {
  if (account.providerId !== "google" || !account.idToken || !ctx) return;
  const { sub, picture } = JSON.parse(Buffer.from(account.idToken.split(".")[1], "base64url").toString("utf8"));
  if (typeof picture !== "string") return;
  const internal = ctx.context.internalAdapter;
  const userId = account.userId ?? (await internal.findAccountByKey({ providerId: "google", accountId: sub }))?.userId;
  if (userId) await internal.updateUser(userId, { image: picture });
}

export function createAuth(config: Config, database: DatabaseSync, mail: Mailer, onAccountDeleted: () => void) {
  const waitForCode = requestCounter(CODES_PER_HOUR, 60 * 60 * 1000);
  return betterAuth({
    appName: "Nuzky",
    baseURL: config.baseURL,
    basePath: "/api/auth",
    secret: config.secret,
    database,
    telemetry: { enabled: false },
    emailAndPassword: {
      enabled: true,
      disableSignUp: true,
      requireEmailVerification: true,
      minPasswordLength: 10,
      maxPasswordLength: 128,
      revokeSessionsOnPasswordReset: true,
      password: {
        hash: (password) => hash(password, ARGON2ID),
        verify: ({ hash: stored, password }) => verify(stored, password),
      },
    },
    emailVerification: { sendOnSignIn: true, autoSignInAfterVerification: true },
    session: { expiresIn: config.sessionSeconds, freshAge: FRESH_SIGN_IN_SECONDS },
    user: {
      deleteUser: { enabled: true },
      validateUserInfo: ({ user, source }) => {
        if (source.action === "create-user" && !user.emailVerified) return { error: "email_not_verified" };
      },
    },
    account: {
      encryptOAuthTokens: true,
      accountLinking: { enabled: true, requireLocalEmailVerified: false },
    },
    rateLimit: {
      enabled: true,
      storage: "database",
      customRules: {
        "/sign-in/email": { window: 60, max: 5 },
        "/email-otp/send-verification-otp": { window: 60, max: 5 },
        "/sign-in/email-otp": { window: 60, max: 10 },
        "/jwks": false,
        "/sync/**": false,
        "/devices/**": false,
        "/link/**": false,
      },
    },
    hooks: {
      before: createAuthMiddleware(async (ctx) => {
        if (ctx.path === "/delete-user") {
          const session = await getSessionFromCtx(ctx);
          if (session && onlyAdminOf(database, session.user.id).length) throw new APIError("CONFLICT", { code: "LAST_ADMIN" });
        }
        if (!MAILED_CODES.has(ctx.path) || typeof ctx.body?.email !== "string") return;
        if (waitForCode(ctx.body.email.trim().toLowerCase())) throw new APIError("TOO_MANY_REQUESTS", { code: "TOO_MANY_CODES" });
      }),
    },
    advanced: { ipAddress: { ipAddressHeaders: ["x-forwarded-for"] } },
    onAPIError: { errorURL: `${config.baseURL}/error` },
    databaseHooks: {
      user: { delete: { after: async () => onAccountDeleted() } },
      verification: {
        create: {
          before: async (verification) => {
            if (!isAuthorizationCode(verification.value)) return;
            const latest = (verification.createdAt ?? new Date()).getTime() + AUTHORIZATION_CODE_SECONDS * 1000;
            if (verification.expiresAt.getTime() <= latest) return;
            return { data: { ...verification, expiresAt: new Date(latest) } };
          },
        },
      },
      account: {
        create: {
          before: async (account, ctx) => {
            if (account.providerId === "credential" || !ctx) return;
            const internal = ctx.context.internalAdapter;
            const user = await internal.findUserById(account.userId);
            if (user && !user.emailVerified) {
              for (const unproven of await internal.findAccounts(user.id)) await internal.deleteAccount(unproven.id);
              await internal.deleteUserSessions(user.id);
            }
            await keepGooglePicture(account, ctx);
            return { data: withoutIdToken(account) };
          },
        },
        update: {
          before: async (account, ctx) => {
            await keepGooglePicture(account, ctx);
            return { data: withoutIdToken(account) };
          },
        },
      },
    },
    plugins: [
      jwt(),
      oauthProvider({
        loginPage: "/sign-in",
        consentPage: "/error",
        scopes: SCOPES,
        grantTypes: ["authorization_code", "refresh_token"],
        codeExpiresIn: SIGN_IN_PAGE_SECONDS,
        accessTokenExpiresIn: config.accessTokenSeconds,
        refreshTokenExpiresIn: 30 * 24 * 60 * 60,
        refreshTokenReuseInterval: config.refreshReuseSeconds,
        allowDynamicClientRegistration: false,
        clientPrivileges: () => false,
        cachedTrustedClients: new Set([CLIENT_ID]),
        validateRedirectUri: (uri, _registered, matchesRegistered) => matchesRegistered && isLoopbackCallback(uri),
      }),
      emailOTP({
        otpLength: 6,
        expiresIn: 10 * 60,
        storeOTP: "hashed",
        overrideDefaultEmailVerification: true,
        sendVerificationOTP: async ({ email, otp, type }) => {
          if (type === "sign-in") await mail(codeMessage(email, otp, "sign-in"));
          if (type === "email-verification") await mail(codeMessage(email, otp, "verify"));
          if (type === "forget-password") await mail(codeMessage(email, otp, "reset"));
        },
      }),
      genericOAuth({
        config: [
          {
            providerId: "google",
            name: "Google",
            clientId: config.google.clientId,
            clientSecret: config.google.clientSecret,
            discoveryUrl: config.google.discoveryUrl,
            scopes: ["openid", "email", "profile"],
            pkce: true,
            prompt: "select_account",
            requireIdTokenVerification: true,
          },
          ...(config.apple ? [appleProvider(config.apple)] : []),
        ],
      }),
      haveIBeenPwned({
        customPasswordCompromisedMessage: "This password has appeared in a data leak. Choose a different one.",
      }),
      ...(config.apple ? [appleRevocation(config.apple)] : []),
      appToken(CLIENT_ID),
      sync(database, CLIENT_ID),
      devices(database, CLIENT_ID),
      link(database, CLIENT_ID, AUTHORIZATION_CODE_SECONDS),
    ],
  });
}

export type Auth = ReturnType<typeof createAuth>;
