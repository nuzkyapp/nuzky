import { createHash, randomUUID } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import type { Readable } from "node:stream";
import type { Bucket } from "./bucket";
import { isRefused, Refused } from "./refused";
import { enter, limitBytes, usedBytes } from "./teams";
import { inTransaction } from "./transaction";

const DAY_MS = 24 * 60 * 60 * 1000;
/** An uploaded file no item names yet waits this long for one. */
const UNNAMED_MS = DAY_MS;
/** Files that travel at once, so that they never take all the server has. */
const STREAMS = 32;
const STREAMS_PER_ACCOUNT = 6;

const keyOf = (teamId: string, sha256: string) => `team/${teamId}/${sha256}`;
const uploadKey = (teamId: string, id: string) => `team/${teamId}/upload-${id}`;

export function filesUnavailable(): Refused {
  return new Refused(503, "FILES_UNAVAILABLE", {}, 60);
}

/** The files of the teams. What is under way is in memory, so there must be one of it. */
export function createTeamFiles(database: DatabaseSync, bucket: Bucket | null) {
  const uploading = new Set<string>();
  const turns = new Map<string, Promise<void>>();
  const streams = new Map<string, number>();
  let open = 0;

  /** One at a time for each key: otherwise removing an old object could remove the new one just put in its place. */
  function inTurn<T>(key: string, work: () => Promise<T>): Promise<T> {
    const result = (turns.get(key) ?? Promise.resolve()).then(work);
    const settled = result.then(
      () => {},
      () => {},
    );
    turns.set(key, settled);
    void settled.then(() => turns.get(key) === settled && turns.delete(key));
    return result;
  }

  function sizeOf(teamId: string, sha256: string): number | null {
    const row = database.prepare("SELECT size FROM team_file WHERE team_id = ? AND sha256 = ?").get(teamId, sha256) as { size: number } | undefined;
    return row?.size ?? null;
  }

  function stream(userId: string): () => void {
    const mine = streams.get(userId) ?? 0;
    if (open >= STREAMS || mine >= STREAMS_PER_ACCOUNT) throw new Refused(429, "TOO_MANY_STREAMS", {}, 5);
    open++;
    streams.set(userId, mine + 1);
    let ended = false;
    return () => {
      if (ended) return;
      ended = true;
      open--;
      const left = (streams.get(userId) ?? 1) - 1;
      if (left) streams.set(userId, left);
      else streams.delete(userId);
    };
  }

  async function sweep() {
    if (!bucket) return;
    for (const { key } of database.prepare("SELECT key FROM team_garbage").all() as { key: string }[]) {
      try {
        await inTurn(key, async () => {
          const [, teamId, sha256] = key.split("/");
          if (sizeOf(teamId, sha256) === null) await bucket.remove(key);
          database.prepare("DELETE FROM team_garbage WHERE key = ?").run(key);
        });
      } catch (error) {
        console.error("Removing a file of a team from the bucket failed:", error instanceof Error ? error.message : "unknown");
      }
    }
  }

  /** Lets go of the files no item, trash or upload names, and removes them from the bucket after the answer. */
  function release() {
    inTransaction(database, () => {
      const names = ["team_item", "team_replaced", "team_upload"].map(
        (table) => `NOT EXISTS (SELECT 1 FROM ${table} n WHERE n.team_id = team_file.team_id AND n.sha256 = team_file.sha256)`,
      );
      const freed = database.prepare(`DELETE FROM team_file WHERE ${names.join(" AND ")} RETURNING team_id AS teamId, sha256`).all() as {
        teamId: string;
        sha256: string;
      }[];
      const garbage = database.prepare("INSERT OR IGNORE INTO team_garbage (key) VALUES (?)");
      for (const { teamId, sha256 } of freed) garbage.run(keyOf(teamId, sha256));
    });
    void sweep();
  }

  const insertUpload = database.prepare("INSERT INTO team_upload (id, team_id, user_id, sha256, size, stored, at) VALUES (?, ?, ?, ?, ?, ?, ?)");

  /** Takes room for the upload, or answers null when the team has the file: then it is only kept until an item names it. */
  function reserve(userId: string, teamId: string, sha256: string, size: number): string | null {
    return inTransaction(database, () => {
      const id = randomUUID();
      const now = new Date().toISOString();
      const stored = sizeOf(teamId, sha256);
      if (stored !== null) {
        database.prepare("DELETE FROM team_upload WHERE team_id = ? AND user_id = ? AND sha256 = ? AND stored = 1").run(teamId, userId, sha256);
        insertUpload.run(id, teamId, userId, sha256, stored, 1, now);
        return null;
      }
      const [used, limit] = [usedBytes(database, teamId), limitBytes(database, teamId)];
      insertUpload.run(id, teamId, userId, sha256, size, 0, now);
      if (usedBytes(database, teamId) > limit) throw new Refused(409, "STORAGE_FULL", { usedBytes: used, limitBytes: limit });
      return id;
    });
  }

  /** Counts and hashes what comes, and stops at the size it was announced with. */
  async function* measured(body: Readable, size: number, digest: (hash: string) => void): AsyncGenerator<Buffer> {
    const hash = createHash("sha256");
    let read = 0;
    for await (const chunk of body.iterator({ destroyOnReturn: false }) as AsyncIterable<Buffer>) {
      read += chunk.byteLength;
      if (read > size) throw new Refused(422, "HASH_MISMATCH");
      hash.update(chunk);
      yield chunk;
    }
    if (read !== size) throw new Refused(422, "HASH_MISMATCH");
    digest(hash.digest("hex"));
  }

  function failed(doing: string, error: unknown, givenUp: boolean): Refused {
    if (!givenUp) console.error(`${doing} a file of a team failed:`, error instanceof Error ? error.message : "unknown");
    return filesUnavailable();
  }

  /** Its file may be in place already, when the server ended or the bucket's answer got lost at that moment. */
  function dropUpload(teamId: string, id: string) {
    const garbage = database.prepare("INSERT OR IGNORE INTO team_garbage (key) VALUES (?)");
    garbage.run(uploadKey(teamId, id));
    const unfinished = database.prepare("DELETE FROM team_upload WHERE id = ? AND stored = 0 RETURNING sha256").get(id) as { sha256: string } | undefined;
    if (unfinished) garbage.run(keyOf(teamId, unfinished.sha256));
  }

  /** Gives back the room of an upload that did not become a file, and removes its bytes either way. */
  function discard(teamId: string, id: string) {
    uploading.delete(id);
    inTransaction(database, () => dropUpload(teamId, id));
    void sweep();
  }

  type Upload = { userId: string; teamId: string; sha256: string; size: number; id: string; upload: string };

  function publish(to: Bucket, { userId, teamId, sha256, size, id, upload }: Upload): Promise<void> {
    const key = keyOf(teamId, sha256);
    return inTurn(key, async () => {
      enter(database, userId, teamId);
      if (sizeOf(teamId, sha256) === null)
        await to.copy(upload, key).catch((error) => {
          throw failed("Publishing", error, false);
        });
      try {
        enter(database, userId, teamId);
      } catch (error) {
        database.prepare("INSERT OR IGNORE INTO team_garbage (key) VALUES (?)").run(key);
        throw error;
      }
      inTransaction(database, () => {
        database.prepare("INSERT OR IGNORE INTO team_file (team_id, sha256, size) VALUES (?, ?, ?)").run(teamId, sha256, size);
        database.prepare("UPDATE team_upload SET stored = 1, at = ? WHERE id = ?").run(new Date().toISOString(), id);
        database.prepare("DELETE FROM team_garbage WHERE key = ?").run(key);
      });
    });
  }

  return {
    release,
    sweep,
    stream,
    requireMember: (userId: string, teamId: string) => void enter(database, userId, teamId),

    /** Whether the person's team has the file, and how large it is. */
    size(userId: string, teamId: string, sha256: string): number {
      enter(database, userId, teamId);
      if (!bucket) throw filesUnavailable();
      const size = sizeOf(teamId, sha256);
      if (size === null) throw new Refused(404, "NOT_FOUND");
      return size;
    },

    async read(teamId: string, sha256: string, start: number, end: number, signal: AbortSignal): Promise<Readable> {
      if (!bucket) throw filesUnavailable();
      try {
        return await bucket.get(keyOf(teamId, sha256), start, end, signal);
      } catch (error) {
        throw failed("Reading", error, signal.aborted);
      }
    },

    /**
     * Stores an upload. The bytes go under a key of their own as they come, and the file appears in the team only when
     * they have the hash they were announced with and the person is still in the team.
     */
    async store(userId: string, teamId: string, sha256: string, size: number, body: Readable) {
      enter(database, userId, teamId);
      if (!bucket) throw filesUnavailable();
      const end = sizeOf(teamId, sha256) === null ? stream(userId) : () => {};
      let id: string | null = null;
      try {
        id = reserve(userId, teamId, sha256, size);
        if (id === null) return;
        uploading.add(id);
        const upload = uploadKey(teamId, id);
        let hash = "";
        try {
          await bucket.put(upload, measured(body, size, (digest) => (hash = digest)), size);
        } catch (error) {
          throw isRefused(error) ? error : failed("Storing", error, body.errored !== null);
        }
        if (hash !== sha256) throw new Refused(422, "HASH_MISMATCH");
        await publish(bucket, { userId, teamId, sha256, size, id, upload });
      } finally {
        end();
        if (id !== null) discard(teamId, id);
      }
    },

    /** Forgets uploads that ended with the server or that no item came for, and empties what was in the trash long enough. */
    tidy(now = Date.now()) {
      inTransaction(database, () => {
        const unfinished = database.prepare("SELECT id, team_id AS teamId FROM team_upload WHERE stored = 0").all() as { id: string; teamId: string }[];
        for (const { id, teamId } of unfinished) if (!uploading.has(id)) dropUpload(teamId, id);
        database.prepare("DELETE FROM team_upload WHERE stored = 1 AND at < ?").run(new Date(now - UNNAMED_MS).toISOString());
      });
      release();
    },
  };
}

export type TeamFiles = ReturnType<typeof createTeamFiles>;
