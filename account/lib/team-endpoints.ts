import { getIP } from "better-auth/api";
import { answer, fields, unauthorized, unknown } from "./app-endpoints";
import { bodyWithin } from "./body";
import { invalid, isRefused, notFound, Refused, refusedHeaders } from "./refused";
import { getServer } from "./server";
import { emptyTrash, itemHistory, listItems, purgeItem, readChange, readOver, restoreItem, revertItem, trashItem, writeItem } from "./team-items";
import { filesUnavailable } from "./team-files";
import type { TeamService } from "./team-service";
import {
  createTeam,
  enter,
  listMembers,
  listTeams,
  MAX_TEAMS,
  personName,
  readTeam,
  removeMember,
  renameTeam,
  report,
  requireUnblocked,
  setRole,
  type Role,
} from "./teams";

const MAX_BODY_BYTES = 256 * 1024;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

type Asked = {
  teams: TeamService;
  userId: string;
  /** The team of the address and what follows it: `/teams/<team>/items/<one>`. */
  team: string;
  one: string;
  search: URLSearchParams;
  body: () => Promise<Record<string, unknown>>;
};
type Handler = (asked: Asked) => unknown;

/** Lets only people of the team through, before anything else of the request is looked at. */
function inTeam(need: Role, handler: Handler): Handler {
  return (asked) => {
    enter(asked.teams.database, asked.userId, asked.team, need);
    return handler(asked);
  };
}

/** Reads the body and lets the person through once more, since they may have been removed while it came. */
async function bodyInTeam({ teams, userId, team, body }: Asked, need: Role = "member") {
  const given = await body();
  return { given, person: enter(teams.database, userId, team, need) };
}

function since(search: URLSearchParams): number {
  const value = Number(search.get("since") ?? 0);
  return Number.isSafeInteger(value) ? value : 0;
}

/** Files come here only in the moment before `serveTeamFiles` takes them over at the server's start. */
function fileBeforeStart(): never {
  throw filesUnavailable();
}

const ROUTES: Record<string, Handler> = {
  "GET /teams": ({ teams, userId }) => {
    requireUnblocked(teams.database, userId);
    return { teams: listTeams(teams.database, userId), maxTeams: MAX_TEAMS };
  },
  "POST /teams": async ({ teams, userId, body }) => createTeam(teams.database, userId, (await body()).name, teams.limitBytes),

  "GET /teams/:team": inTeam("member", ({ teams, userId, team: id }) => {
    const team = readTeam(teams.database, userId, id);
    return { team, members: listMembers(teams.database, userId, id), ...(team.role === "admin" ? { invites: teams.invites.list(id) } : {}) };
  }),
  "PUT /teams/:team": inTeam("admin", async (asked) => {
    const { given } = await bodyInTeam(asked, "admin");
    renameTeam(asked.teams.database, asked.team, given.name);
    return readTeam(asked.teams.database, asked.userId, asked.team);
  }),
  "DELETE /teams/:team": inTeam("admin", ({ teams, team }) => {
    teams.deleteTeam(team);
    return {};
  }),

  "PUT /teams/:team/members/:one": inTeam("admin", async (asked) => {
    const { given } = await bodyInTeam(asked, "admin");
    setRole(asked.teams.database, asked.team, asked.one, given.role);
    return {};
  }),
  "DELETE /teams/:team/members/:one": ({ teams, userId, team, one }) => {
    enter(teams.database, userId, team, one === userId ? "member" : "admin");
    removeMember(teams.database, team, one);
    return {};
  },

  "POST /teams/:team/invites": inTeam("admin", async (asked) => {
    const { given } = await bodyInTeam(asked, "admin");
    return asked.teams.invites.create(asked.userId, asked.team, given.email);
  }),
  "DELETE /teams/:team/invites/:one": inTeam("admin", ({ teams, team, one }) => {
    teams.invites.withdraw(team, one);
    return {};
  }),

  "GET /teams/:team/items": inTeam("member", ({ teams, team, search }) => listItems(teams.database, team, since(search))),
  "PUT /teams/:team/items/:one": inTeam("member", async (asked) => {
    const { given, person } = await bodyInTeam(asked);
    if (!UUID.test(asked.one)) throw invalid();
    return writeItem(asked.teams.database, asked.team, asked.userId, personName(person), asked.one, readChange(given));
  }),
  "DELETE /teams/:team/items/:one": ({ teams, userId, team, one, search }) => {
    const forever = search.get("forever") === "1";
    enter(teams.database, userId, team, forever ? "admin" : "member");
    if (!forever) {
      const [id, revision, changedAt] = ["id", "revision", "changedAt"].map((name) => search.get(name));
      return { item: trashItem(teams.database, team, one, readOver({ id, revision: Number(revision ?? NaN), changedAt })) };
    }
    purgeItem(teams.database, team, one);
    teams.files.release();
    return {};
  },
  "POST /teams/:team/items/:one/restore": inTeam("member", async (asked) => {
    const { given } = await bodyInTeam(asked);
    return { item: restoreItem(asked.teams.database, asked.team, asked.one, readOver(given)) };
  }),
  "GET /teams/:team/items/:one/history": inTeam("member", ({ teams, team, one }) => ({ revisions: itemHistory(teams.database, team, one) })),
  "POST /teams/:team/items/:one/revert": inTeam("member", async (asked) => {
    const { given, person } = await bodyInTeam(asked);
    return { item: revertItem(asked.teams.database, asked.team, personName(person), asked.one, given.revision) };
  }),
  "DELETE /teams/:team/trash": inTeam("admin", ({ teams, team }) => {
    emptyTrash(teams.database, { teamId: team });
    teams.files.release();
    return {};
  }),

  "GET /teams/:team/files/:one": inTeam("member", fileBeforeStart),
  "PUT /teams/:team/files/:one": inTeam("member", fileBeforeStart),

  "POST /teams/:team/reports": inTeam("member", async (asked) => {
    const { given } = await bodyInTeam(asked);
    const wait = asked.teams.waits.reports(asked.userId);
    if (wait) throw new Refused(429, "TOO_MANY_REPORTS", {}, wait);
    report(asked.teams.database, asked.userId, asked.team, given.itemId, given.reason);
    return {};
  }),
};

