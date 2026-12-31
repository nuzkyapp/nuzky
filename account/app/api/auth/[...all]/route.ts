import { bodyWithin } from "@/lib/body";
import { getAuth, getServer } from "@/lib/server";
import { forbidden, isSameOrigin } from "@/lib/origin";
import { fromPhone } from "@/lib/oauth-query";
import { signInOptions } from "@/lib/providers";
import { isKind, MAX_BODY_BYTES } from "@/lib/sync";
import { answerTeams } from "@/lib/team-endpoints";

const SEND_CODE = "/email-otp/send-verification-otp";
const RESET_PASSWORD = "/email-otp/reset-password";
const BROWSER_POSTS = new Set([
  SEND_CODE,
  "/sign-in/email-otp",
  "/sign-in/email",
  "/sign-out",
  "/email-otp/verify-email",
  "/email-otp/request-password-reset",
  RESET_PASSWORD,
  "/change-password",
  "/delete-user",
]);
const OAUTH_POSTS = new Set(["/oauth2/token", "/oauth2/revoke"]);
const LINK_POSTS = new Set(["/link", "/link/peek", "/link/redeem"]);
const APPLE_CALLBACK = "/callback/apple";
const AUTHORIZE = "/oauth2/authorize";
const SIGN_IN_OPTIONS = "/sign-in/options";
const GETS = new Set([
  AUTHORIZE,
  "/oauth2/userinfo",
  "/jwks",
  "/.well-known/openid-configuration",
  "/.well-known/oauth-authorization-server",
  "/callback/google",
  APPLE_CALLBACK,
  "/sync",
  "/devices",
]);
const HISTORY = /^\/sync\/[a-z-]+\/history(\/[0-9]+)?$/;
const LINK = /^\/link\/[A-Za-z0-9_-]+$/;
const DEVICE = /^\/devices\/[^/]+$/;
const TEAMS = /^\/teams(\/|$)/;
const MAX_FORM_BYTES = 16 * 1024;
const CODE_FAILURES = new Set(["INVALID_OTP", "OTP_EXPIRED", "TOO_MANY_ATTEMPTS"]);

function endpoint(request: Request): string {
  return new URL(request.url).pathname.slice("/api/auth".length);
}

function notFound(): Response {
  return Response.json({ code: "NOT_FOUND" }, { status: 404 });
}

function hasType(request: Request, type: string): boolean {
  return request.headers.get("content-type")?.split(";")[0].trim().toLowerCase() === type;
}

function isJson(body: Buffer): boolean {
  try {
    JSON.parse(body.toString("utf8"));
    return true;
  } catch {
    return false;
  }
}

/** Passes the request on with its body, read up to `limit` bytes, and without cookies, which its sender has no use for. */
async function withoutCookies(request: Request, type: string, limit: number): Promise<Response> {
  if (!hasType(request, type)) return Response.json({ code: "UNSUPPORTED_MEDIA_TYPE" }, { status: 415 });
  const body = await bodyWithin(request, limit);
  if (!body) return Response.json({ code: "TOO_LARGE" }, { status: 413 });
  if (type === "application/json" && !isJson(body)) return Response.json({ code: "INVALID_REQUEST" }, { status: 400 });
  const headers = new Headers(request.headers);
  for (const name of ["cookie", "content-length"]) headers.delete(name);
  const response = await (await getAuth()).handler(new Request(request.url, { method: request.method, headers, body }));
  const answered = new Headers(response.headers);
  answered.delete("set-cookie");
  return new Response(response.body, { status: response.status, headers: answered });
}

/** An address without an account has no code, so a used up or expired code answers as a wrong one. */
async function sameForEveryAddress(response: Response): Promise<Response> {
  if (response.ok) return response;
  const body = await response
    .clone()
    .json()
    .catch(() => null);
  if (!CODE_FAILURES.has(body?.code)) return response;
  return Response.json({ code: "INVALID_OTP", message: "Invalid OTP" }, { status: 400 });
}

/** The error page a refused request ends on, which knows only the error, told that the phone app asked. */
function errorForPhone(response: Response): Response {
  const [page, query] = (response.headers.get("location") ?? "").split("?", 2);
  if (!page.endsWith("/error")) return response;
  const headers = new Headers(response.headers);
  headers.set("location", `${page}?${query ? `${query}&` : ""}app=phone`);
  return new Response(null, { status: response.status, headers });
}

export async function GET(request: Request) {
  const path = endpoint(request);
  const phone = fromPhone(new URL(request.url).searchParams);
  if (TEAMS.test(path)) return answerTeams(request);
  if (path === SIGN_IN_OPTIONS) return Response.json(signInOptions((await getServer()).config, phone));
  if (!GETS.has(path) && !HISTORY.test(path) && !LINK.test(path)) return notFound();
  const response = await (await getAuth()).handler(request);
  return path === AUTHORIZE && phone ? errorForPhone(response) : response;
}

export async function POST(request: Request) {
  const path = endpoint(request);
  if (TEAMS.test(path)) return answerTeams(request);
  if (OAUTH_POSTS.has(path)) return (await getAuth()).handler(request);
  if (LINK_POSTS.has(path)) return withoutCookies(request, "application/json", MAX_FORM_BYTES);
  if (path === APPLE_CALLBACK) return withoutCookies(request, "application/x-www-form-urlencoded", MAX_FORM_BYTES);
  if (!BROWSER_POSTS.has(path)) return notFound();
  if (!(await isSameOrigin(request))) return forbidden();
  if (path === SEND_CODE && (await request.clone().json().catch(() => null))?.type !== "sign-in") return notFound();
  const response = await (await getAuth()).handler(request);
  return path === RESET_PASSWORD ? sameForEveryAddress(response) : response;
}

export async function PUT(request: Request) {
  const path = endpoint(request);
  if (TEAMS.test(path)) return answerTeams(request);
  if (DEVICE.test(path)) return withoutCookies(request, "application/json", MAX_FORM_BYTES);
  if (!path.startsWith("/sync/") || !isKind(path.slice("/sync/".length))) return notFound();
  const body = await bodyWithin(request, MAX_BODY_BYTES);
  if (!body) return Response.json({ code: "TOO_LARGE" }, { status: 413 });
  return (await getAuth()).handler(new Request(request.url, { method: request.method, headers: request.headers, body }));
}

export async function DELETE(request: Request) {
  const path = endpoint(request);
  if (TEAMS.test(path)) return answerTeams(request);
  if (!DEVICE.test(path)) return notFound();
  return (await getAuth()).handler(request);
}
