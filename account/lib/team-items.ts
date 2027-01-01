import type { DatabaseSync } from "node:sqlite";
import { invalid, notFound, Refused } from "./refused";
import { isLine } from "./teams";
import { inTransaction } from "./transaction";

const DAY_MS = 24 * 60 * 60 * 1000;
export const TRASH_DAYS = 30;
const HISTORY_DAYS = 90;
const HISTORY_LIMIT = 500;
const MAX_ITEMS = 5000;
const LONG_META = 64 * 1024;
const SHORT_META = 16 * 1024;
/** All that a team's items say, and all that their history says. The list is one answer and the database shares its disk with signing in. */
const MAX_TEXT = 16 * 1024 * 1024;
const MAX_HISTORY_TEXT = 64 * 1024 * 1024;
const MAX_NAME = 120;
const HASH = /^[0-9a-f]{64}$/;
const CHANGE_ID = /^[0-9a-f-]{36}$/;
const UTC_TIME = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,9})?(Z|\+00:00)$/;

const KINDS: Record<string, { file: boolean; meta: number }> = {
  rule: { file: false, meta: LONG_META },
  setting: { file: false, meta: SHORT_META },
  "caption-style": { file: false, meta: LONG_META },
  "youtube-song": { file: false, meta: SHORT_META },
  image: { file: true, meta: SHORT_META },
  sound: { file: true, meta: SHORT_META },
  template: { file: true, meta: SHORT_META },
  font: { file: true, meta: SHORT_META },
  lut: { file: true, meta: SHORT_META },
};

export type Item = {
  id: string;
  kind: string;
  name: string;
  meta: unknown;
  sha256: string | null;
  size: number | null;
  revision: number;
  seq: number;
  author: string;
  updatedAt: string;
  deletedAt: string | null;
};

type Content = { name: string; meta: string; sha256: string | null };
type Stored = Content & { kind: string; revision: number; lastRevision: number; changedAt: string; deletedAt: string | null };
/** What a change is over, and when it was made. `id` is the same when the app sends it again. */
type Over = { id: string; revision: number; changedAt: string };
type Change = Content & Over & { kind: string };

const ITEMS = `SELECT i.id, i.kind, i.name, i.meta, i.sha256, f.size, i.revision, i.seq, i.author, i.changed_at AS updatedAt, i.deleted_at AS deletedAt
  FROM team_item i LEFT JOIN team_file f ON f.team_id = i.team_id AND f.sha256 = i.sha256`;

function read(row: unknown): Item {
  const item = row as Item & { meta: string };
  return { ...item, meta: JSON.parse(item.meta) };
}

function readItem(database: DatabaseSync, teamId: string, itemId: string): Item {
  return read(database.prepare(`${ITEMS} WHERE i.team_id = ? AND i.id = ?`).get(teamId, itemId));
}

function find(database: DatabaseSync, teamId: string, itemId: string): Stored | undefined {
  return database
    .prepare(
      `SELECT kind, name, meta, sha256, revision, last_revision AS lastRevision, changed_at AS changedAt, deleted_at AS deletedAt
       FROM team_item WHERE team_id = ? AND id = ?`,
    )
    .get(teamId, itemId) as Stored | undefined;
}

function existing(database: DatabaseSync, teamId: string, itemId: string): Stored {
  const item = find(database, teamId, itemId);
  if (!item) throw notFound();
  return item;
}

function nextSeq(database: DatabaseSync, teamId: string): number {
  return (database.prepare("UPDATE team SET seq = seq + 1 WHERE id = ? RETURNING seq").get(teamId) as { seq: number }).seq;
}

/** The items changed after `since` with the ones purged, or the whole list when the server can't tell what changed since. */
export function listItems(database: DatabaseSync, teamId: string, since: number) {
  const { seq, before } = database.prepare("SELECT seq, gone_before AS before FROM team WHERE id = ?").get(teamId) as { seq: number; before: number };
  const reset = since <= 0 || since > seq || since < before;
  const items = database.prepare(`${ITEMS} WHERE i.team_id = ? AND i.seq > ? ORDER BY i.seq`).all(teamId, reset ? 0 : since);
  const gone = reset ? [] : (database.prepare("SELECT item_id AS id FROM team_gone WHERE team_id = ? AND seq > ? ORDER BY seq").all(teamId, since) as { id: string }[]);
  return { seq, reset, items: items.map(read), gone: gone.map(({ id }) => id) };
}

