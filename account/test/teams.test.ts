import assert from "node:assert/strict";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { existsSync, readdirSync } from "node:fs";
import path from "node:path";
import { after, before, describe, test } from "node:test";
import { Browser, json, openDatabase, signedInApp, signInByCode, startStack, uniqueEmail, waitForMail, type Stack } from "./harness.ts";

const LIMIT = 1_000_000;
const NOT_FOUND = { status: 404, body: { code: "NOT_FOUND" } };
let stack: Stack;

before(async () => {
  stack = await startStack("--team-limit-bytes", String(LIMIT));
});
after(async () => {
  await stack?.stop();
});

async function api(token: string, method: string, path: string, body?: unknown) {
  const headers = { authorization: `Bearer ${token}`, ...(body === undefined ? {} : { "content-type": "application/json" }) };
  const response = await fetch(`${stack.url}/api/auth/teams${path}`, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  return { status: response.status, body: await json(response) };
}

const hash = (data: Buffer) => createHash("sha256").update(data).digest("hex");

async function upload(token: string, team: string, data: Buffer, sha256 = hash(data)) {
  const response = await fetch(`${stack.url}/api/auth/teams/${team}/files/${sha256}`, {
    method: "PUT",
    headers: { authorization: `Bearer ${token}` },
    body: new Uint8Array(data),
  });
  return { status: response.status, body: await json(response) };
}

async function founded() {
  const admin = await signedInApp(stack, uniqueEmail("admin"));
  const team = (await api(admin.accessToken, "POST", "", { name: "Acme" })).body.id as string;
  return { ...admin, team };
}

async function invited(token: string, team: string, email: string) {
  const { status, body } = await api(token, "POST", `/${team}/invites`, { email });
  assert.equal(status, 200);
  const { text } = (await waitForMail(stack.mail, email)).findLast((mail) => mail.code === null)!;
  return { id: String(body.id), link: /https?:\S+/.exec(text)![0] };
}

const accept = async (browser: Browser, invite: string, code?: string) => {
  const response = await browser.post("/api/account/teams/accept", { invite, code });
  return { status: response.status, body: await json(response) };
};

const moved = (revision: number, changedAt = new Date().toISOString()) => ({ id: randomUUID(), revision, changedAt });
const moving = (revision: number, changedAt?: string) => new URLSearchParams({ ...moved(revision, changedAt), revision: String(revision) });

const logo = (sha256: string) => ({ id: randomUUID(), revision: 0, changedAt: new Date().toISOString(), kind: "image", name: "Logo", meta: { fileName: "logo.png" }, sha256 });

describe("teams", () => {
  test("someone outside a team, or removed from it, gets the answer of a team that does not exist", async () => {
    const { accessToken, team } = await founded();
    const file = randomBytes(1000);
    assert.equal((await upload(accessToken, team, file)).status, 200);
    const item = randomUUID();
    assert.equal((await api(accessToken, "PUT", `/${team}/items/${item}`, logo(hash(file)))).status, 200);

    const other = await signedInApp(stack, uniqueEmail("other"));
    const refused = async () => {
      const asked: [string, string, unknown?][] = [
        ["GET", ""],
        ["PUT", "", { name: "Mine" }],
        ["DELETE", ""],
        ["GET", "/items"],
        ["PUT", `/items/${item}`, logo(hash(file))],
        ["DELETE", `/items/${item}`],
        ["GET", `/items/${item}/history`],
        ["POST", `/items/${item}/revert`, { revision: 1 }],
        ["POST", "/invites", { email: other.email }],
        ["DELETE", "/trash"],
        ["GET", `/files/${hash(file)}`],
      ];
      for (const [method, rest, body] of asked) assert.deepEqual(await api(other.accessToken, method, `/${team}${rest}`, body), NOT_FOUND, `${method} ${rest}`);
      assert.deepEqual(await upload(other.accessToken, team, file), NOT_FOUND);
      assert.deepEqual((await api(other.accessToken, "GET", "")).body.teams, []);
    };
    await refused();

    const { id, link } = await invited(accessToken, team, other.email);
    await other.browser.get(link);
    assert.equal((await accept(other.browser, id)).status, 200);
    assert.equal((await api(other.accessToken, "GET", `/${team}/items`)).body.items.length, 1);
    assert.equal((await api(other.accessToken, "DELETE", `/${team}/trash`)).status, 403);
    const me = (await api(other.accessToken, "GET", `/${team}`)).body.members.find((member: { me: boolean }) => member.me).id;
    assert.equal((await api(accessToken, "DELETE", `/${team}/members/${me}`)).status, 200);
    await refused();
  });

  test("uploads at once never take more than the limit, and a failed one gives its room back", async () => {
    const { accessToken, team } = await founded();
    const used = async () => (await api(accessToken, "GET", `/${team}`)).body.team.usedBytes;
    assert.equal((await upload(accessToken, team, randomBytes(LIMIT), "a".repeat(64))).status, 422);
    assert.equal(await used(), 0);

    const files = Array.from({ length: 4 }, () => randomBytes(400_000));
    const answers = await Promise.all(files.map((file) => upload(accessToken, team, file)));
    assert.deepEqual(answers.map(({ status }) => status).sort(), [200, 200, 409, 409]);
    assert.equal(answers.find(({ status }) => status === 409)!.body.code, "STORAGE_FULL");
    assert.equal(await used(), 800_000);
    const stored = files[answers.findIndex(({ status }) => status === 200)];
    assert.equal((await upload(accessToken, team, stored)).status, 200, "what is there already needs no room");
    assert.equal(await used(), 800_000);
  });

  test("nothing sent late or twice undoes what a colleague did meanwhile", async () => {
    const { accessToken, team } = await founded();
    const item = `/${team}/items/${randomUUID()}`;
    const offline = new Date().toISOString();
    const rule = (text: string, revision: number, changedAt = new Date().toISOString()) => ({ id: randomUUID(), revision, changedAt, kind: "rule", name: "Cuts", meta: { text } });
    const ahead = rule("Mine", 0, new Date(Date.now() + 700).toISOString());
    assert.equal((await api(accessToken, "PUT", item, ahead)).body.item.revision, 1);
    assert.equal((await api(accessToken, "PUT", item, rule("A colleague's", 1))).body.item.meta.text, "A colleague's");
    await new Promise((resolve) => setTimeout(resolve, 800));
    assert.equal((await api(accessToken, "PUT", item, ahead)).body.item.meta.text, "A colleague's");

    assert.deepEqual(await api(accessToken, "DELETE", `${item}?forever=1`), { status: 409, body: { code: "NOT_IN_TRASH" } });
    assert.ok((await api(accessToken, "DELETE", `${item}?${moving(2)}`)).body.item.deletedAt);
    assert.equal((await api(accessToken, "POST", `${item}/restore`, moved(3))).body.item.deletedAt, null);
    const late = await api(accessToken, "DELETE", `${item}?${moving(1, offline)}`);
    assert.deepEqual([late.body.item.deletedAt, late.body.made], [null, null]);

    assert.equal((await api(accessToken, "DELETE", `${item}?${moving(4)}`)).status, 200);
    assert.equal((await api(accessToken, "DELETE", `${item}?forever=1`)).status, 200);
    assert.deepEqual(await api(accessToken, "PUT", item, ahead), { status: 200, body: { item: null, made: 1 } });
  });

  test("a file two items share outlives the one deleted for good and goes with the other", async () => {
    const { accessToken, team } = await founded();
    const file = randomBytes(5000);
    const directory = path.join(path.dirname(stack.mail), "bucket", "team", team);
    await upload(accessToken, team, file);
    const items = [randomUUID(), randomUUID()];
    for (const item of items) assert.equal((await api(accessToken, "PUT", `/${team}/items/${item}`, logo(hash(file)))).status, 200);

    for (const item of items) assert.equal((await api(accessToken, "DELETE", `/${team}/items/${item}?${moving(1)}`)).status, 200);
    assert.equal((await api(accessToken, "DELETE", `/${team}/items/${items[0]}?forever=1`)).status, 200);
    const part = await fetch(`${stack.url}/api/auth/teams/${team}/files/${hash(file)}`, { headers: { authorization: `Bearer ${accessToken}`, range: "bytes=4000-" } });
    assert.equal(part.status, 206);
    assert.deepEqual(Buffer.from(await part.arrayBuffer()), file.subarray(4000));

    assert.equal((await api(accessToken, "DELETE", `/${team}/trash`)).status, 200);
    assert.deepEqual(await api(accessToken, "GET", `/${team}/files/${hash(file)}`), NOT_FOUND);
    const deadline = Date.now() + 5000;
    while (existsSync(directory) && readdirSync(directory).length && Date.now() < deadline) await new Promise((resolve) => setTimeout(resolve, 50));
    assert.deepEqual(readdirSync(directory), []);
  });
});

describe("invitations", () => {
  test("a new person gets from the email into the team, by the button and not by opening the link, and nobody after them", async () => {
    const { accessToken, team } = await founded();
    const email = uniqueEmail("new");
    const { id, link } = await invited(accessToken, team, email);
    const members = async () => (await api(accessToken, "GET", `/${team}`)).body.members.length;

    const browser = new Browser(stack.url);
    assert.equal((await browser.get(link)).headers.get("location"), "/invite");
    assert.match(await (await browser.get("/invite")).text(), /href="\/sign-in\?invite=1"/);
    assert.equal((await accept(browser, id)).status, 401);
    await signInByCode(browser, stack, email);
    await browser.get("/invite");
    assert.equal(await members(), 1);
    assert.deepEqual(await accept(browser, id), { status: 200, body: { team } });
    assert.equal(await members(), 2);

    const second = await signedInApp(stack, uniqueEmail("second"));
    await second.browser.get(link);
    assert.equal((await accept(second.browser, id)).body.code, "INVITE_GONE");
    assert.match(await (await second.browser.get("/invite")).text(), /no longer works/);
    assert.equal(await members(), 2);
  });

  test("an expired invitation lets nobody in", async () => {
    const { accessToken, team } = await founded();
    const late = await signedInApp(stack, uniqueEmail("late"));
    const { id, link } = await invited(accessToken, team, late.email);
    const database = openDatabase(stack);
    database.prepare("UPDATE team_invite SET expires_at = ? WHERE id = ?").run(new Date(Date.now() - 1000).toISOString(), id);
    database.close();
    await late.browser.get(link);
    assert.equal((await accept(late.browser, id)).body.code, "INVITE_GONE");
  });

  test("Google with another address keeps the invitation, which then needs the code sent to the invited one", async () => {
    const { accessToken, team } = await founded();
    const [address, own] = [uniqueEmail("work"), uniqueEmail("home")];
    const { id, link } = await invited(accessToken, team, address);
    const browser = new Browser(stack.url);
    await browser.get(link);
    const { final: chooser } = await browser.follow("/sign-in/google?invite=1", (url) => url.origin === stack.google);
    chooser.searchParams.set("login_hint", own);
    await browser.follow(chooser.toString(), (url) => url.origin === stack.url && url.pathname === "/invite");

    assert.equal((await accept(browser, id)).status, 400);
    const guess = async (code: string) => (await accept(browser, id, code)).body.code;
    assert.equal(await guess("000000"), "INVALID_OTP");
    assert.equal((await browser.post("/api/account/teams/invite-code", { invite: id })).status, 200);
    const { code } = (await waitForMail(stack.mail, address, 1)).at(-1)!;
    assert.equal(await guess(code === "111111" ? "222222" : "111111"), "INVALID_OTP");
    assert.deepEqual(await accept(browser, id, code!), { status: 200, body: { team } });
    const joined = (await api(accessToken, "GET", `/${team}`)).body.members.map((member: { email: string }) => member.email);
    assert.ok(joined.includes(own) && !joined.includes(address));
  });
});
