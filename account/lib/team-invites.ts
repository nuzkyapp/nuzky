import { createHash, createHmac, randomBytes, randomInt, randomUUID, timingSafeEqual } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import type { Config } from "./config";
import { requestCounter } from "./limit";
import { codeMessage, inviteMessage, type Mailer } from "./mail";
import { invalid, notFound, Refused } from "./refused";
import { addMember, enter, isAccountBlocked, personName, type Person } from "./teams";
import { inTransaction } from "./transaction";

const DAY_MS = 24 * 60 * 60 * 1000;
const HOUR_MS = 60 * 60 * 1000;
export const INVITE_DAYS = 7;
const CODE_MS = 10 * 60 * 1000;
const CODE_TRIES = 3;
/** Invitations a day. They leave from the domain the sign-in codes leave from, which must not end as spam. */
const PER_ACCOUNT = 40;
const PER_TEAM = 40;
const PER_ADDRESS = 5;
const EMAIL = /^[^\s@<>()[\]\\,;:"]+@[^\s@<>()[\]\\,;:"]+\.[^\s@<>()[\]\\,;:"]+$/;

export type Invite = { id: string; email: string; expiresAt: string };
/** What the page an invitation opens may say to whoever has its link. */
export type OpenInvite = Invite & { teamId: string; team: string; inviter: string };

function hash(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

/** The invitations of the teams. What it counts is in memory, so there must be one of it. */
export function createInvites(database: DatabaseSync, config: Config, mail: Mailer) {
  const waits = {
    account: requestCounter(PER_ACCOUNT, DAY_MS),
    team: requestCounter(PER_TEAM, DAY_MS),
    address: requestCounter(PER_ADDRESS, DAY_MS),
    codesOfAccount: requestCounter(10, HOUR_MS),
    codesOfAddress: requestCounter(5, HOUR_MS),
  };

  /** The team the person joined with the link, while they are in it, for a request sent again after its answer got lost. */
  function joined(token: string | undefined, userId: string): { team: string; invite: string } | null {
    const used =
      token && database.prepare("SELECT team_id AS team, invite_id AS invite FROM team_invite_used WHERE token_hash = ? AND user_id = ?").get(hash(token), userId);
    const found = (used || null) as { team: string; invite: string } | null;
    return found && isIn(found.team, userId) ? found : null;
  }

  /** Uses the invitation up, and remembers for whom. */
  function spend(invite: OpenInvite, token: string | undefined, userId: string) {
    if (!database.prepare("DELETE FROM team_invite WHERE id = ?").run(invite.id).changes) throw new Refused(404, "INVITE_GONE");
    database
      .prepare("INSERT OR REPLACE INTO team_invite_used (token_hash, user_id, invite_id, team_id, at) VALUES (?, ?, ?, ?, ?)")
      .run(hash(token ?? ""), userId, invite.id, invite.teamId, new Date().toISOString());
  }

  function refuseWhenOver(code: string, ...seconds: number[]) {
    const wait = Math.max(...seconds);
    if (wait) throw new Refused(429, code, {}, wait);
  }

  async function send(message: Parameters<Mailer>[0]) {
    try {
      await mail(message);
    } catch (error) {
      console.error("Sending an email of a team failed:", error instanceof Error ? error.message : "unknown");
      throw new Refused(502, "MAIL_FAILED");
    }
  }

  /** The invitation of a link that still works, or null. */
  function open(token: string | undefined): OpenInvite | null {
    if (!token) return null;
    const found = database
      .prepare(
        `SELECT i.id, i.email, i.expires_at AS expiresAt, i.inviter, t.id AS teamId, t.name AS team FROM team_invite i JOIN team t ON t.id = i.team_id
         WHERE i.token_hash = ? AND i.expires_at > ? AND t.blocked = 0`,
      )
      .get(hash(token), new Date().toISOString());
    return (found as OpenInvite | undefined) ?? null;
  }

  /** The invitation the page showed, by its link: another one opened in the same browser meanwhile is not it. */
  function shown(token: string | undefined, id: unknown): OpenInvite {
    const invite = open(token);
    if (!invite || invite.id !== id) throw new Refused(404, "INVITE_GONE");
    return invite;
  }

  function isIn(teamId: string, userId: string): boolean {
    return database.prepare("SELECT 1 FROM team_member WHERE team_id = ? AND user_id = ?").get(teamId, userId) !== undefined;
  }

  const hashCode = (invite: string, userId: string, code: string) =>
    createHmac("sha256", config.secret).update(`team-invite:${invite}:${userId}:${code}`).digest();

  function checkCode(invite: string, userId: string, code: unknown) {
    if (typeof code !== "string" || !/^\d{6}$/.test(code)) throw new Refused(400, "INVALID_OTP");
    const found = database
      .prepare(
        `UPDATE team_invite_code SET tries = tries + 1 WHERE invite_id = ? AND user_id = ? AND tries < ? AND expires_at > ?
         RETURNING code_hash AS codeHash`,
      )
      .get(invite, userId, CODE_TRIES, new Date().toISOString()) as { codeHash: string } | undefined;
    if (!found || !timingSafeEqual(Buffer.from(found.codeHash, "hex"), hashCode(invite, userId, code))) throw new Refused(400, "INVALID_OTP");
  }

  return {
    open,
    isIn,
    joined,

    /** Those of the team that still wait, for its admins. */
    list(teamId: string): Invite[] {
      return database
        .prepare("SELECT id, email, expires_at AS expiresAt FROM team_invite WHERE team_id = ? AND expires_at > ? ORDER BY expires_at, id")
        .all(teamId, new Date().toISOString()) as Invite[];
    },

    /** Emails an invitation. The one the address may have had stops working and gives its id to the new one. */
    async create(userId: string, teamId: string, address: unknown): Promise<Invite> {
      const email = typeof address === "string" ? address.trim().toLowerCase() : "";
      if (!EMAIL.test(email) || email.length > 254) throw new Refused(400, "INVALID_EMAIL");
      const admin = enter(database, userId, teamId, "admin");
      const { name } = database.prepare("SELECT name FROM team WHERE id = ?").get(teamId) as { name: string };
      const member = database
        .prepare('SELECT 1 FROM team_member m JOIN "user" u ON u.id = m.user_id WHERE m.team_id = ? AND lower(u.email) = ?')
        .get(teamId, email);
      if (member) throw new Refused(409, "ALREADY_MEMBER");
      refuseWhenOver("TOO_MANY_INVITES", waits.account(userId));
      refuseWhenOver("TOO_MANY_INVITES", waits.team(teamId));
      refuseWhenOver("TOO_MANY_INVITES", waits.address(email));

      const token = randomBytes(32).toString("base64url");
      const inviter = personName(admin);
      await send(inviteMessage(email, { team: name, inviter, inviterEmail: admin.email, days: INVITE_DAYS, url: `${config.baseURL}/invite/open?token=${token}` }));
      enter(database, userId, teamId, "admin");
      const expiresAt = new Date(Date.now() + INVITE_DAYS * DAY_MS).toISOString();
      return inTransaction(database, () => {
        const before = database.prepare("DELETE FROM team_invite WHERE team_id = ? AND email = ? RETURNING id").get(teamId, email) as { id: string } | undefined;
        const id = before?.id ?? randomUUID();
        database
          .prepare("INSERT INTO team_invite (id, team_id, email, token_hash, inviter, expires_at) VALUES (?, ?, ?, ?, ?, ?)")
          .run(id, teamId, email, hash(token), inviter, expiresAt);
        return { id, email, expiresAt };
      });
    },

    withdraw(teamId: string, id: string) {
      if (!database.prepare("DELETE FROM team_invite WHERE team_id = ? AND id = ?").run(teamId, id).changes) throw notFound();
    },

    /** Emails the invited address a code, with which a person signed in with another one shows that it is theirs. */
    async sendCode(person: Person, token: string | undefined, id: unknown) {
      const invite = shown(token, id);
      if (isAccountBlocked(database, person.email)) throw new Refused(403, "BLOCKED");
      refuseWhenOver("TOO_MANY_CODES", waits.codesOfAccount(person.id));
      refuseWhenOver("TOO_MANY_CODES", waits.codesOfAddress(invite.email));
      const code = String(randomInt(1_000_000)).padStart(6, "0");
      database
        .prepare("INSERT OR REPLACE INTO team_invite_code (invite_id, user_id, code_hash, expires_at) VALUES (?, ?, ?, ?)")
        .run(invite.id, person.id, hashCode(invite.id, person.id, code).toString("hex"), new Date(Date.now() + CODE_MS).toISOString());
      await send(codeMessage(invite.email, code, "invite"));
    },

    /** Uses the invitation up and lets the person in: the one with the invited address, or who has the code sent to it. */
    accept(person: Person & { emailVerified: boolean }, token: string | undefined, id: unknown, code: unknown): { team: string } {
      const already = joined(token, person.id);
      if (already && already.invite === id) return { team: already.team };
      const invite = shown(token, id);
      if (isAccountBlocked(database, person.email)) throw new Refused(403, "BLOCKED");
      const invited = person.emailVerified && person.email.toLowerCase() === invite.email;
      if (isIn(invite.teamId, person.id)) {
        if (!invited) throw new Refused(409, "ALREADY_MEMBER");
        inTransaction(database, () => spend(invite, token, person.id));
        return { team: invite.teamId };
      }
      if (!invited) {
        if (code === undefined) throw invalid();
        checkCode(invite.id, person.id, code);
      }
      return inTransaction(database, () => {
        spend(invite, token, person.id);
        addMember(database, invite.teamId, person.id, "member");
        return { team: invite.teamId };
      });
    },

    tidy() {
      database.prepare("DELETE FROM team_invite_used WHERE at < ?").run(new Date(Date.now() - DAY_MS).toISOString());
      const now = new Date().toISOString();
      database.prepare("DELETE FROM team_invite WHERE expires_at < ?").run(now);
      database.prepare("DELETE FROM team_invite_code WHERE expires_at < ?").run(now);
    },
  };
}