/** The handler for a path under `/api/auth`, whose second and fourth parts are ids. */
function route(method: string, path: string): { handler: Handler; team: string; one: string } | null {
  const parts = path.split("/").slice(1);
  const [team = "", one = ""] = [parts[1], parts[3]];
  const pattern = parts.map((part, index) => (index === 1 ? ":team" : index === 3 ? ":one" : part)).join("/");
  const name = `${method} /${pattern}`;
  if (!Object.hasOwn(ROUTES, name) || (parts.length > 1 && !UUID.test(team)) || (parts.length > 3 && !one)) return null;
  return { handler: ROUTES[name], team, one };
}

function readJson(request: Request) {
  return async () => {
    if (request.headers.get("content-type")?.split(";")[0].trim().toLowerCase() !== "application/json") throw new Refused(415, "UNSUPPORTED_MEDIA_TYPE");
    const body = await bodyWithin(request, MAX_BODY_BYTES);
    if (!body) throw new Refused(413, "TOO_LARGE");
    try {
      return fields(JSON.parse(body.toString("utf8")));
    } catch {
      throw invalid();
    }
  };
}

/** Whose app sent the request, within the limits of the teams, or throws. */
export async function teamCaller(headers: Headers): Promise<{ teams: TeamService; userId: string }> {
  const { auth, teams } = await getServer();
  const wait = teams.waits.address(getIP(headers, auth.options) ?? "");
  if (wait) throw new Refused(429, "TOO_MANY_REQUESTS", {}, wait);
  const userId = await auth.api.appOwner({ headers });
  if (!userId) throw new Refused(401, "UNAUTHORIZED");
  const longer = teams.waits.account(userId);
  if (longer) throw new Refused(429, "TOO_MANY_REQUESTS", {}, longer);
  return { teams, userId };
}

/** Answers the app's requests for teams, all but the files, which `serveTeamFiles` streams. */
export async function answerTeams(request: Request): Promise<Response> {
  const url = new URL(request.url);
  try {
    const { teams, userId } = await teamCaller(request.headers);
    const found = route(request.method, url.pathname.slice("/api/auth".length));
    if (!found) throw notFound();
    return answer(await found.handler({ teams, userId, team: found.team, one: found.one, search: url.searchParams, body: readJson(request) }));
  } catch (error) {
    if (!isRefused(error)) throw error;
    if (error.status === 401) return unauthorized();
    if (error.status === 404 && error.body.code === "NOT_FOUND") return unknown();
    return answer(error.body, error.status, refusedHeaders(error));
  }
}
