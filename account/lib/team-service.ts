import type { DatabaseSync } from "node:sqlite";
import { createBucket } from "./bucket";
import type { Config } from "./config";
import { requestCounter } from "./limit";
import type { Mailer } from "./mail";
import { createTeamFiles } from "./team-files";
import { createInvites } from "./team-invites";
import { emptyTrash, tidyHistory } from "./team-items";
import { deleteTeam, forgetClosedReports, tidyPeople } from "./teams";

const MINUTE_MS = 60 * 1000;
/** Requests a minute. A whole office may share one address, and a new member's app downloads the library at once. */
const PER_ADDRESS = 1200;
const PER_ACCOUNT = 600;
const REPORTS_PER_DAY = 20;

/** Everything of the teams that lives as long as the server, made once at its start. */
export function createTeamService(database: DatabaseSync, config: Config, mail: Mailer) {
  const files = createTeamFiles(database, createBucket(config.teamFiles));
  const invites = createInvites(database, config, mail);
  return {
    database,
    files,
    invites,
    limitBytes: config.teamLimitBytes,
    waits: {
      address: requestCounter(PER_ADDRESS, MINUTE_MS),
      account: requestCounter(PER_ACCOUNT, MINUTE_MS),
      reports: requestCounter(REPORTS_PER_DAY, 24 * 60 * MINUTE_MS),
    },
    deleteTeam(teamId: string) {
      deleteTeam(database, teamId);
      void files.sweep();
    },
    accountDeleted() {
      tidyPeople(database);
      void files.sweep();
    },
    tidy(now = Date.now()) {
      tidyPeople(database);
      invites.tidy();
      emptyTrash(database, { now });
      tidyHistory(database, now);
      forgetClosedReports(database, now);
      files.tidy(now);
    },
  };
}

export type TeamService = ReturnType<typeof createTeamService>;
