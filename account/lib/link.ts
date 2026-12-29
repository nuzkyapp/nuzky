import { createHash, randomBytes } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";

/** How long a code shown on a computer signs a phone in. */
export const LINK_SECONDS = 5 * 60;
/** Codes of one account that work at the same time. */
const LIVE_LINKS = 5;
/** A code answers how it ended for this long after its time. */
const KEPT_MS = 60 * 60 * 1000;

export type LinkState = { state: "waiting" | "used" | "expired"; device: string | null };

function hash(secret: string): string {
  return createHash("sha256").update(secret).digest("hex");
}

/** One row per code, by the hash of its secret. `device` is the phone that used it, `session_id` the session that phone's sign-in went through. */
export function createLinkTable(database: DatabaseSync) {
  database.exec(`CREATE TABLE IF NOT EXISTS link_code (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    secret_hash TEXT NOT NULL UNIQUE,
    computer TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    device TEXT,
    session_id TEXT
  ) STRICT;
  CREATE INDEX IF NOT EXISTS link_code_user ON link_code (user_id)`);
}

/** Makes a code and ends the account's oldest beyond LIVE_LINKS. The secret is only in the answer. */
export function createLink(database: DatabaseSync, userId: string, computer: string): { id: string; secret: string } {
  const id = randomBytes(16).toString("base64url");
  const secret = randomBytes(32).toString("base64url");
  const now = Date.now();
  database
    .prepare("INSERT INTO link_code (id, user_id, secret_hash, computer, expires_at) VALUES (?, ?, ?, ?, ?)")
    .run(id, userId, hash(secret), computer, now + LINK_SECONDS * 1000);
  database
    .prepare(
      `UPDATE link_code SET expires_at = ? WHERE rowid IN (
        SELECT rowid FROM link_code WHERE user_id = ? AND device IS NULL AND expires_at > ? ORDER BY rowid DESC LIMIT -1 OFFSET ?
      )`,
    )
    .run(now, userId, now, LIVE_LINKS);
  return { id, secret };
}

/** How the account's code `id` stands, or null when the account has none such. */
export function linkState(database: DatabaseSync, userId: string, id: string): LinkState | null {
  const row = database.prepare("SELECT device, expires_at AS expiresAt FROM link_code WHERE id = ? AND user_id = ?").get(id, userId) as
    | { device: string | null; expiresAt: number }
    | undefined;
  if (!row) return null;
  const state = row.device !== null ? "used" : row.expiresAt > Date.now() ? "waiting" : "expired";
  return { state, device: row.device };
}

/** Whose account the secret signs in to and which computer shows it, or null when it no longer works. */
export function peekLink(database: DatabaseSync, secret: string): { email: string; name: string; computer: string } | null {
  const row = database
    .prepare(
      `SELECT u.email, u.name, l.computer FROM link_code l JOIN "user" u ON u.id = l.user_id
       WHERE l.secret_hash = ? AND l.device IS NULL AND l.expires_at > ?`,
    )
    .get(hash(secret), Date.now());
  return (row as { email: string; name: string; computer: string } | undefined) ?? null;
}

/** Uses the secret up for `device` in one statement, so of two at once one gets the account. */
export function useLink(database: DatabaseSync, secret: string, device: string): { id: string; userId: string } | null {
  const row = database
    .prepare(
      "UPDATE link_code SET device = ? WHERE secret_hash = ? AND device IS NULL AND expires_at > ? RETURNING id, user_id AS userId",
    )
    .get(device, hash(secret), Date.now());
  return (row as { id: string; userId: string } | undefined) ?? null;
}

export function rememberLinkSession(database: DatabaseSync, id: string, sessionId: string) {
  database.prepare("UPDATE link_code SET session_id = ? WHERE id = ?").run(sessionId, id);
}

/**
 * Ends the sessions of codes whose phone has its tokens. Deleted here and not through the library, which would revoke
 * the access token with its session; through the foreign key the tokens only forget it.
 */
export function endLinkedSessions(database: DatabaseSync) {
  database
    .prepare(
      `DELETE FROM session WHERE id IN (SELECT session_id FROM link_code WHERE session_id IS NOT NULL)
       AND id IN (SELECT sessionId FROM oauthAccessToken WHERE sessionId IS NOT NULL)`,
    )
    .run();
}

/** Forgets codes an hour after their time, with a session whose phone never asked for its tokens. */
export function forgetOldLinks(database: DatabaseSync, now = Date.now()) {
  const before = now - KEPT_MS;
  database.prepare("DELETE FROM session WHERE id IN (SELECT session_id FROM link_code WHERE expires_at < ?)").run(before);
  database.prepare("DELETE FROM link_code WHERE expires_at < ?").run(before);
}
