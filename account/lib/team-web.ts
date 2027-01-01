import { cookies, headers } from "next/headers";
import { notFound } from "next/navigation";
import { getServer } from "./server";
import type { OpenInvite } from "./team-invites";

export const INVITE_COOKIE = "nuzky_invite";

/** The invitation whose link this browser opened last, while it still works. */
export async function openedInvite(): Promise<OpenInvite | null> {
  const token = (await cookies()).get(INVITE_COOKIE)?.value;
  return (await getServer()).teams.invites.open(token);
}

/** The server for an address in ADMIN_EMAILS signed in in this browser; for anyone else the page does not exist. */
export async function adminServer() {
  const requestHeaders = await headers();
  const server = await getServer();
  const session = await server.auth.api.getSession({ headers: requestHeaders });
  if (!session?.user.emailVerified || !server.config.adminEmails.includes(session.user.email.toLowerCase())) notFound();
  return server;
}
