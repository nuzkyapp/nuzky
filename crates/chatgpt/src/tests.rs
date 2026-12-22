use super::*;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::{rand::SystemRandom, signature};
use serde_json::{Value, json};
use url::Url;

const CLIENT: &str = "oaiapp_nuzky_test";
const EMAIL: &str = "editor@example.test";
const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const RESOURCE: &str = "https://api.openai.com/v1";
type Params = BTreeMap<String, String>;

fn params(query: &str) -> Params {
    url::form_urlencoded::parse(query.as_bytes()).map(|(k, v)| (k.into_owned(), v.into_owned())).collect()
}

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("nuzky-chatgpt-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct SigningKey(signature::RsaKeyPair);
impl SigningKey {
    fn new() -> Self {
        let dir = TempDir::new();
        let path = dir.0.join("key.der");
        let output = Command::new("openssl")
            .args(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-outform", "DER", "-out"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let der = fs::read(path).unwrap();
        // OpenSSL 4 writes PKCS#8 here; OpenSSL 3.0, as on Ubuntu 24.04, the bare RSAPrivateKey.
        Self(signature::RsaKeyPair::from_pkcs8(&der).or_else(|_| signature::RsaKeyPair::from_der(&der)).unwrap())
    }
    fn jwks(&self) -> Value {
        let public: signature::RsaPublicKeyComponents<Vec<u8>> = self.0.public().into();
        json!({"keys": [{"kty": "RSA", "kid": "test-key", "alg": "RS256", "use": "sig",
            "n": URL_SAFE_NO_PAD.encode(public.n), "e": URL_SAFE_NO_PAD.encode(public.e)}]})
    }
    fn token(&self, header: Value, claims: &Value) -> String {
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap()),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap())
        );
        let mut sig = vec![0; self.0.public().modulus_len()];
        self.0.sign(&signature::RSA_PKCS1_SHA256, &SystemRandom::new(), signed.as_bytes(), &mut sig).unwrap();
        format!("{signed}.{}", URL_SAFE_NO_PAD.encode(sig))
    }
}
fn key() -> &'static SigningKey {
    static KEY: OnceLock<SigningKey> = OnceLock::new();
    KEY.get_or_init(SigningKey::new)
}
fn claims(issuer: &str, nonce: &str) -> Value {
    json!({"iss": issuer, "aud": CLIENT, "azp": CLIENT, "exp": now() + 3600,
        "nonce": nonce, "sub": "test-editor", "email": EMAIL})
}
fn header() -> Value {
    json!({"alg": "RS256", "kid": "test-key"})
}

