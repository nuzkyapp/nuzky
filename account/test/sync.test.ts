import assert from "node:assert/strict";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { after, before, describe, test } from "node:test";
import { pruneHistory } from "../lib/sync.ts";
import { forgetExpiredTokens } from "../lib/tokens.ts";
import { Browser, exchange, form, CLIENT_ID, json, openDatabase, pendingSignIn, refresh, SCOPE, signedInApp, startStack, uniqueEmail, type Stack } from "./harness.ts";

let stack: Stack;

before(async () => {
  stack = await startStack();
});
after(async () => {
  await stack?.stop();
});

const signedUp = (email = uniqueEmail("sync"), scope = SCOPE, on = stack) => signedInApp(on, email, scope);

async function read(accessToken: string, known = "", on = stack) {
  const response = await fetch(`${on.url}/api/auth/sync${known}`, { headers: { authorization: `Bearer ${accessToken}` } });
  return { status: response.status, body: (await response.json()) as Record<string, any> };
}

async function write(accessToken: string, kind: string, revision: number, body: unknown, origin?: unknown) {
  const response = await fetch(`${stack.url}/api/auth/sync/${kind}`, {
    method: "PUT",
    headers: { authorization: `Bearer ${accessToken}`, "content-type": "application/json" },
    body: JSON.stringify({ revision, body, origin }),
  });
  return { status: response.status, body: (await response.json()) as Record<string, any> };
}

const STYLE = { text: "# How I edit\n\nCut every pause longer than 0.4 s.\n" };

async function get(accessToken: string, path: string) {
  const response = await fetch(`${stack.url}/api/auth/sync/${path}`, { headers: { authorization: `Bearer ${accessToken}` } });
  return { status: response.status, body: (await response.json()) as Record<string, any> };
}

