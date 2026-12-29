import { createHash, createPublicKey, generateKeyPairSync, verify } from "node:crypto";
import { createServer } from "node:http";
import { OAuth2Issuer, OAuth2Service } from "oauth2-mock-server";

export const DEFAULT_GOOGLE_EMAIL = "google-user@example.com";
export const DEFAULT_APPLE_EMAIL = "apple-user@privaterelay.appleid.com";
export const LEAKED_PASSWORD = "password1234";

function identity(email) {
  const address = email.toLowerCase();
  return {
    sub: `mock-${createHash("sha256").update(address).digest("hex").slice(0, 21)}`,
    email: address,
    email_verified: true,
    name: address.split("@")[0],
  };
}

function pwnedRange(prefix) {
  const leaked = createHash("sha1").update(LEAKED_PASSWORD).digest("hex").toUpperCase();
  const lines = ["0018A45C4D1DEF81644B54AB7F969B88D65:0", "00D4F6E8FA6EECAD2A3AA415EEC418D38EC:0"];
  if (leaked.startsWith(prefix.toUpperCase())) lines.push(`${leaked.slice(5)}:52579`);
  return lines.join("\r\n");
}

export async function startMockGoogle({ clientId }) {
  const issuer = new OAuth2Issuer();
  await issuer.keys.generate("RS256");
  const service = new OAuth2Service(issuer);
  const identities = new Map();

  service.on("beforeAuthorizeRedirect", ({ url }, req) => {
    const hint = typeof req.query.login_hint === "string" ? req.query.login_hint : DEFAULT_GOOGLE_EMAIL;
    identities.set(url.searchParams.get("code"), identity(hint));
  });
  service.on("beforeTokenSigning", (token, req) => {
    const found = identities.get(req.body?.code);
    if (found) Object.assign(token.payload, found, { aud: clientId });
  });

  const server = createServer((req, res) => {
    const range = /^\/range\/([0-9A-Fa-f]{5})$/.exec(req.url ?? "");
    if (!range) return service.requestHandler(req, res);
    res.writeHead(200, { "content-type": "text/plain" });
    res.end(pwnedRange(range[1]));
  });
  return listen(server, issuer);
}

async function listen(server, issuer) {
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const url = `http://127.0.0.1:${server.address().port}`;
  issuer.url = url;
  return {
    url,
    discoveryUrl: `${url}/.well-known/openid-configuration`,
    stop: () => new Promise((resolve) => server.close(resolve)),
  };
}

function decoded(part) {
  return JSON.parse(Buffer.from(part, "base64url").toString("utf8"));
}

/** Why Apple would refuse the client secret, or null when it is one the team made for this very request. */
function clientSecretProblem(secret, { clientId, teamId, keyId, publicKey }) {
  const [header, claims, signature] = String(secret).split(".");
  if (!signature) return "not a JWT";
  const key = { key: publicKey, dsaEncoding: "ieee-p1363" };
  if (!verify("sha256", Buffer.from(`${header}.${claims}`), key, Buffer.from(signature, "base64url"))) return "wrong signature";
  const { alg, kid } = decoded(header);
  const { iss, sub, aud, iat, exp } = decoded(claims);
  if (alg !== "ES256" || kid !== keyId) return "wrong header";
  if (iss !== teamId || sub !== clientId || aud !== "https://appleid.apple.com") return "wrong claims";
  const now = Date.now() / 1000;
  return iat > now + 5 || iat < now - 5 || exp < now ? "not made for this request" : null;
}

/**
 * Apple as the account server meets it: its page posts the code to the callback, with the name only the first time an
 * address signs in, and its token endpoint takes only a client secret signed with the key given to the server.
 */
export async function startMockApple({ clientId, teamId, keyId }) {
  const { privateKey, publicKey: publicPem } = generateKeyPairSync("ec", {
    namedCurve: "prime256v1",
    privateKeyEncoding: { type: "pkcs8", format: "pem" },
    publicKeyEncoding: { type: "spki", format: "pem" },
  });
  const publicKey = createPublicKey(publicPem);
  const issuer = new OAuth2Issuer();
  await issuer.keys.generate("RS256");
  const service = new OAuth2Service(issuer);
  const consents = new Map();
  const known = new Set();

  service.on("beforeAuthorizeRedirect", ({ url }, req) => {
    const email = String(req.query.login_hint ?? DEFAULT_APPLE_EMAIL).toLowerCase();
    consents.set(url.searchParams.get("code"), { email, nonce: req.query.nonce, verified: req.query.email_verified !== "false" });
    if (!known.has(email)) url.searchParams.set("user", JSON.stringify({ name: { firstName: "Ada", lastName: "Appleseed" }, email }));
    known.add(email);
  });
  service.on("beforeTokenSigning", (token, req) => {
    const consent = consents.get(req.body?.code);
    if (!consent) return;
    const { name: _name, ...identified } = identity(consent.email);
    Object.assign(token.payload, identified, { aud: clientId, nonce: consent.nonce, email_verified: consent.verified ? "true" : "false" });
  });
  service.on("beforeResponse", (response, req) => {
    const problem = clientSecretProblem(req.body?.client_secret, { clientId, teamId, keyId, publicKey });
    if (!problem && consents.delete(req.body?.code)) return;
    response.statusCode = 400;
    response.body = { error: problem ? "invalid_client" : "invalid_grant", error_description: problem ?? "unknown code" };
  });

  function postingPage(callback) {
    const escape = (text) => text.replaceAll("&", "&amp;").replaceAll('"', "&quot;");
    const inputs = [...callback.searchParams].map(([name, value]) => `<input type="hidden" name="${name}" value="${escape(value)}">`);
    const action = escape(callback.origin + callback.pathname);
    return `<!doctype html><title>Mock Apple</title><form method="post" action="${action}">${inputs.join("")}</form><script>document.forms[0].submit()</script>`;
  }

  const server = createServer((req, res) => {
    const { pathname, searchParams } = new URL(req.url ?? "/", "http://localhost");
    if (pathname !== "/authorize") return service.requestHandler(req, res);
    if (searchParams.get("response_mode") !== "form_post" || searchParams.get("client_id") !== clientId) {
      res.writeHead(400, { "content-type": "text/plain" });
      return res.end("invalid_request");
    }
    const end = res.end.bind(res);
    res.end = (body) => {
      const location = res.getHeader("location");
      if (!location) return end(body);
      res.removeHeader("location");
      res.writeHead(200, { "content-type": "text/html" });
      return end(postingPage(new URL(String(location))));
    };
    service.requestHandler(req, res);
  });
  return { ...(await listen(server, issuer)), clientId, teamId, keyId, privateKey };
}