#[test]
fn chatgpt_pkce_and_fresh_attempt_secrets() {
    assert_eq!(
        nuzky_oauth::challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    let a = Attempt::new("http://127.0.0.1:1234/auth/callback".into());
    let b = Attempt::new(a.redirect_uri.clone());
    let secrets = [&a.state, &a.nonce, &a.verifier, &b.state, &b.nonce, &b.verifier];
    for (i, secret) in secrets.iter().enumerate() {
        assert_eq!(secret.len(), 43);
        assert!(secret.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'));
        assert_eq!(URL_SAFE_NO_PAD.decode(secret).unwrap().len(), 32);
        assert!(secrets[i + 1..].iter().all(|other| secret != other));
    }
}

#[test]
fn chatgpt_callback_state_registration_and_errors() {
    let parse = |query: &str, saved: Option<&str>| oauth::parse_callback(query, "expected", saved);
    let success = Callback::Code { code: "issued-code".into(), client_id: CLIENT.into() };
    assert_eq!(parse(&format!("state=expected&code=issued-code&client_id={CLIENT}"), None), Ok(success));
    assert_eq!(parse("state=expected&error=access_denied", None), Ok(Callback::Denied));
    for suffix in ["code=issued-code", "error=access_denied", "error=server_error"] {
        for prefix in ["", "state=wrong&"] {
            assert_eq!(parse(&format!("{prefix}{suffix}"), Some(CLIENT)), Err(CallbackError::WrongState));
        }
    }
    for query in [
        "state=expected&code=issued-code",
        "state=expected&code=issued-code&client_id=dynamic_agent_client",
        "state=expected&client_id=oaiapp_nuzky_test",
    ] {
        assert!(matches!(parse(query, None), Err(CallbackError::Failed(_))));
    }
    assert_eq!(
        parse("state=expected&code=issued-code", Some(CLIENT)),
        Ok(Callback::Code { code: "issued-code".into(), client_id: CLIENT.into() })
    );
    assert!(matches!(
        parse("state=expected&code=issued-code&client_id=oaiapp_other", Some(CLIENT)),
        Err(CallbackError::Failed(_))
    ));
    let Err(CallbackError::Failed(why)) =
        parse("state=expected&error=server_error&error_description=Try%20later", None)
    else {
        panic!("expected the OAuth error")
    };
    assert!(why.contains("Try later"));
}

#[test]
fn chatgpt_id_token_identity_and_rejected_claims() {
    let key = key();
    let jwks = serde_json::from_value(key.jwks()).unwrap();
    let timestamp = now();
    let valid = claims(ISSUER, "attempt-nonce");
    let verify = |claims: &Value| {
        oauth::verify_id_token(&key.token(header(), claims), &jwks, ISSUER, CLIENT, "attempt-nonce", timestamp)
    };
    assert_eq!(verify(&valid).unwrap(), oauth::Identity { subject: "test-editor".into(), email: Some(EMAIL.into()) });
    let mut array_audience = valid.clone();
    array_audience["aud"] = json!(["another-app", CLIENT]);
    assert!(verify(&array_audience).is_ok());
    let mut skew = valid.clone();
    skew["exp"] = json!(timestamp - 59);
    assert!(verify(&skew).is_ok());
    for (field, value) in [
        ("iss", json!("https://other.example.test")),
        ("aud", json!("another-app")),
        ("aud", json!(["another-app", "also-other"])),
        ("azp", json!("another-app")),
        ("exp", json!(timestamp - 61)),
        ("nonce", json!("another-attempt")),
    ] {
        let mut bad = valid.clone();
        bad[field] = value;
        assert!(verify(&bad).is_err(), "accepted invalid {field}");
    }
}

#[test]
fn chatgpt_id_token_signature_key_algorithm_and_malformed_input() {
    let key = key();
    let valid = claims(ISSUER, "attempt-nonce");
    let jwks = serde_json::from_value(key.jwks()).unwrap();
    let verify = |token: &str| oauth::verify_id_token(token, &jwks, ISSUER, CLIENT, "attempt-nonce", now());
    let original = key.token(header(), &valid);
    let parts: Vec<_> = original.split('.').collect();
    let mut changed = valid.clone();
    changed["email"] = json!("intruder@example.test");
    let tampered =
        format!("{}.{}.{}", parts[0], URL_SAFE_NO_PAD.encode(serde_json::to_vec(&changed).unwrap()), parts[2]);
    assert!(verify(&tampered).is_err());
    assert!(verify(&key.token(json!({"alg": "RS256", "kid": "unknown-key"}), &valid)).is_err());
    assert!(verify(&SigningKey::new().token(header(), &valid)).is_err());
    for alg in ["none", "HS256"] {
        assert!(verify(&key.token(json!({"alg": alg, "kid": "test-key"}), &valid)).is_err());
    }
    for malformed in ["", "not-a-jwt", "a.b", "a.b.c", "a.b.c.d"] {
        assert!(verify(malformed).is_err());
    }
}

struct ServerState {
    authorize: Vec<Params>,
    token_requests: Vec<Params>,
    revokes: Vec<Params>,
    refresh_error: Option<(u16, Value)>,
    revoke_status: u16,
    denied: bool,
    cancel_on_exchange: Option<Arc<AtomicBool>>,
    plan: bool,
    expires_in: u64,
    generation: u64,
    current_refresh: String,
    last_response: Value,
    models: Value,
    model_statuses: Vec<u16>,
    model_headers: Vec<String>,
}
impl Default for ServerState {
    fn default() -> Self {
        Self {
            authorize: Vec::new(),
            token_requests: Vec::new(),
            revokes: Vec::new(),
            refresh_error: None,
            revoke_status: 200,
            denied: false,
            cancel_on_exchange: None,
            plan: true,
            expires_in: 3600,
            generation: 0,
            current_refresh: String::new(),
            last_response: Value::Null,
            models: json!({"models": []}),
            model_statuses: Vec::new(),
            model_headers: Vec::new(),
        }
    }
}

struct FakeOpenAi {
    issuer: String,
    state: Arc<Mutex<ServerState>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl FakeOpenAi {
    fn new() -> Self {
        let _ = key();
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let issuer = format!("http://{}", socket.local_addr().unwrap());
        let state = Arc::new(Mutex::new(ServerState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopped, origin) = (state.clone(), stop.clone(), issuer.clone());
        let worker = thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                match socket.accept() {
                    Ok((mut stream, _)) => {
                        let (method, target, body, headers) = read_request(&mut stream);
                        let url = Url::parse(&format!("{origin}{target}")).unwrap();
                        if url.path() == "/v1/models" {
                            shared.lock().unwrap().model_headers.push(headers);
                        }
                        let (status, location, body) =
                            serve(&method, &url, &body, &origin, &mut shared.lock().unwrap());
                        write!(stream,
                            "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{body}",
                            body.len(), location.map(|l| format!("Location: {l}\r\n")).unwrap_or_default()
                        ).unwrap();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("accepting the test request: {error}"),
                }
            }
        });
        Self { issuer, state, stop, worker: Some(worker) }
    }
}
impl Drop for FakeOpenAi {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let result = self.worker.take().unwrap().join();
        if !thread::panicking() {
            result.unwrap();
        }
    }
}

fn read_request(stream: &mut TcpStream) -> (String, String, String, String) {
    // On macOS an accepted socket keeps the listener's non-blocking mode, and a read before the data
    // arrives would fail.
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    let header_end = loop {
        let count = stream.read(&mut buffer).unwrap();
        assert!(count > 0, "request ended before headers");
        bytes.extend_from_slice(&buffer[..count]);
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
        assert!(bytes.len() < 64 * 1024);
    };
    let headers = String::from_utf8(bytes[..header_end].to_vec()).unwrap();
    let mut request = headers.lines().next().unwrap().split_whitespace();
    let method = request.next().unwrap().to_owned();
    let target = request.next().unwrap().to_owned();
    let length: usize = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, value)| value.trim().parse().unwrap());
    assert!(length < 64 * 1024);
    while bytes.len() < header_end + length {
        let count = stream.read(&mut buffer).unwrap();
        assert!(count > 0, "request ended before body");
        bytes.extend_from_slice(&buffer[..count]);
    }
    (method, target, String::from_utf8(bytes[header_end..header_end + length].to_vec()).unwrap(), headers)
}

