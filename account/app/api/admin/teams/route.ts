import { forbidden, isSameOrigin } from "@/lib/origin";
import { isRefused } from "@/lib/refused";
import { adminServer } from "@/lib/team-web";
import { blockAccount, blockTeam, closeReport } from "@/lib/teams";

/** The buttons of /admin/teams. */
export async function POST(request: Request) {
  const { teams } = await adminServer();
  if (!(await isSameOrigin(request))) return forbidden();
  const form = await request.formData();
  const [action, target] = ["action", "target"].map((name) => String(form.get(name) ?? ""));
  try {
    if (action === "block-team" || action === "unblock-team") blockTeam(teams.database, target, action === "block-team");
    else if ((action === "block-account" || action === "unblock-account") && target.includes("@")) blockAccount(teams.database, target, action === "block-account");
    else if (action === "close-report") closeReport(teams.database, target);
    else return new Response(null, { status: 400 });
  } catch (error) {
    if (isRefused(error)) return new Response(null, { status: error.status });
    throw error;
  }
  return new Response(null, { status: 303, headers: { location: "/admin/teams" } });
}