/** Reads which change the app made over which revision. A time ahead of the server's counts as now. */
export function readOver({ id, revision, changedAt }: Record<string, unknown>, now = Date.now()): Over {
  const at = typeof changedAt === "string" && UTC_TIME.test(changedAt) ? Date.parse(changedAt) : NaN;
  if (typeof id !== "string" || !CHANGE_ID.test(id) || Number.isNaN(at)) throw invalid();
  if (typeof revision !== "number" || !Number.isSafeInteger(revision) || revision < 0) throw invalid();
  return { id, revision, changedAt: new Date(Math.min(at, now)).toISOString() };
}

/** Reads what the app wants an item to be. */
export function readChange(body: Record<string, unknown>): Change {
  const over = readOver(body);
  const { kind, name, meta, sha256 = null } = body;
  const rules = typeof kind === "string" && Object.hasOwn(KINDS, kind) ? KINDS[kind] : null;
  if (!rules || typeof kind !== "string") throw invalid();
  if (!isLine(name, MAX_NAME) && !(kind === "rule" && name === "")) throw invalid();
  if (typeof meta !== "object" || meta === null || Array.isArray(meta)) throw invalid();
  if (rules.file ? typeof sha256 !== "string" || !HASH.test(sha256) : sha256 !== null) throw invalid();
  const text = JSON.stringify(meta);
  if (Buffer.byteLength(text) > rules.meta) throw new Refused(413, "TOO_LARGE");
  return { ...over, kind, name: name as string, meta: text, sha256: sha256 as string | null };
}

function hasFile(database: DatabaseSync, teamId: string, sha256: string): boolean {
  return database.prepare("SELECT 1 FROM team_file WHERE team_id = ? AND sha256 = ?").get(teamId, sha256) !== undefined;
}

