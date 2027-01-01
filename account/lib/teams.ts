import { randomUUID } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import { invalid, notFound, Refused } from "./refused";
import { inTransaction } from "./transaction";

/** Teams one account may found. It may be a member of any number. */
export const MAX_TEAMS = 3;

export type Role = "admin" | "member";
export type Team = { id: string; name: string; role: Role; members: number; usedBytes: number; limitBytes: number; seq: number; blocked?: true };
export type Member = { id: string; name: string; email: string; role: Role; me: boolean; joinedAt: string };
export type Person = { id: string; name: string; email: string };

/**
 * The teams with their people, items and files. A team's items and their history go with it, but not with an account:
 * an item keeps its author's name. `team_file` has one row per hash stored in the bucket, `team_upload` one per upload
 * under way or stored and not yet named by an item, `team_replaced` one per file an item gave up for another, which
 * counts as trash, and `team_garbage` the keys still to be removed from the bucket. `team_change` has every change taken from an app with the
 * revision it made, also after the item is gone, so one sent again, as its answer got lost, is known.
 */
export function createTeamTables(database: DatabaseSync) {
  database.exec(`CREATE TABLE IF NOT EXISTS team (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    limit_bytes INTEGER NOT NULL,
    seq INTEGER NOT NULL DEFAULT 0,
    gone_before INTEGER NOT NULL DEFAULT 0,
    blocked INTEGER NOT NULL DEFAULT 0,
    founder TEXT REFERENCES "user"(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL
  ) STRICT;
  CREATE INDEX IF NOT EXISTS team_founder ON team (founder);
  CREATE TABLE IF NOT EXISTS team_member (
    team_id TEXT NOT NULL REFERENCES team(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    joined_at TEXT NOT NULL,
    PRIMARY KEY (team_id, user_id)
  ) STRICT;
  CREATE INDEX IF NOT EXISTS team_member_user ON team_member (user_id);
  CREATE TABLE IF NOT EXISTS team_invite (
    id TEXT PRIMARY KEY,
    team_id TEXT NOT NULL REFERENCES team(id) ON DELETE CASCADE,
    email TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    inviter TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    UNIQUE (team_id, email)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS team_invite_code (
    invite_id TEXT NOT NULL REFERENCES team_invite(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    code_hash TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (invite_id, user_id)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS team_invite_used (
    token_hash TEXT NOT NULL,
    user_id TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    invite_id TEXT NOT NULL,
    team_id TEXT NOT NULL REFERENCES team(id) ON DELETE CASCADE,
    at TEXT NOT NULL,
    PRIMARY KEY (token_hash, user_id)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS team_item (
    team_id TEXT NOT NULL REFERENCES team(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    meta TEXT NOT NULL,
    sha256 TEXT,
    revision INTEGER NOT NULL,
    last_revision INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    author TEXT NOT NULL,
    changed_at TEXT NOT NULL,
    deleted_at TEXT,
    PRIMARY KEY (team_id, id)
  ) STRICT;
  CREATE INDEX IF NOT EXISTS team_item_seq ON team_item (team_id, seq);
  CREATE INDEX IF NOT EXISTS team_item_file ON team_item (team_id, sha256);
  CREATE TABLE IF NOT EXISTS team_revision (
    team_id TEXT NOT NULL,
    item_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    name TEXT NOT NULL,
    meta TEXT NOT NULL,
    sha256 TEXT,
    author TEXT NOT NULL,
    changed_at TEXT NOT NULL,
    stored_at TEXT NOT NULL,
    won INTEGER NOT NULL,
    PRIMARY KEY (team_id, item_id, revision),
    FOREIGN KEY (team_id, item_id) REFERENCES team_item(team_id, id) ON DELETE CASCADE
  ) STRICT;
  CREATE TABLE IF NOT EXISTS team_change (
    team_id TEXT NOT NULL REFERENCES team(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    made INTEGER,
    at TEXT NOT NULL,
    PRIMARY KEY (team_id, id)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS team_gone (
    team_id TEXT NOT NULL REFERENCES team(id) ON DELETE CASCADE,
    item_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    at TEXT NOT NULL,
    PRIMARY KEY (team_id, item_id)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS team_file (
    team_id TEXT NOT NULL REFERENCES team(id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL,
    size INTEGER NOT NULL,
    PRIMARY KEY (team_id, sha256)
  ) STRICT;
  CREATE TABLE IF NOT EXISTS team_replaced (
    team_id TEXT NOT NULL,
    item_id TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    at TEXT NOT NULL,
    PRIMARY KEY (team_id, item_id, sha256),
    FOREIGN KEY (team_id, item_id) REFERENCES team_item(team_id, id) ON DELETE CASCADE
  ) STRICT;
  CREATE INDEX IF NOT EXISTS team_replaced_file ON team_replaced (team_id, sha256);
  CREATE TABLE IF NOT EXISTS team_upload (
    id TEXT PRIMARY KEY,
    team_id TEXT NOT NULL REFERENCES team(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    size INTEGER NOT NULL,
    stored INTEGER NOT NULL,
    at TEXT NOT NULL
  ) STRICT;
  CREATE INDEX IF NOT EXISTS team_upload_file ON team_upload (team_id, sha256);
  CREATE TABLE IF NOT EXISTS team_garbage (key TEXT PRIMARY KEY) STRICT;
  CREATE TABLE IF NOT EXISTS team_report (
    id TEXT PRIMARY KEY,
    team_id TEXT NOT NULL,
    team_name TEXT NOT NULL,
    item TEXT,
    reason TEXT NOT NULL,
    reporter TEXT REFERENCES "user"(id) ON DELETE SET NULL,
    at TEXT NOT NULL,
    closed_at TEXT
  ) STRICT;
  CREATE TABLE IF NOT EXISTS team_blocked_account (email TEXT PRIMARY KEY, at TEXT NOT NULL) STRICT`);
}