describe("sync", () => {
  test("a new account keeps nothing yet, and a stored revision comes back only to an app that has another", async () => {
    const { accessToken } = await signedUp();
    const empty = await read(accessToken);
    assert.equal(empty.status, 200);
    assert.deepEqual(empty.body.documents, { style: { revision: 0, body: null }, "caption-styles": { revision: 0, body: null } });

    assert.deepEqual(await write(accessToken, "style", 0, STYLE), { status: 200, body: { revision: 1 } });
    const stored = await read(accessToken);
    assert.deepEqual(stored.body.documents.style, { revision: 1, body: STYLE });
    const unchanged = await read(accessToken, "?style=1&caption-styles=0");
    assert.deepEqual(unchanged.body.documents, { style: { revision: 1 }, "caption-styles": { revision: 0 } });
  });

  test("writing over a revision someone replaced meanwhile is refused with the document as it is now", async () => {
    const { accessToken } = await signedUp();
    assert.equal((await write(accessToken, "caption-styles", 0, { styles: [] })).status, 200);
    const second = { styles: [{ name: "Mine" }] };
    assert.equal((await write(accessToken, "caption-styles", 1, second)).status, 200);
    const stale = await write(accessToken, "caption-styles", 1, { styles: [{ name: "Lost" }] });
    assert.equal(stale.status, 409);
    assert.deepEqual(stale.body, { code: "CONFLICT", revision: 2, body: second });
    const created = await write(accessToken, "caption-styles", 0, { styles: [] });
    assert.equal(created.status, 409);
  });

  test("an account sees only its own documents", async () => {
    const mine = await signedUp();
    const theirs = await signedUp();
    assert.equal((await write(mine.accessToken, "style", 0, STYLE)).status, 200);
    assert.deepEqual((await read(theirs.accessToken)).body.documents.style, { revision: 0, body: null });
  });

  test("no token, a token without the nuzky scope, a revoked sign-in and an unknown kind are refused", async () => {
    assert.equal((await fetch(`${stack.url}/api/auth/sync`)).status, 401);
    assert.equal((await read("not-a-token")).status, 401);
    const narrow = await signedUp(uniqueEmail("narrow"), "openid email profile offline_access");
    assert.equal((await read(narrow.accessToken)).status, 401);
    assert.equal((await write(narrow.accessToken, "style", 0, STYLE)).status, 401);

    const { accessToken, refreshToken } = await signedUp();
    assert.equal((await write(accessToken, "nonsense", 0, STYLE)).status, 404);
    assert.equal((await write(accessToken, "style", -1, STYLE)).status, 400);
    assert.equal((await write(accessToken, "style", 0, "text")).status, 400);
    const revoked = await form(stack.url, "oauth2/revoke", { token: refreshToken, token_type_hint: "refresh_token", client_id: CLIENT_ID });
    assert.equal(revoked.status, 200);
    assert.equal((await read(accessToken)).status, 401);
  });

  test("a body over 256 KB is refused before it is read whole", async () => {
    const { accessToken } = await signedUp();
    const large = await write(accessToken, "style", 0, { text: "x".repeat(256 * 1024) });
    assert.equal(large.status, 413);
    assert.deepEqual((await read(accessToken)).body.documents.style, { revision: 0, body: null });
  });

  test("deleting the account deletes its documents", async () => {
    const email = uniqueEmail("delete");
    const { browser, accessToken } = await signedUp(email);
    assert.equal((await write(accessToken, "style", 0, STYLE)).status, 200);
    assert.equal((await api("POST", "/link", { token: accessToken, body: { computer: "Mac" } })).status, 200);
    const phone = { name: "iPhone", kind: "phone", key: "0".repeat(64), addresses: [], port: 0 };
    assert.equal((await api("PUT", "/devices/my-iphone", { token: accessToken, body: phone })).status, 200);
    const database = new DatabaseSync(path.join(path.dirname(stack.mail), "account.db"), { readOnly: true });
    const documents = () => {
      const { n } = database
        .prepare('SELECT count(*) AS n FROM sync_document WHERE user_id = (SELECT id FROM "user" WHERE email = ?)')
        .get(email) as { n: number };
      return n;
    };
    const { id } = database.prepare('SELECT id FROM "user" WHERE email = ?').get(email) as { id: string };
    assert.equal(documents(), 1);
    assert.equal((await browser.post("/api/auth/delete-user", {})).status, 200);
    assert.equal((await read(accessToken)).status, 401);
    for (const table of ["device", "link_code"])
      assert.deepEqual(database.prepare(`SELECT * FROM ${table} WHERE user_id = ?`).all(id), [], `${table} goes with the account`);
    const { n } = database.prepare("SELECT count(*) AS n FROM sync_document WHERE user_id = ?").get(id) as { n: number };
    const history = database.prepare("SELECT count(*) AS n FROM sync_revision WHERE user_id = ?").get(id) as { n: number };
    database.close();
    assert.equal(n, 0);
    assert.equal(history.n, 0, "the history goes with the account");
  });

  test("every stored revision is kept with the computer and the change it came with, newest first", async () => {
    const { accessToken } = await signedUp();
    const mac = { computer: "MacBook Air", computerId: "urn:uuid:mac", label: "Added your rule" };
    const imac = { computer: "Studio iMac", computerId: "urn:uuid:imac", label: "Edited by hand" };
    assert.equal((await write(accessToken, "style", 0, STYLE, mac)).status, 200);
    const second = { text: STYLE.text + "Keep my intro.\n" };
    assert.equal((await write(accessToken, "style", 1, second, imac)).status, 200);
    assert.equal((await write(accessToken, "style", 1, { text: "lost" }, mac)).status, 409);

    const listed = await get(accessToken, "style/history");
    assert.equal(listed.status, 200);
    assert.deepEqual(
      listed.body.revisions.map((r: any) => [r.revision, r.computer, r.computerId, r.label]),
      [
        [2, "Studio iMac", "urn:uuid:imac", "Edited by hand"],
        [1, "MacBook Air", "urn:uuid:mac", "Added your rule"],
      ],
    );
    assert.ok(!("body" in listed.body.revisions[0]), "the list leaves the bodies out");
    const first = await get(accessToken, "style/history/1");
    assert.deepEqual([first.status, first.body.body, first.body.computer], [200, STYLE, "MacBook Air"]);
    assert.equal((await get(accessToken, "style/history/3")).status, 404);
    assert.deepEqual((await get(accessToken, "caption-styles/history")).body.revisions, []);
    assert.equal((await get(accessToken, "nonsense/history")).status, 404);
  });

  test("another account, no token and an origin that is not short text see or store nothing", async () => {
    const mine = await signedUp();
    const theirs = await signedUp();
    assert.equal((await write(mine.accessToken, "style", 0, STYLE, { computer: "Mine", computerId: "a", label: "x" })).status, 200);
    assert.deepEqual((await get(theirs.accessToken, "style/history")).body.revisions, []);
    assert.equal((await get(theirs.accessToken, "style/history/1")).status, 404);
    assert.equal((await fetch(`${stack.url}/api/auth/sync/style/history`)).status, 401);
    assert.equal((await write(theirs.accessToken, "style", 0, STYLE, { computer: "x".repeat(81) })).status, 400);
    assert.equal((await write(theirs.accessToken, "style", 0, STYLE, { label: 3 })).status, 400);
  });

  test("old revisions are forgotten but never the one a document is at", async () => {
    const email = uniqueEmail("prune");
    const { accessToken } = await signedUp(email);
    for (let revision = 0; revision < 3; revision++)
      assert.equal((await write(accessToken, "style", revision, { text: `v${revision + 1}` })).status, 200);
    const file = path.join(path.dirname(stack.mail), "account.db");
    const database = new DatabaseSync(file);
    database.exec("PRAGMA busy_timeout = 5000");
    const id = (database.prepare('SELECT id FROM "user" WHERE email = ?').get(email) as { id: string }).id;
    database.prepare("UPDATE sync_revision SET created_at = '2000-01-01T00:00:00.000Z' WHERE user_id = ?").run(id);
    pruneHistory(database);
    database.close();
    assert.deepEqual((await get(accessToken, "style/history")).body.revisions.map((r: any) => r.revision), [3]);
  });

  test("refresh tokens are forgotten once their 30 days are over, and the one in use is kept until then", async () => {
    const email = uniqueEmail("expired");
    const { refreshToken } = await signedUp(email);
    const renewed = await refresh(stack.url, refreshToken);
    assert.equal(renewed.status, 200, JSON.stringify(renewed.body));
    const database = new DatabaseSync(path.join(path.dirname(stack.mail), "account.db"));
    database.exec("PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;");
    const id = (database.prepare('SELECT id FROM "user" WHERE email = ?').get(email) as { id: string }).id;
    const kept = () =>
      ["oauthRefreshToken", "oauthAccessToken"].map(
        (table) => (database.prepare(`SELECT count(*) AS n FROM ${table} WHERE userId = ?`).get(id) as { n: number }).n,
      );
    forgetExpiredTokens(database);
    assert.deepEqual(kept(), [2, 2]);
    forgetExpiredTokens(database, Date.now() + 31 * 24 * 60 * 60 * 1000);
    assert.deepEqual(kept(), [0, 0]);
    database.close();
  });

  test("the app keeps syncing after the browser's sign-in has ended", async () => {
    const short = await startStack("--session-seconds", "2");
    try {
      const { refreshToken } = await signedUp(uniqueEmail("ended"), SCOPE, short);
      await new Promise((resolve) => setTimeout(resolve, 3000));
      const renewed = await refresh(short.url, refreshToken);
      assert.equal(renewed.status, 200, JSON.stringify(renewed.body));
      const accessToken = String(renewed.body.access_token);
      assert.equal((await read(accessToken, "", short)).status, 200);
      const who = await fetch(`${short.url}/api/auth/oauth2/userinfo`, { headers: { authorization: `Bearer ${accessToken}` } });
      assert.equal(who.status, 200);
    } finally {
      await short.stop();
    }
  });
});