fn serve(method: &str, url: &Url, body: &str, issuer: &str, s: &mut ServerState) -> (u16, Option<String>, String) {
    match (method, url.path()) {
        ("GET", "/v1/models") => {
            let status = if s.model_statuses.is_empty() { 200 } else { s.model_statuses.remove(0) };
            (status, None, s.models.to_string())
        }
        ("GET", "/api/accounts/authorize") => {
            let query = params(url.query().unwrap());
            let mut redirect = Url::parse(&query["redirect_uri"]).unwrap();
            assert_eq!(redirect.host_str(), Some("127.0.0.1"));
            assert_eq!(redirect.path(), "/auth/callback");
            let mut callback = redirect.query_pairs_mut();
            callback.append_pair("state", &query["state"]);
            if s.denied {
                callback.append_pair("error", "access_denied");
            } else {
                callback.append_pair("code", "test-code").append_pair("scope", SCOPES);
                if query["client_id"] == oauth::DYNAMIC_CLIENT {
                    callback.append_pair("client_id", CLIENT);
                }
            }
            drop(callback);
            s.authorize.push(query);
            (302, Some(redirect.into()), String::new())
        }
        ("GET", "/.well-known/jwks.json") => (200, None, key().jwks().to_string()),
        ("POST", "/api/accounts/oauth/token") => {
            let form = params(body);
            s.token_requests.push(form.clone());
            assert_eq!(form["client_id"], CLIENT);
            assert_eq!(form["resource"], RESOURCE);
            let refresh = form["grant_type"] == "refresh_token";
            if refresh {
                assert!(!form.contains_key("scope"));
                if let Some((status, body)) = &s.refresh_error {
                    return (*status, None, body.to_string());
                }
                if form["refresh_token"] != s.current_refresh {
                    return (400, None, json!({"error": "invalid_grant"}).to_string());
                }
            } else {
                assert_eq!(form["grant_type"], "authorization_code");
                if let Some(cancel) = &s.cancel_on_exchange {
                    cancel.store(true, Ordering::Relaxed);
                }
                let auth = s.authorize.last().unwrap();
                assert_eq!(form["code"], "test-code");
                assert_eq!(form["redirect_uri"], auth["redirect_uri"]);
                assert_eq!(auth["code_challenge_method"], "S256");
                assert_eq!(nuzky_oauth::challenge(&form["code_verifier"]), auth["code_challenge"]);
            }
            s.generation += 1;
            s.current_refresh = format!("test-refresh-{}", s.generation);
            let scope = if s.plan { SCOPES } else { "openid profile email offline_access resource.invoke" };
            let scope = if refresh { format!("{scope} refreshed-{}", s.generation) } else { scope.into() };
            let id_token = key().token(header(), &claims(issuer, &s.authorize.last().unwrap()["nonce"]));
            s.last_response = json!({"access_token": format!("test-access-{}", s.generation),
                "refresh_token": s.current_refresh, "id_token": id_token,
                "expires_in": s.expires_in + if refresh { s.generation } else { 0 }, "scope": scope});
            (200, None, s.last_response.to_string())
        }
        ("POST", "/api/accounts/oauth/revoke") => {
            s.revokes.push(params(body));
            (s.revoke_status, None, String::new())
        }
        _ => panic!("unexpected test request: {method} {}", url.path()),
    }
}