/** The name the team sees: the account's, or what stands before the @ for an account made by email, which has none. */
export function personName({ name, email }: Pick<Person, "name" | "email">): string {
  return name.trim() || email.split("@")[0];
}

export function readPerson(database: DatabaseSync, userId: string): Person {
  const person = database.prepare('SELECT id, name, email FROM "user" WHERE id = ?').get(userId) as Person | undefined;
  if (!person) throw new Refused(401, "UNAUTHORIZED");
  return person;
}

/** Text a person typed to be shown on one line. */
export function isLine(value: unknown, max: number): value is string {
  return typeof value === "string" && value.trim() !== "" && [...value].length <= max && !/\p{Cc}/u.test(value);
}

function teamName(value: unknown): string {
  if (!isLine(value, 80)) throw invalid();
  return value.trim();
}

export function isAccountBlocked(database: DatabaseSync, email: string): boolean {
  return database.prepare("SELECT 1 FROM team_blocked_account WHERE email = ?").get(email.toLowerCase()) !== undefined;
}

/** Of a member `o` whose account is not blocked, which can run a team. */
const UNBLOCKED = `NOT EXISTS (SELECT 1 FROM team_blocked_account b JOIN "user" u ON lower(u.email) = b.email WHERE u.id = o.user_id)`;

export function requireUnblocked(database: DatabaseSync, userId: string): Person {
  const person = readPerson(database, userId);
  if (isAccountBlocked(database, person.email)) throw new Refused(403, "BLOCKED");
  return person;
}

/** Lets the person into the team, or throws. Someone who is not in it gets the answer of a team that does not exist. */
export function enter(database: DatabaseSync, userId: string, teamId: string, need: Role = "member"): Person {
  const person = requireUnblocked(database, userId);
  const found = database
    .prepare("SELECT m.role, t.blocked FROM team_member m JOIN team t ON t.id = m.team_id WHERE m.team_id = ? AND m.user_id = ?")
    .get(teamId, userId) as { role: Role; blocked: number } | undefined;
  if (!found) throw notFound();
  if (found.blocked) throw new Refused(403, "BLOCKED");
  if (need === "admin" && found.role !== "admin") throw new Refused(403, "FORBIDDEN");
  return person;
}

/** What the team keeps: every hash once, whether an item, the trash or an upload names it. */
export function usedBytes(database: DatabaseSync, teamId: string): number {
  const { used } = database
    .prepare(
      `SELECT coalesce(sum(size), 0) AS used FROM (
        SELECT max(size) AS size FROM (
          SELECT sha256, size FROM team_file WHERE team_id = ?1 UNION ALL SELECT sha256, size FROM team_upload WHERE team_id = ?1
        ) GROUP BY sha256
      )`,
    )
    .get(teamId) as { used: number };
  return used;
}

export function limitBytes(database: DatabaseSync, teamId: string): number {
  return (database.prepare("SELECT limit_bytes AS bytes FROM team WHERE id = ?").get(teamId) as { bytes: number }).bytes;
}

/** The person's teams in the order they joined them, blocked ones marked. */
export function listTeams(database: DatabaseSync, userId: string): Team[] {
  const rows = database
    .prepare(
      `SELECT t.id, t.name, m.role, (SELECT count(*) FROM team_member WHERE team_id = t.id) AS members,
         t.limit_bytes AS limitBytes, t.seq, t.blocked
       FROM team_member m JOIN team t ON t.id = m.team_id WHERE m.user_id = ? ORDER BY m.joined_at, t.id`,
    )
    .all(userId) as (Omit<Team, "usedBytes" | "blocked"> & { blocked: number })[];
  return rows.map(({ id, name, role, members, limitBytes, seq, blocked }) => ({
    id,
    name,
    role,
    members,
    usedBytes: usedBytes(database, id),
    limitBytes,
    seq,
    ...(blocked ? { blocked: true } : {}),
  }));
}

