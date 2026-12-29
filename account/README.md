# Nuzky account server

The optional Nuzky account at `https://account.nuzky.app`: sign in with Apple, with Google or with a code sent by email, in the system browser, for one public native client, the Nuzky app on the computer and on the phone. A computer that is signed in can also sign a phone in with a code it shows. Nothing in Nuzky needs it. Signed in, the app keeps the creator's style and caption styles in it, the same on every computer and phone, and knows the account's devices so they find each other on the same network.

Next.js 16 (App Router, standalone output) with better-auth 1.7 and its OAuth 2.1 provider, SQLite through `node:sqlite`, Node 26. Deployment is in [`deploy/`](deploy/README.md).

## Endpoints for the app

The issuer is `https://account.nuzky.app/api/auth`. Every path below is under `https://account.nuzky.app`.

| | Path |
|---|---|
| Authorize | `GET /api/auth/oauth2/authorize` |
| Token | `POST /api/auth/oauth2/token` (form) |
| Revoke | `POST /api/auth/oauth2/revoke` (form, RFC 7009) |
| Userinfo | `GET /api/auth/oauth2/userinfo` with `Authorization: Bearer` |
| JWKS (ID token keys) | `GET /api/auth/jwks` |
| Discovery | `GET /api/auth/.well-known/openid-configuration` |
| Ways to sign in | `GET /api/auth/sign-in/options` |
| Page after a finished sign-in | `GET /done` |
| Page a computer's QR code opens | `GET /link` |

The client is `nuzky-desktop`, public (no secret), PKCE S256 required, no consent screen, grants `authorization_code` and `refresh_token` only. Its redirect is `http://127.0.0.1:<any port>/auth/callback`; `localhost`, `[::1]`, https, another path, a query or a trailing slash are refused, and the browser lands on `/error` instead of the given address. Scopes: `openid email profile offline_access nuzky`.

Authorize takes `response_type=code, client_id, redirect_uri, scope, state, nonce, code_challenge, code_challenge_method=S256`, and three optional parameters:

- `provider=apple` or `provider=google` sends a browser straight to that company.
- `prompt=login` shows the sign-in page even when the browser has a session.
- `app=phone` says that the phone app asks. The pages then show Google only while Apple is configured too, and hand `app=phone` on to each other: an iPhone app that offers another company's sign-in for its account owes the App Store one that can hide the email address too (App Review guideline 4.8). The phone app opens `/account?app=phone` as well, whose links keep it.

`GET /api/auth/sign-in/options` answers `{"apple": true, "google": true}` without a token. `apple` is true once Sign in with Apple is configured. `google` is true, but with `?app=phone` only while `apple` is.

Without a session and without `provider` the browser lands on `/sign-in`. With a session and without `prompt=login` it returns to the app at once.

The app gets `http://127.0.0.1:<port>/auth/callback?code=…&state=…&iss=https%3A%2F%2Faccount.nuzky.app%2Fapi%2Fauth`. The `iss` parameter (RFC 9207) is added by the library and equals the issuer. Once the app has the code it can redirect the browser to `/done`, which says "You're signed in. Go back to Nuzky. You can close this tab." None of the current flows sends `error=access_denied`: a cancelled Apple or Google sign-in comes back to `/sign-in` with a message, and the app's own Cancel ends the wait.

The token response has `access_token` (opaque), `refresh_token`, `expires_in` (3600), `expires_at`, `token_type` (`Bearer`), `scope` and `id_token`. A code lives 2 minutes and works once. A refresh token lives 30 days and rotates on every use. It keeps working after the browser's sign-in has ended. An hourly sweep forgets refresh tokens once their 30 days are over, with the access tokens they issued. Using a rotated one again within 60 seconds returns the same answer; after that it is refused with `invalid_grant` and the whole chain ends, so the app has to sign in again. A revoked token, a deleted account or an unknown token answers `400 {"error":"invalid_grant",…}`.

Userinfo answers `sub`, `name`, `email`, `email_verified`. `name` is empty for accounts made by email, the Google name for Google accounts, and for Apple accounts the name Apple tells once, at the first sign-in.

### Telemetry

Neither endpoint needs an account or a token. Both take only `Content-Type: application/json` (anything else answers `415`) and a body of at most 512 KiB (`413`).