struct Flow {
    server: FakeOpenAi,
    dir: TempDir,
}
impl Flow {
    fn new() -> Self {
        Self { server: FakeOpenAi::new(), dir: TempDir::new() }
    }
    fn app(&self) -> ChatGpt {
        ChatGpt::with(self.server.issuer.clone(), self.dir.0.clone(), Vault::File(self.dir.0.join("tokens.json")))
    }
    fn tokens_path(&self) -> PathBuf {
        self.dir.0.join("tokens.json")
    }
    fn tokens(&self) -> Value {
        serde_json::from_slice(&fs::read(self.tokens_path()).unwrap()).unwrap()
    }
    fn sign_in(&self) -> Result<Status> {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut browser = None;
        let result = self.app().sign_in(false, &cancel, |url| {
            let url = url.to_owned();
            let cancel = cancel.clone();
            browser = Some(thread::spawn(move || {
                let http: ureq::Agent =
                    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(5))).build().into();
                let result = http.get(&url).call().and_then(|mut r| r.body_mut().read_to_string());
                if result.is_err() {
                    cancel.store(true, Ordering::Relaxed);
                }
                result
            }));
            Ok(())
        });
        let page = browser.unwrap().join().unwrap().unwrap();
        assert!(page.contains(if result.is_ok() { PAGE_DONE } else { PAGE_DENIED }));
        result
    }
}
fn signed_in(plan: bool) -> Status {
    Status::SignedIn { email: Some(EMAIL.into()), plan }
}

#[test]
fn chatgpt_access_token_fresh_expiring_and_forced_refresh() {
    for (expires_in, renew, refreshed) in [(3600, false, false), (60, false, true), (3600, true, true)] {
        let f = Flow::new();
        f.server.state.lock().unwrap().expires_in = expires_in;
        f.sign_in().unwrap();
        let before = fs::read(f.tokens_path()).unwrap();
        let token = f.app().access_token(renew).unwrap();
        assert_eq!(token, if refreshed { "test-access-2" } else { "test-access-1" });
        assert_eq!(f.tokens()["access_token"], token);
        let s = f.server.state.lock().unwrap();
        assert_eq!(s.token_requests.len(), if refreshed { 2 } else { 1 });
        if refreshed {
            assert_eq!(f.tokens()["refresh_token"], s.current_refresh);
            assert_eq!(
                f.tokens()["scopes"],
                json!(s.last_response["scope"].as_str().unwrap().split_whitespace().collect::<Vec<_>>())
            );
            assert!(f.tokens()["expires_at"].as_u64().unwrap() > now());
        } else {
            assert_eq!(fs::read(f.tokens_path()).unwrap(), before);
        }
    }
}

#[test]
fn chatgpt_access_token_refusal_clears_tokens_and_invalid_client_registration() {
    for code in oauth::UNUSABLE_REFRESH.into_iter().chain(["invalid_client"]) {
        let f = Flow::new();
        f.sign_in().unwrap();
        f.server.state.lock().unwrap().refresh_error = Some((400, json!({"error": code})));
        assert!(f.app().access_token(true).unwrap_err().to_string().starts_with("NOT_SIGNED_IN:"));
        assert!(!f.tokens_path().exists());
        let reg = Registration::load(&f.dir.0).unwrap();
        assert_eq!(reg.client_id.is_none(), code == "invalid_client");
        assert_eq!(reg.subject.is_none(), code == "invalid_client");
        assert_eq!(f.server.state.lock().unwrap().token_requests.len(), 2);
    }
}

