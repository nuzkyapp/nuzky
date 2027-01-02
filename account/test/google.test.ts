import assert from "node:assert/strict";
import { after, before, describe, test } from "node:test";
import {
  authorizeUrl,
  Browser,
  exchange,
  loopback,
  openDatabase,
  rawRequest,
  refresh,
  signInByCode,
  startStack,
  unconfirmedAccount,
  uniqueEmail,
  type Stack,
} from "./harness.ts";

let stack: Stack;

before(async () => {
  stack = await startStack();
});
after(async () => {
  await stack?.stop();
});

const signInWithGoogle = (browser: Browser, email: string) => signInWith("google", browser, email);

async function signInWith(provider: "google" | "apple", browser: Browser, email: string, extra: Record<string, string> = {}) {
  const redirectUri = loopback();
  const { url, verifier, state } = authorizeUrl(stack.url, redirectUri, { provider, prompt: "login", ...extra });
  const toProvider = await browser.follow(url, (next) => next.origin === stack[provider]);
  const chooser = new URL(toProvider.final);
  chooser.searchParams.set("login_hint", email);
  const toApp = await browser.follow(chooser.toString(), (next) => next.port === new URL(redirectUri).port);
  const callback = toApp.final;
  assert.equal(`${callback.origin}${callback.pathname}`, redirectUri);
  assert.equal(callback.searchParams.get("state"), state);
  const tokens = await exchange(stack.url, callback.searchParams.get("code")!, redirectUri, verifier);
  assert.equal(tokens.status, 200, JSON.stringify(tokens.body));
  return { tokens: tokens.body as Record<string, string> };
}

async function userinfo(accessToken: string) {
  const response = await fetch(`${stack.url}/api/auth/oauth2/userinfo`, { headers: { authorization: `Bearer ${accessToken}` } });
  assert.equal(response.status, 200);
  return (await response.json()) as Record<string, unknown>;
}

