import { subscribe, unsubscribe } from "node:diagnostics_channel";
import type { IncomingMessage, Server, ServerResponse } from "node:http";
import { pipeline } from "node:stream/promises";
import { invalid, isRefused, notFound, Refused, refusedHeaders } from "./refused";
import { teamCaller } from "./team-endpoints";

/** Where a file of a team is, under `/api/auth`. */
const TEAM_FILE = /^\/teams\/([0-9a-f-]{36})\/files\/([0-9a-f]{64})$/;
const REQUEST_STARTED = "http.server.request.start";
const IDLE_MS = 60 * 1000;
/** How long a body may take: Node's own limit for everything but the files, which are up to 1 GiB on a slow line. */
const BODY_MS = 5 * 60 * 1000;
const FILE_MS = 3 * 60 * 60 * 1000;

/**
 * Takes the requests for files before Next sees them. Next reads a request's body into memory as fast as it comes and
 * removes the length from its answers, so files stream here, straight between the socket and the bucket. Node tells of
 * its server on the diagnostics channel with the first request, before it hands that request over.
 */
export function serveTeamFiles() {
  const take = (message: unknown) => {
    unsubscribe(REQUEST_STARTED, take);
    const { server } = message as { server: Server };
    const next = server.listeners("request") as ((request: IncomingMessage, response: ServerResponse) => void)[];
    server.removeAllListeners("request");
    server.requestTimeout = FILE_MS;
    server.on("request", (request, response) => {
      const [path] = (request.url ?? "").split("?", 1);
      const file = path.startsWith("/api/auth/") ? TEAM_FILE.exec(path.slice("/api/auth".length)) : null;
      if (file) return void serve(request, response, file[1], file[2]);
      const late = setTimeout(() => request.complete || request.destroy(), BODY_MS).unref();
      request.once("close", () => clearTimeout(late));
      for (const listener of next) listener.call(server, request, response);
    });
  };
  subscribe(REQUEST_STARTED, take);
}

function send(response: ServerResponse, status: number, body: unknown, headers: Record<string, string> = {}) {
  if (response.headersSent || response.destroyed) return void response.destroy();
  const text = JSON.stringify(body);
  response.writeHead(status, {
    "Content-Type": "application/json",
    "Content-Length": Buffer.byteLength(text),
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
    ...headers,
  });
  response.end(text);
}

async function serve(request: IncomingMessage, response: ServerResponse, teamId: string, sha256: string) {
  try {
    const headers = new Headers();
    for (const name of ["authorization", "x-forwarded-for"]) if (typeof request.headers[name] === "string") headers.set(name, request.headers[name]);
    const { teams, userId } = await teamCaller(headers);
    if (request.method === "PUT") {
      request.setTimeout(IDLE_MS, () => request.destroy(new Error("The upload went quiet")));
      request.once("end", () => request.setTimeout(0));
      teams.files.requireMember(userId, teamId);
      const size = Number(request.headers["content-length"] ?? NaN);
      if (Number.isNaN(size)) throw new Refused(411, "LENGTH_REQUIRED");
      if (size < 1) throw invalid();
      await teams.files.store(userId, teamId, sha256, size, request);
      return send(response, 200, {});
    }
    if (request.method !== "GET" && request.method !== "HEAD") throw notFound();
    await download(request, response, teams.files, { userId, teamId, sha256 });
  } catch (error) {
    if (!isRefused(error)) {
      if (!response.destroyed) console.error("Serving a file of a team failed:", error instanceof Error ? error.message : "unknown");
      return send(response, 500, { code: "SERVER_ERROR" });
    }
    const challenge: Record<string, string> = error.status === 401 ? { "WWW-Authenticate": 'Bearer error="invalid_token"' } : {};
    send(response, error.status, error.body, { ...refusedHeaders(error), ...challenge });
  }
}

/** The bytes a `Range` header asks for, both ends included, null for the whole file and "none" when it has none of them. */
function range(header: string | undefined, size: number): { start: number; end: number } | null | "none" {
  const match = /^bytes=(\d*)-(\d*)$/.exec(header ?? "");
  if (!match || (!match[1] && !match[2])) return null;
  const [first, last] = [match[1], match[2]].map((text) => (text ? Number(text) : null));
  if (first === null) return last ? { start: Math.max(0, size - last), end: size - 1 } : "none";
  if (last !== null && last < first) return null;
  return first < size ? { start: first, end: Math.min(last ?? size - 1, size - 1) } : "none";
}

type Files = Awaited<ReturnType<typeof teamCaller>>["teams"]["files"];

async function download(request: IncomingMessage, response: ServerResponse, files: Files, { userId, teamId, sha256 }: { userId: string; teamId: string; sha256: string }) {
  const size = files.size(userId, teamId, sha256);
  const tag = `"${sha256}"`;
  const whole = request.headers["if-range"] !== undefined && request.headers["if-range"] !== tag;
  const asked = whole ? null : range(request.headers.range, size);
  if (asked === "none") return send(response, 416, { code: "RANGE_NOT_SATISFIABLE" }, { "Content-Range": `bytes */${size}` });
  const { start, end } = asked ?? { start: 0, end: size - 1 };
  const headers = {
    "Content-Type": "application/octet-stream",
    "Content-Length": end - start + 1,
    "Accept-Ranges": "bytes",
    ETag: tag,
    "Content-Disposition": "attachment",
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
    ...(asked ? { "Content-Range": `bytes ${start}-${end}/${size}` } : {}),
  };
  const status = asked ? 206 : 200;
  if (request.method === "HEAD") return void response.writeHead(status, headers).end();

  const ended = files.stream(userId);
  const left = new AbortController();
  response.once("close", () => left.abort());
  try {
    const body = await files.read(teamId, sha256, start, end, left.signal);
    response.setTimeout(IDLE_MS, () => response.destroy());
    response.writeHead(status, headers);
    await pipeline(body, response).catch(() => response.destroy());
  } finally {
    ended();
  }
}
