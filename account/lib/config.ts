import { createPrivateKey, type KeyObject } from "node:crypto";
import path from "node:path";

export const GOOGLE_DISCOVERY_URL = "https://accounts.google.com/.well-known/openid-configuration";
export const APPLE_DISCOVERY_URL = "https://appleid.apple.com/.well-known/openid-configuration";
export const PWNED_PASSWORDS_URL = "https://api.pwnedpasswords.com";

export type Config = {
  mode: "production" | "test";
  baseURL: string;
  secret: string;
  databasePath: string;
  telemetryDatabasePath: string;
  telemetryRetentionSeconds: number;
  adminEmails: string[];
  google: { clientId: string; clientSecret: string; discoveryUrl: string };
  apple: { clientId: string; teamId: string; keyId: string; privateKey: string; discoveryUrl: string } | null;
  mail: { transport: "smtp"; url: string; from: string } | { transport: "file"; dir: string; from: string };
  pwnedPasswordsUrl: string;
  accessTokenSeconds: number;
  sessionSeconds: number;
  refreshReuseSeconds: number;
  unverifiedTtlSeconds: number;
};

function required(env: NodeJS.ProcessEnv, name: string): string {
  const value = env[name]?.trim();
  if (!value) throw new Error(`${name} is not set.`);
  return value;
}

/** Sign in with Apple is on with all four of its settings and off without any. */
function readApple(env: NodeJS.ProcessEnv): Config["apple"] {
  const names = ["APPLE_CLIENT_ID", "APPLE_TEAM_ID", "APPLE_KEY_ID", "APPLE_PRIVATE_KEY"];
  const missing = names.filter((name) => !env[name]?.trim());
  if (missing.length === names.length) return null;
  if (missing.length) throw new Error(`${missing.join(", ")} not set. Sign in with Apple needs all of ${names.join(", ")}, or none.`);
  const [clientId, teamId, keyId, key] = names.map((name) => required(env, name));
  const privateKey = key.replaceAll("\\n", "\n");
  if (!isP256(privateKey)) throw new Error("APPLE_PRIVATE_KEY is not the text of the .p8 file from Apple.");
  return { clientId, teamId, keyId, privateKey, discoveryUrl: env.APPLE_DISCOVERY_URL?.trim() || APPLE_DISCOVERY_URL };
}

function isP256(pem: string): boolean {
  let key: KeyObject;
  try {
    key = createPrivateKey(pem);
  } catch {
    return false;
  }
  return key.asymmetricKeyDetails?.namedCurve === "prime256v1";
}

function seconds(env: NodeJS.ProcessEnv, name: string, fallback: number): number {
  const raw = env[name];
  if (raw === undefined || raw === "") return fallback;
  const value = Number(raw);
  if (!Number.isInteger(value) || value <= 0) throw new Error(`${name} must be a whole number of seconds.`);
  return value;
}

export function readConfig(env: NodeJS.ProcessEnv = process.env): Config {
  const mode = env.ACCOUNT_MODE === "test" ? "test" : "production";
  const baseURL = required(env, "BASE_URL").replace(/\/+$/, "");
  const secret = required(env, "AUTH_SECRET");
  const dataDir = env.DATA_DIR?.trim() || "/data";
  const transport = env.MAIL_TRANSPORT?.trim() || "smtp";
  const from = env.MAIL_FROM?.trim() || "Nuzky <account@nuzky.app>";

  const mail: Config["mail"] =
    transport === "file"
      ? { transport: "file", dir: required(env, "MAIL_DIR"), from }
      : transport === "smtp"
        ? { transport: "smtp", url: required(env, "SMTP_URL"), from }
        : (() => {
            throw new Error(`MAIL_TRANSPORT must be smtp or file, not ${transport}.`);
          })();

  const config: Config = {
    mode,
    baseURL,
    secret,
    databasePath: path.join(dataDir, "account.db"),
    telemetryDatabasePath: path.join(dataDir, "telemetry.db"),
    telemetryRetentionSeconds: 90 * 24 * 60 * 60,
    adminEmails: (env.ADMIN_EMAILS ?? "")
      .split(",")
      .map((email) => email.trim().toLowerCase())
      .filter(Boolean),
    google: {
      clientId: required(env, "GOOGLE_CLIENT_ID"),
      clientSecret: required(env, "GOOGLE_CLIENT_SECRET"),
      discoveryUrl: env.GOOGLE_DISCOVERY_URL?.trim() || GOOGLE_DISCOVERY_URL,
    },
    apple: readApple(env),
    mail,
    pwnedPasswordsUrl: PWNED_PASSWORDS_URL,
    accessTokenSeconds: 60 * 60,
    sessionSeconds: 7 * 24 * 60 * 60,
    refreshReuseSeconds: 60,
    unverifiedTtlSeconds: 24 * 60 * 60,
  };

  if (mode === "test") {
    config.pwnedPasswordsUrl = env.PWNED_PASSWORDS_URL?.trim() || PWNED_PASSWORDS_URL;
    config.accessTokenSeconds = seconds(env, "ACCESS_TOKEN_SECONDS", config.accessTokenSeconds);
    config.sessionSeconds = seconds(env, "SESSION_SECONDS", config.sessionSeconds);
    config.refreshReuseSeconds = seconds(env, "REFRESH_REUSE_SECONDS", config.refreshReuseSeconds);
    config.unverifiedTtlSeconds = seconds(env, "UNVERIFIED_TTL_SECONDS", config.unverifiedTtlSeconds);
    config.telemetryRetentionSeconds = seconds(env, "TELEMETRY_RETENTION_SECONDS", config.telemetryRetentionSeconds);
    return config;
  }

  const problems: string[] = [];
  if (!baseURL.startsWith("https://")) problems.push("BASE_URL must start with https://");
  if (secret.length < 32) problems.push("AUTH_SECRET must be at least 32 characters");
  if (config.google.discoveryUrl !== GOOGLE_DISCOVERY_URL) problems.push(`GOOGLE_DISCOVERY_URL must be ${GOOGLE_DISCOVERY_URL}`);
  if (config.apple && config.apple.discoveryUrl !== APPLE_DISCOVERY_URL) problems.push(`APPLE_DISCOVERY_URL must be ${APPLE_DISCOVERY_URL}`);
  if (mail.transport !== "smtp") problems.push("MAIL_TRANSPORT must be smtp");
  for (const name of [
    "PWNED_PASSWORDS_URL",
    "ACCESS_TOKEN_SECONDS",
    "SESSION_SECONDS",
    "REFRESH_REUSE_SECONDS",
    "UNVERIFIED_TTL_SECONDS",
    "TELEMETRY_RETENTION_SECONDS",
  ]) {
    if (env[name]) problems.push(`${name} is only for ACCOUNT_MODE=test`);
  }
  if (problems.length) throw new Error(`Refusing to start in production: ${problems.join("; ")}.`);
  return config;
}