export function readTeam(database: DatabaseSync, userId: string, teamId: string): Team {
  const team = listTeams(database, userId).find(({ id }) => id === teamId);
  if (!team) throw notFound();
  return team;
}

export function listMembers(database: DatabaseSync, userId: string, teamId: string): Member[] {
  const rows = database
    .prepare(
      `SELECT u.id, u.name, u.email, m.role, m.joined_at AS joinedAt FROM team_member m JOIN "user" u ON u.id = m.user_id
       WHERE m.team_id = ? ORDER BY m.joined_at, u.id`,
    )
    .all(teamId) as Omit<Member, "me">[];
  return rows.map(({ id, name, email, role, joinedAt }) => ({ id, name: personName({ name, email }), email, role, me: id === userId, joinedAt }));
}

export function addMember(database: DatabaseSync, teamId: string, userId: string, role: Role) {
  database
    .prepare("INSERT INTO team_member (team_id, user_id, role, joined_at) VALUES (?, ?, ?, ?)")
    .run(teamId, userId, role, new Date().toISOString());
}

export function createTeam(database: DatabaseSync, userId: string, name: unknown, limit: number): Team {
  requireUnblocked(database, userId);
  const called = teamName(name);
  const id = randomUUID();
  inTransaction(database, () => {
    const { founded } = database.prepare("SELECT count(*) AS founded FROM team WHERE founder = ?").get(userId) as { founded: number };
    if (founded >= MAX_TEAMS) throw new Refused(409, "TOO_MANY_TEAMS", { maxTeams: MAX_TEAMS });
    database
      .prepare("INSERT INTO team (id, name, limit_bytes, founder, created_at) VALUES (?, ?, ?, ?, ?)")
      .run(id, called, limit, userId, new Date().toISOString());
    addMember(database, id, userId, "admin");
  });
  return readTeam(database, userId, id);
}

export function renameTeam(database: DatabaseSync, teamId: string, name: unknown) {
  database.prepare("UPDATE team SET name = ? WHERE id = ?").run(teamName(name), teamId);
}

/** Deletes the team with everything in it and leaves the keys of its files to be removed from the bucket. */
export function deleteTeam(database: DatabaseSync, teamId: string) {
  inTransaction(database, () => {
    database.prepare("INSERT OR IGNORE INTO team_garbage SELECT 'team/' || team_id || '/' || sha256 FROM team_file WHERE team_id = ?").run(teamId);
    database
      .prepare("INSERT OR IGNORE INTO team_garbage SELECT 'team/' || team_id || '/upload-' || id FROM team_upload WHERE team_id = ? AND stored = 0")
      .run(teamId);
    database.prepare("DELETE FROM team WHERE id = ?").run(teamId);
  });
}

function roleOf(database: DatabaseSync, teamId: string, userId: string): Role {
  const found = database.prepare("SELECT role FROM team_member WHERE team_id = ? AND user_id = ?").get(teamId, userId) as
    | { role: Role }
    | undefined;
  if (!found) throw notFound();
  return found.role;
}

function keepAnAdmin(database: DatabaseSync, teamId: string, leaving: string) {
  const other = database.prepare(`SELECT 1 FROM team_member o WHERE o.team_id = ? AND o.role = 'admin' AND o.user_id <> ? AND ${UNBLOCKED}`).get(teamId, leaving);
  if (!other) throw new Refused(409, "LAST_ADMIN");
}

export function setRole(database: DatabaseSync, teamId: string, userId: string, role: unknown) {
  if (role !== "admin" && role !== "member") throw invalid();
  if (roleOf(database, teamId, userId) === "admin" && role === "member") keepAnAdmin(database, teamId, userId);
  database.prepare("UPDATE team_member SET role = ? WHERE team_id = ? AND user_id = ?").run(role, teamId, userId);
}

/** Takes the person out of the team, with any invitation that would let them back in. */
export function removeMember(database: DatabaseSync, teamId: string, userId: string) {
  if (roleOf(database, teamId, userId) === "admin") keepAnAdmin(database, teamId, userId);
  inTransaction(database, () => {
    database.prepare('DELETE FROM team_invite WHERE team_id = ? AND email = (SELECT lower(email) FROM "user" WHERE id = ?)').run(teamId, userId);
    database.prepare("DELETE FROM team_member WHERE team_id = ? AND user_id = ?").run(teamId, userId);
  });
}