`POST /api/telemetry` with `{"install": "<UUID v4, lowercase>", "version": "<at most 64 characters>", "system": "<at most 128 characters>", "events": [{"kind": "<^[a-z][A-Za-z]{0,31}$>", "at": "<ISO 8601 UTC>", "data": {…}}]}`, 1 to 500 events, each `data` an object of at most 64 KiB as JSON. It answers `200 {"stored": n, "skipped": m}`; an event whose `at` is more than 30 days old or more than a day ahead is skipped. Any kind is stored. A wrong shape answers `400 {"code":"INVALID"}` and stores nothing.

`POST /api/telemetry/delete` with `{"install": "<uuid>"}` deletes every event of that install and answers `200 {"deleted": n}`.

`429` comes with `Retry-After` in seconds: 30 batches an hour per install (deleting is not limited per install), 120 an hour per client address, and at most 5000 stored events per install in 24 hours, so a batch that would go above answers `429`. While the stored events take more than 1 GiB, `POST /api/telemetry` answers `503` with `Retry-After: 3600`. Retry after `429`, `503` and other `5xx`; never retry `400`, `413` or `415`.

## Sync

The app keeps one JSON document per kind in the account: `style` (EDIT.md and what learning knows of its rules) and `caption-styles` (`{"styles": […]}`). Both endpoints take the app's access token as `Authorization: Bearer`, which must be the `nuzky-desktop` client's with the `nuzky` scope, and answer `401` with `WWW-Authenticate` otherwise. Together with the history below they share a limit of 120 requests a minute per address.

| | Path |
|---|---|
| Read | `GET /api/auth/sync?style=<revision>&caption-styles=<revision>` |
| Write | `PUT /api/auth/sync/<kind>` with `{"revision": <the one the app has>, "body": {…}}` |

Read answers `{"documents": {"style": {"revision": 3, "body": {…}}, "caption-styles": {"revision": 0, "body": null}}}`; a kind whose revision the app named comes without its body. Revision 0 without a body is no document yet. Write stores the body as the next revision while the document is still at the given revision (0 creates it) and answers `{"revision": 4}`; otherwise `409 {"code": "CONFLICT", "revision", "body"}` with the document as it is now, which the app merges and writes again. A body is a JSON object of at most 256 KB, larger answers `413`; an unknown kind `404`. A write may say where it comes from, `"origin": {"computer", "computerId", "label"}`, short texts the history shows (80, 80 and 200 characters at most), otherwise `400`.

Every stored revision is kept with its origin for 90 days, at most 500 of each document, and always the one the document is at; an hourly sweep forgets the rest. `GET /api/auth/sync/<kind>/history` answers `{"revisions": [{"revision", "computer", "computerId", "label", "at"}]}` newest first, without the bodies, and `GET /api/auth/sync/<kind>/history/<revision>` one of them with its `body`, or `404` once it is forgotten. Deleting the account deletes its documents and their history.

## Signing in a phone with a code from a computer

A computer that is signed in shows a QR code of `https://account.nuzky.app/link#<secret>`, and the phone app signs in with the secret, without a browser. The secret is in the fragment, so a browser never sends it to the server. These requests take only `Content-Type: application/json` (`415` otherwise) and at most 16 KB (`413`), need no `Origin`, ignore cookies and set none. Together they share a limit of 120 requests a minute per address. A wrong shape answers `400 {"code": "INVALID_REQUEST"}`, a missing or foreign token `401` as sync does. Names have 1 to 80 characters.

| | Path |
|---|---|
| Make a code, with the app's token | `POST /api/auth/link` with `{"computer": "<name>"}` |
| How it stands, with a token of the same account | `GET /api/auth/link/<id>` |
| Whose it is | `POST /api/auth/link/peek` with `{"secret"}` |
| Sign in with it | `POST /api/auth/link/redeem` with `{"secret", "device": "<name>", "oauth_query"}` |

Making one answers `{"id", "secret", "expiresIn": 300}`. The server keeps only the SHA-256 of the secret. An account has at most 5 live codes; a sixth ends the oldest. `GET /api/auth/link/<id>` answers `{"state": "waiting" | "used" | "expired", "device": "<name>" | null}`, or `404 {"code": "NOT_FOUND"}` for another account's code and from about an hour after its time.

