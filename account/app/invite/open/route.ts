import { getServer } from "@/lib/server";
import { INVITE_COOKIE } from "@/lib/team-web";

const TOKEN = /^[A-Za-z0-9_-]{43}$/;
const COOKIE_SECONDS = 24 * 60 * 60;

/** Puts the invitation's secret in a cookie, so that it outlives every way of signing in and stays out of addresses. Nothing is accepted here: mail scanners open links too. */
export async function GET(request: Request) {
  const token = new URL(request.url).searchParams.get("token") ?? "";
  const { config } = await getServer();
  const secure = config.baseURL.startsWith("https://") ? "; Secure" : "";
  const cookie = TOKEN.test(token) ? `${INVITE_COOKIE}=${token}; Max-Age=${COOKIE_SECONDS}` : `${INVITE_COOKIE}=; Max-Age=0`;
  return new Response(null, { status: 303, headers: { location: "/invite", "set-cookie": `${cookie}; Path=/; HttpOnly; SameSite=Lax${secure}` } });
}
