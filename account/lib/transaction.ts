import type { DatabaseSync } from "node:sqlite";

/** Runs `work` as one transaction, which a thrown error takes back. It must not wait: the whole server shares the connection. */
export function inTransaction<T>(database: DatabaseSync, work: () => T): T {
  database.exec("BEGIN IMMEDIATE");
  try {
    const result = work();
    database.exec("COMMIT");
    return result;
  } catch (error) {
    database.exec("ROLLBACK");
    throw error;
  }
}
