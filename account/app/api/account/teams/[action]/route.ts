import { cookies } from "next/headers";
import { fields } from "@/lib/app-endpoints";
import { bodyWithin } from "@/lib/body";
import { forbidden, isSameOrigin } from "@/lib/origin";
import { invalid, isRefused, notFound, refusedHeaders } from "@/lib/refused";
import { getServer } from "@/lib/server";
import type { TeamService } from "@/lib/team-service";
import { INVITE_COOKIE } from "@/lib/team-web";
import { readTeam, removeMember, requireUnblocked, setRole, type Person } from "@/lib/teams";

type Asked = { teams: TeamService; user: Person & { emailVerified: boolean }; token: string | undefined; body: Record<string, unknown> };

/** The team in the request, when the person is in it, also when the team or the account is blocked: anyone may leave. */
function ownTeam({ teams, user, body }: Asked) {
  if (typeof body.team !== "string") throw invalid();
  return readTeam(teams.database, user.id, body.team);
}

function adminTeam(asked: Asked) {
  const team = ownTeam(asked);
  if (team.role !== "admin") throw notFound();
  return team;
}

const ACTIONS: Record<string, (asked: Asked) => unknown> = {
  "invite-code": async ({ teams, user, token, body }) => {
    await teams.invites.sendCode(user, token, body.invite);
    return {};
  },
  accept: ({ teams, user, token, body }) => teams.invites.accept(user, token, body.invite, body.code),
  leave: (asked) => {
    removeMember(asked.teams.database, ownTeam(asked).id, asked.user.id);
    return {};
  },
  "hand-over": (asked) => {
    if (typeof asked.body.member !== "string") throw invalid();
    setRole(asked.teams.database, adminTeam(asked).id, asked.body.member, "admin");
    return {};
  },
  delete: (asked) => {
    const team = adminTeam(asked);
    if (team.members > 1) requireUnblocked(asked.teams.database, asked.user.id);
    asked.teams.deleteTeam(team.id);
    return {};
  },
};

/** What a person does with teams on the account's pages, signed in in the browser. */
export async function POST(request: Request, { params }: { params: Promise<{ action: string }> }) {
  if (!(await isSameOrigin(request))) return forbidden();
  const { action } = await params;
  const { auth, teams } = await getServer();
  const session = await auth.api.getSession({ headers: request.headers });
  if (!session) return Response.json({ code: "UNAUTHORIZED" }, { status: 401 });
  try {
    if (!Object.hasOwn(ACTIONS, action)) throw notFound();
    const text = (await bodyWithin(request, 16 * 1024))?.toString("utf8");
    let body: Record<string, unknown>;
    try {
      body = fields(JSON.parse(text ?? ""));
    } catch {
      throw invalid();
    }
    const jar = await cookies();
    const result = await ACTIONS[action]({ teams, user: session.user, token: jar.get(INVITE_COOKIE)?.value, body });
    if (action === "accept") jar.delete(INVITE_COOKIE);
    return Response.json(result);
  } catch (error) {
    if (isRefused(error)) return Response.json(error.body, { status: error.status, headers: refusedHeaders(error) });
    throw error;
  }
}
