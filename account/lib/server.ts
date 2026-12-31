import { mkdirSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { getMigrations } from "better-auth/db/migration";
import { CLIENT_ID, createAuth, REDIRECT_URI, SCOPES, type Auth } from "./auth";
import { PWNED_PASSWORDS_URL, readConfig, type Config } from "./config";
import { createDeviceTable, forgetOldDevices } from "./devices";
import { createLinkTable, forgetOldLinks } from "./link";
import { createMailer } from "./mail";
import { createSyncTable, pruneHistory } from "./sync";
import { createTeamTables } from "./teams";
import { createTeamService, type TeamService } from "./team-service";
import { forgetExpiredTokens } from "./tokens";

type Server = { auth: Auth; config: Config; teams: TeamService };

const state = globalThis as typeof globalThis & { nuzkyAccount?: Promise<Server> };

export function getServer(): Promise<Server> {
  state.nuzkyAccount ??= start();
  return state.nuzkyAccount;
}

export async function startOrExit() {
  try {
    await getServer();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}

export async function getAuth(): Promise<Auth> {
  return (await getServer()).auth;
}

async function start(): Promise<Server> {
  const config = readConfig();
  mkdirSync(path.dirname(config.databasePath), { recursive: true });
  const database = new DatabaseSync(config.databasePath);
  database.exec("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;");
  if (config.pwnedPasswordsUrl !== PWNED_PASSWORDS_URL) sendPwnedPasswordChecksTo(config.pwnedPasswordsUrl);

  createTeamTables(database);
  const mail = createMailer(config.mail);
  const teams = createTeamService(database, config, mail);
  const auth = createAuth(config, database, mail, teams.accountDeleted);
  const { runMigrations } = await getMigrations(auth.options);
  await runMigrations();
  database.exec("UPDATE account SET idToken = NULL WHERE idToken IS NOT NULL");
  createSyncTable(database);
  createDeviceTable(database);
  createLinkTable(database);
  await seedDesktopClient(auth);
  const tidy = async () => {
    pruneHistory(database);
    forgetExpiredTokens(database);
    forgetOldDevices(database);
    forgetOldLinks(database);
    await deleteUnverifiedAccounts(auth, config.unverifiedTtlSeconds);
    teams.tidy();
  };
  await tidy();
  const sweep = setInterval(
    () => tidy().catch((error) => console.error("Tidying the account database failed", error)),
    Math.min(config.unverifiedTtlSeconds, 60 * 60) * 1000,
  );
  sweep.unref();
  return { auth, config, teams };
}

async function seedDesktopClient(auth: Auth) {
  const { adapter } = await auth.$context;
  const client = {
    clientId: CLIENT_ID,
    name: "Nuzky",
    disabled: false,
    redirectUris: [REDIRECT_URI],
    tokenEndpointAuthMethod: "none",
    grantTypes: ["authorization_code", "refresh_token"],
    responseTypes: ["code"],
    applicationType: "native",
    requirePKCE: true,
    skipConsent: true,
    scopes: SCOPES,
    updatedAt: new Date(),
  };
  const where = [{ field: "clientId", value: CLIENT_ID }];
  const existing = await adapter.findOne({ model: "oauthClient", where });
  if (existing) await adapter.update({ model: "oauthClient", where, update: client });
  else await adapter.create({ model: "oauthClient", data: { ...client, createdAt: new Date() } });
}

async function deleteUnverifiedAccounts(auth: Auth, ttlSeconds: number) {
  const { adapter, internalAdapter } = await auth.$context;
  const stale = await adapter.findMany<{ id: string }>({
    model: "user",
    where: [
      { field: "emailVerified", value: false },
      { field: "createdAt", operator: "lt", value: new Date(Date.now() - ttlSeconds * 1000) },
    ],
  });
  for (const { id } of stale) {
    const accounts = await internalAdapter.findAccounts(id);
    if (accounts.every((account) => account.providerId === "credential")) await internalAdapter.deleteUser(id);
  }
}

function sendPwnedPasswordChecksTo(url: string) {
  const fetchFromInternet = globalThis.fetch;
  globalThis.fetch = (input, init) => {
    const target = input instanceof Request ? input.url : String(input);
    if (!target.startsWith(`${PWNED_PASSWORDS_URL}/`)) return fetchFromInternet(input, init);
    return fetchFromInternet(url + target.slice(PWNED_PASSWORDS_URL.length), init);
  };
}