async function api(method: string, path: string, { token, body }: { token?: string; body?: unknown } = {}) {
  const headers = { ...(token ? { authorization: `Bearer ${token}` } : {}), ...(body === undefined ? {} : { "content-type": "application/json" }) };
  const response = await fetch(`${stack.url}/api/auth${path}`, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  return { status: response.status, cookies: response.headers.getSetCookie(), body: await json(response) };
}

describe("signing a phone in with a code from a computer", () => {
  const shown = async (token: string) => (await api("POST", "/link", { token, body: { computer: "Studio iMac" } })).body as { id: string; secret: string };
  const NOT_FOUND = { code: "NOT_FOUND" };

  test("the phone sees whose code it is, one of two at once gets in, and it stays signed in without a browser session", async () => {
    const computer = await signedUp();
    const { id, secret } = await shown(computer.accessToken);
    const peeked = await api("POST", "/link/peek", { body: { secret } });
    assert.deepEqual(peeked.body, { email: computer.email, name: "", computer: "Studio iMac" });
    assert.deepEqual((await api("GET", `/link/${id}`, { token: computer.accessToken })).body, { state: "waiting", device: null });

    const { oauthQuery, redirectUri, verifier, state } = await pendingSignIn(new Browser(stack.url), { app: "phone" });
    for (const bad of [undefined, "", oauthQuery.replace("nuzky-desktop", "someone-else")])
      assert.equal((await api("POST", "/link/redeem", { body: { secret, device: "iPhone", oauth_query: bad } })).status, 400);

    const redeem = () => api("POST", "/link/redeem", { body: { secret, device: "iPhone", oauth_query: oauthQuery } });
    const both = await Promise.all([redeem(), redeem()]);
    assert.deepEqual(both.map(({ status }) => status).sort(), [200, 404]);
    const { body, cookies } = both.find(({ status }) => status === 200)!;
    assert.deepEqual([body.redirect, cookies], [true, []]);
    const callback = new URL(body.url);
    assert.deepEqual([`${callback.origin}${callback.pathname}`, callback.searchParams.get("state")], [redirectUri, state]);

    const tokens = await exchange(stack.url, callback.searchParams.get("code")!, redirectUri, verifier);
    assert.equal(tokens.status, 200, JSON.stringify(tokens.body));
    const database = openDatabase(stack);
    const { sessions } = database
      .prepare('SELECT count(*) AS sessions FROM session WHERE userId = (SELECT id FROM "user" WHERE email = ?)')
      .get(computer.email) as { sessions: number };
    database.close();
    assert.equal(sessions, 1, "only the computer's browser keeps a session");
    assert.equal((await read(String(tokens.body.access_token))).status, 200);
    const renewed = await refresh(stack.url, String(tokens.body.refresh_token));
    assert.equal(renewed.status, 200, JSON.stringify(renewed.body));

    assert.deepEqual((await api("GET", `/link/${id}`, { token: computer.accessToken })).body, { state: "used", device: "iPhone" });
    assert.deepEqual((await api("POST", "/link/peek", { body: { secret } })).body, NOT_FOUND);
  });

  test("a code ends after its time, the sixth ends the first, and another account learns nothing of it", async () => {
    const mine = await signedUp();
    const theirs = await signedUp();
    const [first, second] = [await shown(mine.accessToken), await shown(mine.accessToken)];
    assert.deepEqual((await api("GET", `/link/${second.id}`, { token: theirs.accessToken })).body, NOT_FOUND);
    assert.equal((await api("GET", `/link/${second.id}`)).status, 401);
    assert.equal((await api("POST", "/link", { body: { computer: "Mac" } })).status, 401);

    for (let i = 0; i < 4; i++) await shown(mine.accessToken);
    const state = async (id: string) => (await api("GET", `/link/${id}`, { token: mine.accessToken })).body.state;
    assert.deepEqual([await state(first.id), await state(second.id)], ["expired", "waiting"]);

    const database = openDatabase(stack);
    database.prepare("UPDATE link_code SET expires_at = ? WHERE id = ?").run(Date.now() - 1, second.id);
    database.close();
    assert.equal(await state(second.id), "expired");
    const { oauthQuery } = await pendingSignIn(new Browser(stack.url));
    for (const { secret } of [first, second]) {
      assert.equal((await api("POST", "/link/peek", { body: { secret } })).status, 404);
      assert.equal((await api("POST", "/link/redeem", { body: { secret, device: "iPhone", oauth_query: oauthQuery } })).status, 404);
    }
  });
});

describe("devices", () => {
  const MAC = { name: "Studio iMac", kind: "computer", key: "ab".repeat(32), addresses: ["192.168.1.20", "fe80::1c2a", "100.100.3.4"], port: 51234 };

  test("the account's devices come newest seen first, at most 20 of them, and nobody else sees or removes them", async () => {
    const mine = await signedUp();
    const theirs = await signedUp();
    const token = mine.accessToken;
    for (let i = 0; i < 21; i++) assert.equal((await api("PUT", `/devices/device-${i}`, { token, body: { ...MAC, port: i } })).status, 200);
    assert.equal((await api("PUT", "/devices/device-5", { token, body: MAC })).status, 200);

    const { body } = await api("GET", "/devices", { token });
    assert.ok(Date.now() - Date.parse(body.account.createdAt) < 60_000);
    assert.equal(body.devices.length, 20);
    const { seenAt, ...newest } = body.devices[0];
    assert.deepEqual(newest, { id: "device-5", ...MAC });
    assert.ok(Date.now() - Date.parse(seenAt) < 60_000);
    assert.ok(!body.devices.some((device: { id: string }) => device.id === "device-0"), "the one seen longest ago goes");

    assert.deepEqual((await api("GET", "/devices", { token: theirs.accessToken })).body.devices, []);
    assert.equal((await api("DELETE", "/devices/device-5", { token: theirs.accessToken })).status, 200);
    assert.equal((await api("GET", "/devices", { token })).body.devices.length, 20);
    for (let i = 0; i < 2; i++) assert.deepEqual((await api("DELETE", "/devices/device-5", { token })).body, {});
    assert.equal((await api("GET", "/devices", { token })).body.devices.length, 19);
    assert.equal((await api("GET", "/devices")).status, 401);
  });

  test("an address outside the device's own network and other wrong shapes are refused", async () => {
    const { accessToken: token } = await signedUp();
    for (const wrong of [
      { addresses: ["8.8.8.8"] },
      { addresses: ["2001:db8::1"] },
      { addresses: ["127.0.0.1"] },
      { addresses: ["studio.local"] },
      { addresses: Array(9).fill("10.0.0.1") },
      { key: "AB".repeat(32) },
      { kind: "tablet" },
      { name: "x".repeat(81) },
      { port: 65536 },
    ]) {
      const refused = await api("PUT", "/devices/studio-imac", { token, body: { ...MAC, ...wrong } });
      assert.deepEqual([refused.status, refused.body], [400, { code: "INVALID_REQUEST" }], JSON.stringify(wrong));
    }
    assert.deepEqual((await api("GET", "/devices", { token })).body.devices, []);
  });
});