describe("Google", () => {
  test("the README sequence signs in through the mock Google from the sign-in page", async () => {
    const browser = new Browser(stack.url);
    const email = uniqueEmail("google");
    const redirectUri = loopback();
    const { url, verifier, state } = authorizeUrl(stack.url, redirectUri);

    const page = await browser.get(url);
    assert.equal(page.status, 302);
    const signIn = new URL(page.headers.get("location")!, stack.url);
    assert.equal(signIn.pathname, "/sign-in");
    const html = await (await browser.get(signIn.toString())).text();
    assert.match(html, /Continue with Google/);

    const start = await browser.get(`/sign-in/google${signIn.search}`);
    assert.equal(start.status, 302);
    const chooser = new URL(start.headers.get("location")!);
    assert.equal(chooser.origin, stack.google);
    assert.equal(chooser.searchParams.get("prompt"), "select_account");
    assert.equal(chooser.searchParams.get("scope"), "openid email profile");
    assert.equal(chooser.searchParams.get("code_challenge_method"), "S256");
    assert.equal(chooser.searchParams.get("access_type"), null);
    chooser.searchParams.set("login_hint", email);

    const fromGoogle = await browser.get(chooser.toString());
    const callback = new URL(fromGoogle.headers.get("location")!);
    assert.equal(callback.pathname, "/api/auth/callback/google");
    const toApp = await browser.get(callback.toString());
    assert.equal(toApp.status, 302);
    const app = new URL(toApp.headers.get("location")!);
    assert.equal(`${app.origin}${app.pathname}`, redirectUri);
    assert.equal(app.searchParams.get("state"), state);

    const tokens = await exchange(stack.url, app.searchParams.get("code")!, redirectUri, verifier);
    assert.equal(tokens.status, 200);
    const claims = await userinfo(String(tokens.body.access_token));
    assert.equal(claims.email, email);
    assert.equal(claims.email_verified, true);
    assert.equal(claims.name, email.split("@")[0]);
  });

  test("cancelling at Google comes back to the sign-in page with a message instead of going to Google again", async () => {
    const browser = new Browser(stack.url);
    const { url } = authorizeUrl(stack.url, loopback(), { provider: "google" });
    const { final } = await browser.follow(url, (next) => next.origin === stack.google);
    const cancelled = new URL(`${stack.url}/api/auth/callback/google`);
    cancelled.searchParams.set("error", "access_denied");
    cancelled.searchParams.set("state", final.searchParams.get("state")!);

    const back = await browser.get(cancelled.toString());
    assert.equal(back.status, 302);
    const signIn = new URL(back.headers.get("location")!, stack.url);
    assert.equal(signIn.pathname, "/sign-in");
    assert.equal(signIn.searchParams.get("provider"), "google");

    const page = await browser.get(signIn.toString());
    assert.equal(page.status, 200);
    assert.match(await page.text(), /Signing in with Google didn&#x27;t finish/);
  });

  test("Google and Apple sign in the owner of an address that someone signed up with but never confirmed", async () => {
    for (const provider of ["google", "apple"] as const) {
      const email = uniqueEmail("taken");
      const squatter = new Browser(stack.url);
      const squatterPassword = "squatter password 1";
      await unconfirmedAccount(stack, email, squatterPassword);

      const owner = new Browser(stack.url);
      const { tokens } = await signInWith(provider, owner, email);
      const claims = await userinfo(tokens.access_token);
      assert.equal(claims.email, email);
      assert.equal(claims.email_verified, true);

      const after = await squatter.post("/api/auth/sign-in/email", { email, password: squatterPassword });
      assert.equal(after.status, 401, "the unconfirmed password no longer opens the account");
    }
  });

  test("a Google account's first password is checked for leaks too", async () => {
    const browser = new Browser(stack.url);
    await signInWithGoogle(browser, uniqueEmail("first-password"));
    const leaked = await browser.post("/api/account/set-password", { newPassword: "password1234" });
    assert.equal(leaked.status, 400);
    assert.equal((await leaked.json()).code, "PASSWORD_COMPROMISED");
    assert.equal((await browser.post("/api/account/set-password", { newPassword: "a password of my own" })).status, 200);
  });

  test("the pages the phone app opens show Google only beside Apple, also after an error, and keep saying the phone asked", async () => {
    const without = await startStack("--no-apple");
    try {
      for (const on of [stack, without]) {
        const offered = on.apple !== null;
        const options = async (query: string) => (await fetch(`${on.url}/api/auth/sign-in/options${query}`)).json();
        assert.deepEqual(await options(""), { apple: offered, google: true });
        assert.deepEqual(await options("?app=phone"), { apple: offered, google: offered });

        const browser = new Browser(on.url);
        const { url } = authorizeUrl(on.url, loopback(), { app: "phone" });
        const signIn = new URL((await browser.get(url)).headers.get("location")!, on.url);
        const seen = new Set<string>();
        const pages = [signIn.toString(), `${signIn}&error=access_denied`, "/sign-in?deleted=1&app=phone", "/error?error=server_error&app=phone"];
        for (let page = pages.shift(); page; page = pages.shift()) {
          const response = await browser.get(page);
          const next = response.headers.get("location");
          const html = await response.text();
          if (html.includes("Email me a code"))
            for (const name of ["Continue with Apple", "Continue with Google"]) assert.equal(html.includes(name), offered, `${name} on ${page}`);
          const links = [...html.matchAll(/href="(\/(?:sign-in|forgot-password|account)[^"]*)"/g)].map(([, link]) => link.replaceAll("&amp;", "&"));
          for (const link of next ? [next] : links) {
            assert.equal(new URL(link, on.url).searchParams.get("app"), "phone", link);
            if (!link.startsWith("/sign-in/") && !seen.has(link)) pages.push((seen.add(link), link));
          }
        }
        for (const path of ["/sign-in", "/forgot-password", "/account"])
          assert.ok([...seen].some((link) => link.startsWith(path)), `no page leads to ${path}`);
        const refused = await browser.get(url.replace("client_id=nuzky-desktop", "client_id=other"));
        assert.match(refused.headers.get("location")!, /\/error\?.*app=phone/);
        if (!offered) for (const path of ["/sign-in/apple", "/sign-in/google?app=phone"]) assert.equal((await browser.get(path)).status, 404);
      }
    } finally {
      await without.stop();
    }
  });

  test("a second Google sign-in reaches the same account", async () => {
    const email = uniqueEmail("again");
    const first = await signInWithGoogle(new Browser(stack.url), email);
    const second = await signInWithGoogle(new Browser(stack.url), email);
    assert.equal((await userinfo(first.tokens.access_token)).sub, (await userinfo(second.tokens.access_token)).sub);
  });
});

async function revocations(answer?: string) {
  const response = await fetch(`${stack.apple}/revocations${answer ? `?answer=${answer}` : ""}`);
  return (await response.json()) as { issued: string[]; revoked: string[] };
}

describe("Apple", () => {
  test("signs in on the computer and the phone, keeps the name Apple tells once and joins the account of the same address", async () => {
    const email = uniqueEmail("apple");
    const first = await signInWith("apple", new Browser(stack.url), email);
    const claims = await userinfo(first.tokens.access_token);
    assert.deepEqual([claims.email, claims.email_verified, claims.name], [email, true, "Ada Appleseed"]);

    const phone = await signInWith("apple", new Browser(stack.url), email, { app: "phone" });
    const google = await signInWithGoogle(new Browser(stack.url), email);
    const browser = new Browser(stack.url);
    assert.equal((await signInByCode(browser, stack, email)).status, 200);
    for (const { tokens } of [phone, google]) {
      const again = await userinfo(tokens.access_token);
      assert.deepEqual([again.sub, again.name, again.picture], [claims.sub, claims.name, `${stack.google}/picture.jpg`]);
    }
    const page = await (await browser.get("/account")).text();
    assert.ok(page.includes("Apple, Google, or an emailed code"), "the account page names every way to sign in");

    const { issued } = await revocations();
    const database = openDatabase(stack);
    const { plain } = database.prepare("SELECT count(idToken) AS plain FROM account").get() as { plain: number };
    assert.equal(plain, 0, "no ID token is kept as plain text");
    const kept = database.prepare("SELECT refreshToken FROM account WHERE providerId = 'apple' ORDER BY updatedAt DESC LIMIT 1").get() as { refreshToken: string };
    database.close();
    assert.ok(kept.refreshToken && !kept.refreshToken.includes(issued.at(-1)!), "Apple's token is kept encrypted");
    assert.equal((await browser.post("/api/auth/delete-user", {})).status, 200);
    assert.deepEqual((await revocations()).revoked, [issued.at(-1)], "deleting the account ends its sign-in at Apple");
  });

  test("an account is deleted soon also when Apple refuses to end its sign-in or never answers", async () => {
    try {
      for (const answer of ["refuse", "never"]) {
        const browser = new Browser(stack.url);
        const { tokens } = await signInWith("apple", browser, uniqueEmail(answer));
        await revocations(answer);
        const started = Date.now();
        assert.equal((await browser.post("/api/auth/delete-user", {})).status, 200, answer);
        assert.ok(Date.now() - started < 6000, `${answer}: ${Date.now() - started} ms`);
        assert.equal((await refresh(stack.url, tokens.refresh_token)).body.error, "invalid_grant");
      }
    } finally {
      await revocations("revoke");
    }
  });

  test("an answer from Apple counts only in the browser that asked, and only as a posted form", async () => {
    const email = uniqueEmail("carried");
    const asking = new Browser(stack.url);
    const { url } = authorizeUrl(stack.url, loopback(), { provider: "apple" });
    const { final } = await asking.follow(url, (next) => next.origin === stack.apple);
    assert.equal(final.searchParams.get("response_mode"), "form_post");
    final.searchParams.set("login_hint", email);

    const victim = new Browser(stack.url);
    const { final: ended } = await victim.follow(final.toString(), (next) => next.pathname === "/sign-in");
    assert.equal(ended.pathname, "/sign-in");
    assert.ok(ended.searchParams.get("error"));
    assert.match(await (await victim.get(ended.toString())).text(), /Signing in with Apple didn&#x27;t finish/);
    assert.equal((await victim.get("/account")).status, 307);

    const headers = { "content-type": "application/x-www-form-urlencoded", origin: "https://appleid.apple.com" };
    const foreign = (path: string, type = headers["content-type"]) =>
      rawRequest(new URL(path, stack.url), "POST", { ...headers, "content-type": type }, "code=x&state=y");
    assert.equal((await foreign("/api/auth/callback/apple", "application/json")).status, 415);
    assert.equal((await foreign("/api/auth/callback/google")).status, 404);
    assert.equal((await foreign("/api/auth/sign-in/email")).status, 403);
  });

  test("an address Apple doesn't vouch for makes no account", async () => {
    const email = uniqueEmail("unproven");
    const browser = new Browser(stack.url);
    const { url } = authorizeUrl(stack.url, loopback(), { provider: "apple" });
    const { final } = await browser.follow(url, (next) => next.origin === stack.apple);
    final.searchParams.set("login_hint", email);
    final.searchParams.set("email_verified", "false");
    const { final: ended } = await browser.follow(final.toString(), (next) => next.pathname === "/sign-in");
    assert.equal(ended.searchParams.get("error"), "email_not_verified");
    assert.equal((await browser.get("/account")).status, 307);
  });
});

describe("unconfirmed sign-ups", () => {
  test("disappear after their time, so the address is free again", async () => {
    const short = await startStack("--unverified-ttl-seconds", "1");
    try {
      const email = uniqueEmail("stale");
      const browser = new Browser(short.url);
      const password = "stale password 12";
      await unconfirmedAccount(short, email, password);
      assert.equal((await browser.post("/api/auth/sign-in/email", { email, password })).status, 403);
      await new Promise((resolve) => setTimeout(resolve, 2500));
      assert.equal((await browser.post("/api/auth/sign-in/email", { email, password })).status, 401);
    } finally {
      await short.stop();
    }
  });
});
