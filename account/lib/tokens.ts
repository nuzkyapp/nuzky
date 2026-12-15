import type { DatabaseSync } from "node:sqlite";

/**
 * Forgets refresh tokens past their 30 days, which the token endpoint refuses anyway, and through the foreign key
 * the access tokens they issued. Every renewal leaves the rotated token behind, so without this they pile up forever.
 */
export function forgetExpiredTokens(database: DatabaseSync, now = Date.now()) {
  database.prepare("DELETE FROM oauthRefreshToken WHERE expiresAt < ?").run(new Date(now).toISOString());
}