/** Teams with other people that would be left without an admin if the account were deleted. */
export function onlyAdminOf(database: DatabaseSync, userId: string): { id: string; name: string }[] {
  return database
    .prepare(
      `SELECT t.id, t.name FROM team_member m JOIN team t ON t.id = m.team_id WHERE m.user_id = ?1 AND m.role = 'admin'
         AND NOT EXISTS (SELECT 1 FROM team_member o WHERE o.team_id = t.id AND o.user_id <> ?1 AND o.role = 'admin' AND ${UNBLOCKED})
         AND EXISTS (SELECT 1 FROM team_member o WHERE o.team_id = t.id AND o.user_id <> ?1 AND ${UNBLOCKED})
       ORDER BY t.name`,
    )
    .all(userId) as { id: string; name: string }[];
}

/**
 * Deletes teams nobody is in any more, which is how a team of one goes with its account, and makes whoever is longest
 * in a team its admin when the last one deleted their account at the moment another gave the role up.
 */
export function tidyPeople(database: DatabaseSync) {
  const empty = database.prepare("SELECT id FROM team WHERE NOT EXISTS (SELECT 1 FROM team_member WHERE team_id = team.id)").all() as { id: string }[];
  for (const { id } of empty) deleteTeam(database, id);
  database.exec(`UPDATE team_member SET role = 'admin' WHERE rowid IN (
    SELECT (SELECT rowid FROM team_member o WHERE team_id = t.id AND ${UNBLOCKED} ORDER BY joined_at LIMIT 1) FROM team t
    WHERE NOT EXISTS (SELECT 1 FROM team_member WHERE team_id = t.id AND role = 'admin')
  )`);
}

export type Report = {
  id: string;
  teamId: string;
  teamName: string;
  teamState: "active" | "blocked" | "deleted";
  item: string | null;
  reason: string;
  reporter: string | null;
  at: string;
};

export function report(database: DatabaseSync, userId: string, teamId: string, itemId: unknown, reason: unknown) {
  if (typeof reason !== "string" || !reason.trim() || reason.length > 2000) throw invalid();
  let item: string | null = null;
  if (itemId !== undefined && itemId !== null) {
    if (typeof itemId !== "string") throw invalid();
    const found = database
      .prepare("SELECT id, kind, name, meta, sha256, author FROM team_item WHERE team_id = ? AND id = ?")
      .get(teamId, itemId) as { meta: string } | undefined;
    if (!found) throw notFound();
    item = JSON.stringify({ ...found, meta: JSON.parse(found.meta) });
  }
  database
    .prepare("INSERT INTO team_report (id, team_id, team_name, item, reason, reporter, at) SELECT ?, id, name, ?, ?, ?, ? FROM team WHERE id = ?")
    .run(randomUUID(), item, reason.trim(), userId, new Date().toISOString(), teamId);
}

export function openReports(database: DatabaseSync): Report[] {
  return database
    .prepare(
      `SELECT r.id, r.team_id AS teamId, coalesce(t.name, r.team_name) AS teamName, r.item, r.reason, u.email AS reporter, r.at,
         CASE t.blocked WHEN 0 THEN 'active' WHEN 1 THEN 'blocked' ELSE 'deleted' END AS teamState
       FROM team_report r LEFT JOIN team t ON t.id = r.team_id LEFT JOIN "user" u ON u.id = r.reporter
       WHERE r.closed_at IS NULL ORDER BY r.at DESC LIMIT 200`,
    )
    .all() as Report[];
}

export function closeReport(database: DatabaseSync, id: string) {
  database.prepare("UPDATE team_report SET closed_at = ? WHERE id = ?").run(new Date().toISOString(), id);
}

/** Forgets reports 90 days after they were closed. */
export function forgetClosedReports(database: DatabaseSync, now = Date.now()) {
  database.prepare("DELETE FROM team_report WHERE closed_at < ?").run(new Date(now - 90 * 24 * 60 * 60 * 1000).toISOString());
}

export function blockTeam(database: DatabaseSync, teamId: string, blocked: boolean) {
  if (!database.prepare("UPDATE team SET blocked = ? WHERE id = ?").run(blocked ? 1 : 0, teamId).changes) throw notFound();
}

/** Blocks an address and not an account, so deleting the account and making it again does not help. */
export function blockAccount(database: DatabaseSync, email: string, blocked: boolean) {
  const address = email.trim().toLowerCase();
  if (blocked) database.prepare("INSERT OR IGNORE INTO team_blocked_account (email, at) VALUES (?, ?)").run(address, new Date().toISOString());
  else database.prepare("DELETE FROM team_blocked_account WHERE email = ?").run(address);
}

export function listBlocked(database: DatabaseSync): { teams: { id: string; name: string }[]; accounts: string[] } {
  const accounts = database.prepare("SELECT email FROM team_blocked_account ORDER BY at DESC").all() as { email: string }[];
  return {
    teams: database.prepare("SELECT id, name FROM team WHERE blocked = 1 ORDER BY name").all() as { id: string; name: string }[],
    accounts: accounts.map(({ email }) => email),
  };
}