#[test]
fn chatgpt_refresh_rotation_saves_the_whole_replacement() {
    let f = Flow::new();
    f.server.state.lock().unwrap().expires_in = 60;
    f.sign_in().unwrap();
    let original = f.tokens();
    for generation in 2..=3 {
        let before = now();
        assert_eq!(f.app().status(true).unwrap(), signed_in(true));
        let after = now();
        let tokens = f.tokens();
        let s = f.server.state.lock().unwrap();
        for field in ["access_token", "refresh_token", "id_token"] {
            assert_eq!(tokens[field], s.last_response[field]);
        }
        let expiry = tokens["expires_at"].as_u64().unwrap();
        assert!((before + 60 + generation..=after + 60 + generation).contains(&expiry));
        assert_ne!(tokens["expires_at"], original["expires_at"]);
        assert_eq!(
            tokens["scopes"],
            json!(s.last_response["scope"].as_str().unwrap().split_whitespace().collect::<Vec<_>>())
        );
        assert_ne!(tokens["scopes"], original["scopes"]);
        assert_eq!(s.token_requests.last().unwrap()["refresh_token"], format!("test-refresh-{}", generation - 1));
    }
    let s = f.server.state.lock().unwrap();
    assert_eq!(s.token_requests.len(), 3);
    assert_eq!(s.token_requests[1]["refresh_token"], "test-refresh-1");
    assert_eq!(s.token_requests[2]["refresh_token"], "test-refresh-2");
}

#[test]
fn chatgpt_refresh_503_preserves_sign_in_and_tokens() {
    let f = Flow::new();
    f.server.state.lock().unwrap().expires_in = 60;
    f.sign_in().unwrap();
    let before = fs::read(f.tokens_path()).unwrap();
    f.server.state.lock().unwrap().refresh_error = Some((503, json!({"error": "unavailable"})));
    assert_eq!(f.app().status(true).unwrap(), signed_in(true));
    assert_eq!(fs::read(f.tokens_path()).unwrap(), before);
    assert_eq!(f.server.state.lock().unwrap().token_requests.len(), 2);
}

#[test]
fn chatgpt_sign_out_revokes_and_clears_tokens_even_on_503() {
    for status in [200, 503] {
        let f = Flow::new();
        f.sign_in().unwrap();
        let tokens = f.tokens();
        f.server.state.lock().unwrap().revoke_status = status;
        assert_eq!(
            f.app().sign_out().unwrap(),
            signed_out(Some(EMAIL.into()), (status == 503).then_some(Notice::NotRevoked))
        );
        assert!(!f.tokens_path().exists());
        assert_eq!(f.app().status(true).unwrap(), signed_out(Some(EMAIL.into()), None));
        let s = f.server.state.lock().unwrap();
        assert_eq!(s.revokes.len(), if status == 200 { 1 } else { 3 });
        for revoke in &s.revokes {
            assert_eq!(
                revoke,
                &Params::from([
                    ("token".into(), tokens["refresh_token"].as_str().unwrap().into()),
                    ("token_type_hint".into(), "refresh_token".into()),
                    ("client_id".into(), CLIENT.into()),
                ])
            );
        }
    }
}

#[test]
fn chatgpt_cancel_during_the_exchange_stores_no_tokens_but_keeps_the_client() {
    let f = Flow::new();
    let cancel = Arc::new(AtomicBool::new(false));
    f.server.state.lock().unwrap().cancel_on_exchange = Some(cancel.clone());
    let mut browser = None;
    let error = f
        .app()
        .sign_in(false, &cancel, |url| {
            let url = url.to_owned();
            browser = Some(thread::spawn(move || ureq::get(&url).call().map(|_| ())));
            Ok(())
        })
        .unwrap_err();
    browser.unwrap().join().unwrap().unwrap();
    assert!(error.to_string().starts_with("CANCELLED"), "{error}");
    assert!(!f.tokens_path().exists());
    let reg: Value = serde_json::from_slice(&fs::read(f.dir.0.join("chatgpt.json")).unwrap()).unwrap();
    assert_eq!(reg["client_id"], CLIENT);
}

#[test]
fn chatgpt_listener_drops_a_stalled_connection() {
    let listener = Listener::bind().unwrap();
    let port = Url::parse(&listener.redirect_uri()).unwrap().port().unwrap();
    let stalled = thread::spawn(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        for _ in 0..30 {
            if stream.write_all(b"G").is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }
    });
    thread::sleep(Duration::from_millis(100));
    let browser = thread::spawn(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(b"GET /auth/callback?state=s HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut page = String::new();
        stream.read_to_string(&mut page).unwrap();
        page
    });
    let start = Instant::now();
    let request = listener.next(Instant::now() + Duration::from_secs(20), &AtomicBool::new(false)).unwrap();
    assert!(start.elapsed() < Duration::from_secs(3), "waited {:?}", start.elapsed());
    assert_eq!(request.query, "state=s");
    request.reply(200, PAGE_DONE);
    assert!(browser.join().unwrap().contains(PAGE_DONE));
    stalled.join().unwrap();
}