Peek answers `{"email", "name", "computer"}` and leaves the code as it was. An unknown, used or expired one answers `404 {"code": "NOT_FOUND"}`, also from redeem.

To sign in, the phone asks authorize with its own PKCE challenge, takes the signed query from the `302` to `/sign-in?<signed query>` without opening it, and sends it as `oauth_query`. Redeem uses the code up, of two at once for one, and answers `200 {"redirect": true, "url": "http://127.0.0.1:<port>/auth/callback?code=…&state=…&iss=…"}`; the phone reads the code from that address and exchanges it with its verifier. A missing `oauth_query` answers `400 {"code": "INVALID_REQUEST"}`, a changed or expired one `400 {"error": "invalid_signature"}` as signing in on the page does, and neither uses the code up. The session the server makes on the way is told to nobody and is deleted once the phone has its tokens, which go on without it.

`/link` in a phone's browser offers Open Nuzky, which opens `nuzky://link?secret=<secret>`.

## Devices

The devices signed in to an account, so a phone finds the computer on the same network. All take the app's token, like sync, and share a limit of 120 requests a minute per address.

| | Path |
|---|---|
| Store or refresh | `PUT /api/auth/devices/<id>` with `{"name", "kind": "computer" \| "phone", "key", "addresses", "port"}` |
| List | `GET /api/auth/devices` |
| Forget | `DELETE /api/auth/devices/<id>` |

`<id>` is 8 to 80 characters of `[A-Za-z0-9_-]`, `name` 1 to 80 characters, `key` 64 lowercase hex digits, `port` 0 to 65535 and `addresses` at most 8 IPv4 or IPv6 literals. Only private, link-local, carrier-grade NAT (`100.64.0.0/10`) and unique local addresses are taken, without a zone such as `%en0`. Anything else answers `400 {"code": "INVALID_REQUEST"}` and stores nothing. PUT and DELETE answer `{}`, DELETE also when the device is gone.

The list answers `{"account": {"createdAt": "<ISO 8601>"}, "devices": [{"id", "name", "kind", "key", "addresses", "port", "seenAt"}]}`, newest seen first. An account keeps 20 devices, and the one seen longest ago goes; an hourly sweep forgets those not refreshed for 60 days. Deleting the account deletes its devices and codes.

## Behaviour

- Signing in by email needs no password: the page sends a 6-digit code and the code signs in, making the account when there is none. A code works once and for 10 minutes, three wrong guesses end it, only its hash is stored, and a new one replaces it. The page and the answers are the same whether or not the address has an account.
- An address gets at most 20 codes an hour, whoever asks, for signing in and for resetting a password together. That bounds guessing from many client addresses at once.
- "Use a password instead" is for accounts that have a password. New ones set it with Forgot password or on `/account`. An account from when people signed up with a password, whose address was never confirmed, still signs in with it: the first time it waits for a code sent to the address and then keeps the password.
- When the owner of such an address signs in with a code, Apple or Google instead, the unconfirmed password and its sessions are removed first, so whoever typed the password cannot get in. Unconfirmed accounts that have only a password are deleted after 24 hours.
- `/sign-up` leads to `/sign-in` with its query.
- Password reset by code gives the same answer whether or not the address has an account, then signs in and continues to the app. It signs out the other browsers.
- Apple and Google accounts join the account of the same confirmed address, by the company's `email_verified`; an address it doesn't vouch for makes no account. An address hidden with Apple's relay is an address like any other, so it makes an account of its own.
- Apple answers with a form its page posts to `/api/auth/callback/apple`, since it gives the name and email no other way. The post comes from Apple's site and so without our cookies. That path takes only such a form, and only passes it on as a `GET` of the same address, where the state cookie must be the one of the browser that asked. Each request for Apple's tokens gets a client secret of its own that lives 5 minutes.
- Passwords are hashed with argon2id (19 MiB, 2 passes, 1 lane), need at least 10 characters and are checked against Have I Been Pwned (only the first 5 characters of the SHA-1 leave the server).
- Rate limits are stored in SQLite and keyed by the client address that Caddy puts in `X-Forwarded-For`: 5 password sign-ins, 5 sign-in codes sent and 10 checked per minute, 3 per minute for the other codes, and better-auth's defaults elsewhere. The limits of sync, devices, codes from a computer and codes per email address are counted in memory, so a sync check that finds nothing new writes nothing to the database.
- Every browser POST must carry this server's `Origin`; only `/oauth2/token`, `/oauth2/revoke`, `/link`, `/link/peek`, `/link/redeem` and Apple's callback accept requests without one. Every other better-auth endpoint answers 404, including dynamic client registration.
- Telemetry is kept in its own `telemetry.db` beside `account.db` and is not backed up. A row holds the SHA-256 of the install id, never the id, with the kind, the time, the version, the system and the event's data, and nothing ties it to an account. No address, header or cookie is stored, the per-address limit is counted in memory only, and Caddy does not log `/api/telemetry*`. Rows are deleted 90 days after they arrived.
- `/admin` shows the telemetry of the last 7 or 30 days to a browser signed in with an address in `ADMIN_EMAILS`. Everyone else gets a 404.
- `/account` shows who is signed in, changes the password (or sets the first one), signs this browser out and deletes the account. Deleting and setting a password need a sign-in from the last 10 minutes. Deleting removes the sessions, linked accounts and OAuth tokens, so the app's next refresh gets `invalid_grant`.
- Deleting an account that signs in with Apple first revokes its refresh token at the `revocation_endpoint` Apple's discovery names, as App Review guideline 5.1.1(v) asks. When Apple refuses or takes more than 4 seconds, the server logs that without the token or address and deletes the account all the same.