function keepRevision(database: DatabaseSync, teamId: string, itemId: string, revision: number, content: Content, author: string, changedAt: string, won: boolean) {
  database
    .prepare(
      `INSERT INTO team_revision (team_id, item_id, revision, name, meta, sha256, author, changed_at, stored_at, won)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    )
    .run(teamId, itemId, revision, content.name, content.meta, content.sha256, author, changedAt, new Date().toISOString(), won ? 1 : 0);
}

/** Keeps the file an item no longer has as long as the trash. */
function trashFile(database: DatabaseSync, teamId: string, itemId: string, sha256: string) {
  database.prepare("INSERT OR REPLACE INTO team_replaced (team_id, item_id, sha256, at) VALUES (?, ?, ?, ?)").run(teamId, itemId, sha256, new Date().toISOString());
}

/** Makes `content` what the item is now, out of the trash if it was there. */
function put(database: DatabaseSync, teamId: string, itemId: string, kind: string, content: Content, author: string, changedAt: string): number {
  const before = find(database, teamId, itemId);
  const revision = (before?.lastRevision ?? 0) + 1;
  database
    .prepare(
      `INSERT INTO team_item (team_id, id, kind, name, meta, sha256, revision, last_revision, seq, author, changed_at)
       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, ?9, ?10)
       ON CONFLICT DO UPDATE SET name = ?4, meta = ?5, sha256 = ?6, revision = ?7, last_revision = ?7, seq = ?8, author = ?9, changed_at = ?10, deleted_at = NULL`,
    )
    .run(teamId, itemId, kind, content.name, content.meta, content.sha256, revision, nextSeq(database, teamId), author, changedAt);
  keepRevision(database, teamId, itemId, revision, content, author, changedAt, true);
  if (before?.sha256 && before.sha256 !== content.sha256) trashFile(database, teamId, itemId, before.sha256);
  if (content.sha256) database.prepare("DELETE FROM team_replaced WHERE team_id = ? AND item_id = ? AND sha256 = ?").run(teamId, itemId, content.sha256);
  return revision;
}

/** What a change of the app's came to: the item as it is now, none once it is deleted for good, and the revision the change made, null when a later one of somebody else's stays. */
export type Taken = { item: Item | null; made: number | null };

/** Takes a change of the app's once: sent again, it changes nothing and answers the revision it made then. */
function take(database: DatabaseSync, teamId: string, itemId: string, over: Over, change: () => number | null): Taken {
  return inTransaction(database, () => {
    const before = database.prepare("SELECT made FROM team_change WHERE team_id = ? AND id = ?").get(teamId, over.id) as { made: number | null } | undefined;
    const made = before ? before.made : change();
    if (!before) database.prepare("INSERT INTO team_change (team_id, id, made, at) VALUES (?, ?, ?, ?)").run(teamId, over.id, made, new Date().toISOString());
    return { item: find(database, teamId, itemId) ? readItem(database, teamId, itemId) : null, made };
  });
}

function makeRoom(database: DatabaseSync, teamId: string, itemId: string, meta: string) {
  const { items, text } = database
    .prepare("SELECT count(*) AS items, coalesce(sum(length(meta)), 0) AS text FROM team_item WHERE team_id = ? AND id <> ?")
    .get(teamId, itemId) as { items: number; text: number };
  if (items >= MAX_ITEMS || text + meta.length > MAX_TEXT) throw new Refused(409, "TOO_MANY_ITEMS");
}

/**
 * Writes an item over the revision the app has. When someone changed it meanwhile the later change wins, and the
 * history keeps both, the beaten one marked.
 */
export function writeItem(database: DatabaseSync, teamId: string, userId: string, author: string, itemId: string, change: Change): Taken {
  return take(database, teamId, itemId, change, () => {
    const current = find(database, teamId, itemId);
    if (current && current.kind !== change.kind) throw invalid();
    if (!current && database.prepare("SELECT 1 FROM team_gone WHERE team_id = ? AND item_id = ?").get(teamId, itemId)) throw new Refused(410, "GONE");
    if (change.sha256 && !hasFile(database, teamId, change.sha256)) throw new Refused(409, "NO_FILE");

    makeRoom(database, teamId, itemId, change.meta);
    if (change.sha256) database.prepare("DELETE FROM team_upload WHERE team_id = ? AND user_id = ? AND sha256 = ? AND stored = 1").run(teamId, userId, change.sha256);
    const stale = current !== undefined && current.revision !== change.revision;
    if (current && stale && change.changedAt <= current.changedAt) {
      const revision = current.lastRevision + 1;
      keepRevision(database, teamId, itemId, revision, change, author, change.changedAt, false);
      database.prepare("UPDATE team_item SET last_revision = ? WHERE team_id = ? AND id = ?").run(revision, teamId, itemId);
      if (change.sha256 && change.sha256 !== current.sha256) trashFile(database, teamId, itemId, change.sha256);
      return null;
    }
    if (stale)
      database
        .prepare(
          `UPDATE team_revision SET won = 0 WHERE team_id = ?1 AND item_id = ?2
           AND revision = (SELECT max(revision) FROM team_revision WHERE team_id = ?1 AND item_id = ?2 AND won = 1)`,
        )
        .run(teamId, itemId);
    return put(database, teamId, itemId, change.kind, change, author, change.changedAt);
  });
}

/**
 * Moves the item to the trash or back, as a new revision, so a change made offline before that does not undo it. Nor does
 * a move made offline undo what somebody did with the item later.
 */
function setDeleted(database: DatabaseSync, teamId: string, itemId: string, over: Over, deleted: boolean): Taken {
  return take(database, teamId, itemId, over, () => {
    const current = existing(database, teamId, itemId);
    if (current.revision !== over.revision && over.changedAt <= current.changedAt) return null;
    const revision = current.lastRevision + 1;
    database
      .prepare("UPDATE team_item SET deleted_at = ?, changed_at = ?, seq = ?, revision = ?, last_revision = ? WHERE team_id = ? AND id = ?")
      .run(deleted ? (current.deletedAt ?? new Date().toISOString()) : null, over.changedAt, nextSeq(database, teamId), revision, revision, teamId, itemId);
    return revision;
  });
}

export const trashItem = (database: DatabaseSync, teamId: string, itemId: string, over: Over) => setDeleted(database, teamId, itemId, over, true);
export const restoreItem = (database: DatabaseSync, teamId: string, itemId: string, over: Over) => setDeleted(database, teamId, itemId, over, false);

function purge(database: DatabaseSync, teamId: string, itemId: string) {
  database.prepare("DELETE FROM team_item WHERE team_id = ? AND id = ?").run(teamId, itemId);
  database
    .prepare("INSERT OR REPLACE INTO team_gone (team_id, item_id, seq, at) VALUES (?, ?, ?, ?)")
    .run(teamId, itemId, nextSeq(database, teamId), new Date().toISOString());
}

/** Deletes an item in the trash with its history for good. Its files wait for `releaseFiles`. */
export function purgeItem(database: DatabaseSync, teamId: string, itemId: string) {
  inTransaction(database, () => {
    if (!existing(database, teamId, itemId).deletedAt) throw new Refused(409, "NOT_IN_TRASH");
    purge(database, teamId, itemId);
  });
}

/** Empties the trash of a team, or of every team what lies there for longer than TRASH_DAYS. */
export function emptyTrash(database: DatabaseSync, only: { teamId: string } | { now: number }) {
  const [team, before] = "teamId" in only ? [only.teamId, "9999"] : [null, new Date(only.now - TRASH_DAYS * DAY_MS).toISOString()];
  inTransaction(database, () => {
    const trashed = database
      .prepare("SELECT team_id AS teamId, id FROM team_item WHERE deleted_at < ?1 AND (?2 IS NULL OR team_id = ?2)")
      .all(before, team) as { teamId: string; id: string }[];
    for (const { teamId, id } of trashed) purge(database, teamId, id);
    database.prepare("DELETE FROM team_replaced WHERE at < ?1 AND (?2 IS NULL OR team_id = ?2)").run(before, team);
  });
}

export function itemHistory(database: DatabaseSync, teamId: string, itemId: string) {
  existing(database, teamId, itemId);
  const rows = database
    .prepare(
      `SELECT r.revision, r.name, r.meta, r.sha256, r.author, r.changed_at AS at, r.won, r.sha256 IS NOT NULL AND f.sha256 IS NULL AS fileGone
       FROM team_revision r LEFT JOIN team_file f ON f.team_id = r.team_id AND f.sha256 = r.sha256
       WHERE r.team_id = ? AND r.item_id = ? ORDER BY r.revision DESC LIMIT ?`,
    )
    .all(teamId, itemId, HISTORY_LIMIT) as (Content & { revision: number; author: string; at: string; won: number; fileGone: number })[];
  return rows.map((row) => ({ ...row, meta: JSON.parse(row.meta), won: row.won === 1, fileGone: row.fileGone === 1 }));
}

/** Makes an older revision the item's newest one. */
export function revertItem(database: DatabaseSync, teamId: string, author: string, itemId: string, revision: unknown): Item {
  if (typeof revision !== "number" || !Number.isSafeInteger(revision)) throw invalid();
  return inTransaction(database, () => {
    const { kind } = existing(database, teamId, itemId);
    const content = database
      .prepare("SELECT name, meta, sha256 FROM team_revision WHERE team_id = ? AND item_id = ? AND revision = ?")
      .get(teamId, itemId, revision) as Content | undefined;
    if (!content) throw notFound();
    if (content.sha256 && !hasFile(database, teamId, content.sha256)) throw new Refused(409, "FILE_GONE");
    makeRoom(database, teamId, itemId, content.meta);
    put(database, teamId, itemId, kind, content, author, new Date().toISOString());
    return readItem(database, teamId, itemId);
  });
}

/**
 * Forgets revisions older than HISTORY_DAYS, beyond the newest HISTORY_LIMIT of an item or beyond MAX_HISTORY_TEXT of a
 * team, but never the one an item is at now, and which items were purged and which changes taken
 * HISTORY_DAYS ago.
 */
export function tidyHistory(database: DatabaseSync, now = Date.now()) {
  const before = new Date(now - HISTORY_DAYS * DAY_MS).toISOString();
  inTransaction(database, () => {
    database
      .prepare(
        `DELETE FROM team_revision WHERE rowid IN (
          SELECT id FROM (
            SELECT rowid AS id, stored_at, won,
              ROW_NUMBER() OVER (PARTITION BY team_id, item_id ORDER BY revision DESC) AS newest,
              ROW_NUMBER() OVER (PARTITION BY team_id, item_id, won ORDER BY revision DESC) AS newest_alike,
              SUM(length(meta)) OVER (PARTITION BY team_id ORDER BY stored_at DESC, rowid DESC) AS text
            FROM team_revision
          ) WHERE NOT (won = 1 AND newest_alike = 1) AND (stored_at < ? OR newest > ? OR text > ?)
        )`,
      )
      .run(before, HISTORY_LIMIT, MAX_HISTORY_TEXT);
    database
      .prepare("UPDATE team SET gone_before = max(gone_before, coalesce((SELECT max(seq) FROM team_gone WHERE team_id = team.id AND at < ?), 0))")
      .run(before);
    database.prepare("DELETE FROM team_gone WHERE at < ?").run(before);
    database.prepare("DELETE FROM team_change WHERE at < ?").run(before);
  });
}