## Development

```sh
cd account
npm ci
npm run typecheck && npm run lint
npm run build
npm test
```

`npm test` starts the built server through `scripts/e2e-server.mjs` for each test file, so build first.

## The end-to-end server

```sh
node account/scripts/e2e-server.mjs --data <dir> [--port <port>] [--access-token-seconds <s>] [--telemetry-retention-seconds <s>] [--admin-emails <a,b>] [--no-apple]
```

It starts the built server (`npm ci && npm run build` in `account/` first) on a free port of 127.0.0.1 with a fresh database in `<dir>`, a mock Google and a mock Apple (`oauth2-mock-server`) and the file mail transport, and prints one line on stdout once the server answers:

```json
{"url":"http://127.0.0.1:65047","google":"http://127.0.0.1:65046","apple":"http://127.0.0.1:65048","mail":"/abs/dir/mail"}
```

Everything else goes to stderr. SIGTERM or SIGINT stops the server and the mocks. `--no-apple` starts it without Sign in with Apple, and `apple` is then `null`. Each mail is one file in `mail`, `{"to","subject","text","code"}`, where `code` is the 6-digit code or `null`.

The mock Google signs in as the address in `login_hint` on its authorize URL, `google-user@example.com` without one, with `email_verified: true` and the name before the `@`. It also answers the Have I Been Pwned range API, where only `password1234` is leaked.

The mock Apple does the same with `login_hint`, `apple-user@privaterelay.appleid.com` without one, and `email_verified=false` on its authorize URL makes it not vouch for the address. It answers with a page whose form posts to the callback, with the name Ada Appleseed the first time an address signs in, and its token endpoint takes only a client secret signed with the server's key for that request. `/auth/revoke` takes the same. `GET <apple>/revocations` answers `{"issued": […], "revoked": […]}`, the refresh tokens it gave out and the ones revoked; `?answer=refuse` or `?answer=never` makes it refuse or never answer the next ones, and `?answer=revoke` ends that.

### Signing in by email without JavaScript

This is what `test/email.test.ts` runs as "the README sequence". Keep one cookie jar for the server's address. Send `Accept: text/html` and no `Sec-Fetch-*` headers on every GET, as a browser navigation would; send `Content-Type: application/json`, `Accept: application/json` and `Origin: <url>` on every POST.

1. `GET <url>/api/auth/oauth2/authorize?response_type=code&client_id=nuzky-desktop&redirect_uri=http%3A%2F%2F127.0.0.1%3A<port>%2Fauth%2Fcallback&scope=openid+email+profile+offline_access+nuzky&state=<state>&nonce=<nonce>&code_challenge=<S256 of verifier>&code_challenge_method=S256` answers `302` to `/sign-in?<signed query>`. Keep that query string, without the `?`, as `oauth_query`.
2. `POST <url>/api/auth/email-otp/send-verification-otp` with `{"email":…, "type":"sign-in"}` answers `200 {"success":true}`.
3. Read the newest file in `mail` whose `to` is the address and take its `code`.
4. `POST <url>/api/auth/sign-in/email-otp` with `{"email":…, "otp":<code>, "oauth_query":<oauth_query>}` answers `200 {"redirect":true,"url":"http://127.0.0.1:<port>/auth/callback?code=…&state=<state>&iss=…"}` and sets the session cookie.
5. `POST <url>/api/auth/oauth2/token` as a form with `grant_type=authorization_code, code, redirect_uri, client_id=nuzky-desktop, code_verifier`.

It makes the account when there is none. Signing in later is the same with `prompt=login` in step 1. An account with a password can replace steps 2 to 4 with `POST <url>/api/auth/sign-in/email` with `{"email","password","oauth_query"}`, which answers `200 {"redirect":true,"url":…}`.

### Signing in with Google without JavaScript

This is "the README sequence" in `test/google.test.ts`. Same headers and cookie jar; do not send the server's cookies to the mock.

1. `GET` the same authorize URL, answers `302` to `/sign-in?<signed query>`. With `&provider=google` on the authorize URL, `/sign-in` answers `307` to `/sign-in/google?…` by itself; follow it.
2. `GET <url>/sign-in/google?<signed query>` answers `302` to the mock's `/authorize?…` and sets a state cookie.
3. Add `&login_hint=<address>` to that URL and `GET` it. The mock answers `302` to `<url>/api/auth/callback/google?code=…&state=…`.
4. `GET` that callback with the cookie jar. It answers `302` to `http://127.0.0.1:<port>/auth/callback?code=…&state=<state>&iss=…`.
5. Exchange the code as above.

### Signing in with Apple without JavaScript

As with Google, with `provider=apple`, `/sign-in/apple` and the mock Apple. Step 3 answers `200` with a page instead of a redirect: `POST` the hidden inputs of its form as `application/x-www-form-urlencoded` to the form's `action`, `<url>/api/auth/callback/apple`, without the cookie jar, as a browser does coming from another site. That answers `302` to the same address with the fields as a query; go on with step 4.

## Configuration

| Variable | |
|---|---|
| `BASE_URL` | `https://account.nuzky.app` |
| `AUTH_SECRET` | At least 32 characters. It signs cookies and encrypts Google's and Apple's tokens and the signing keys. |
| `DATA_DIR` | Where `account.db` and `telemetry.db` live, `/data` by default. |
| `ADMIN_EMAILS` | Comma-separated addresses whose signed-in browser sees `/admin`. Empty by default. |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | The Google Cloud Web client. |
| `GOOGLE_DISCOVERY_URL` | Google's by default; tests point it at the mock. |
| `APPLE_CLIENT_ID`, `APPLE_TEAM_ID`, `APPLE_KEY_ID`, `APPLE_PRIVATE_KEY` | Sign in with Apple: the Services ID, the team, and the key with the text of its `.p8` file, where `\n` may stand for a new line. All four, or none to leave Apple out; the server refuses to start with some of them. |
| `APPLE_DISCOVERY_URL` | Apple's by default; tests point it at the mock. |
| `MAIL_TRANSPORT` | `smtp` (default) or `file`. |
| `SMTP_URL` | For example `smtps://user:password@smtp.example.com:465`. |
| `MAIL_FROM` | `Nuzky <account@nuzky.app>` by default. |
| `MAIL_DIR` | For the file transport. |
| `ACCOUNT_MODE` | `production` unless it is `test`. |

Unless `ACCOUNT_MODE=test`, the server refuses to start with an `http` base URL, a secret shorter than 32 characters, another Google or Apple discovery URL, the file mail transport, or any of the test-only variables `PWNED_PASSWORDS_URL`, `ACCESS_TOKEN_SECONDS`, `SESSION_SECONDS`, `REFRESH_REUSE_SECONDS`, `UNVERIFIED_TTL_SECONDS` and `TELEMETRY_RETENTION_SECONDS`.
