//! Slice-5 error-flow suite: the session's control laws exercised against a
//! local hand-rolled HTTP mock — no live credentials, no network beyond
//! 127.0.0.1.
//!
//! What fixtures alone cannot prove lives here:
//! - **401 `expired_auth_token` → re-auth → byte-identical replay** (the
//!   replay-once law), and second-401 propagation.
//! - **429/503 bounded retries honoring `Retry-After`** (and the cap).
//! - **Third-host law for uploads**: a 401 on the *upload* token is NOT the
//!   session-expired path — no re-auth fires; the caller re-acquires the
//!   upload URL (T010 policy space).
//! - Upload success decoded through the real HTTP stack using the RAW
//!   `upload_file_success.json` captured body as the mock's answer.
//! - The download `x-bz-file-name` QUERY-flavor decode law, pinned against the
//!   RAW header capture `download_headers_plus_encoding_success.json`.
//!
//! The mock is std-only: one listener thread, one thread per connection,
//! `Connection: close` so reqwest re-opens every request. Recorded bodies make
//! the identical-replay law checkable byte for byte. The listener thread lives
//! until the test process ends (harmless; `cargo test` reaps it).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};

use crate::error::B2Error;
use crate::files::content_sha1_hex;
use crate::session::B2Session;
use crate::types::auth::AuthAccount;
use crate::types::download::DownloadedFile;

/// Locked RAW captures the mock answers with (repo-path so tests survive /tmp).
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../harness/fixtures");

/// RAW-capture `fileRetention` wrapper source: the batch-4
/// `start_large_file_success` capture. Why a helper needs it: the six M2
/// fixtures are TYPED ECHOES — `upload_file_success` carries the old harness's
/// flat {mode, retainUntilTimestamp} shape, which the required-bool law (loud
/// fail) correctly rejects; the RAW wire form carries
/// {isClientAuthorizedToRead, value}. In-memory patch only; fixtures stay locked.
fn fixture_response_with_wire_retention(fixture: &str) -> String {
    let mut value = fixture_value(fixture);
    let start = fixture_value("start_large_file_success");
    value["response"]["fileRetention"] = start["response"]["fileRetention"].clone();
    value["response"].to_string()
}

fn fixture_value(fixture: &str) -> serde_json::Value {
    let raw = std::fs::read_to_string(format!("{FIXTURES}/{fixture}.json"))
        .expect("locked fixture exists");
    serde_json::from_str(&raw).expect("fixture is JSON")
}

/// One mock-received request: wire truth, headers lowercased so tests can
/// assert the third-host header contract.
#[derive(Clone)]
struct Recorded {
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Recorded {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    /// `http://`-prefixed origin as the client saw it (from the Host header).
    fn origin(&self) -> String {
        format!("http://{}", self.header("host").expect("client sends Host"))
    }
}

/// The mock's canned answer.
struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: String,
}

impl Reply {
    fn json(status: u16, body: String) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body,
        }
    }
    fn with_retry_after(mut self, secs: u64) -> Self {
        self.headers.push(("Retry-After", secs.to_string()));
        self
    }
}

struct MockServer {
    base_url: String,
    log: Arc<Mutex<Vec<Recorded>>>,
}

/// The test's canned-response rule: sees the full request log (including the
/// just-recorded request) and answers.
type Responder = Arc<dyn Fn(&[Recorded]) -> Reply + Send + Sync>;

impl MockServer {
    fn start(responder: impl Fn(&[Recorded]) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let port = listener.local_addr().expect("mock addr").port();
        let log: Arc<Mutex<Vec<Recorded>>> = Arc::default();
        let responder: Responder = Arc::new(responder);
        let thread_log = Arc::clone(&log);
        std::thread::Builder::new()
            .name("mock-b2".into())
            .spawn(move || serve(listener, thread_log, responder))
            .expect("spawn mock thread");
        Self {
            base_url: format!("http://127.0.0.1:{port}"),
            log,
        }
    }

    fn count(&self, path_suffix: &str) -> usize {
        self.log
            .lock()
            .expect("mock log lock")
            .iter()
            .filter(|r| r.path.ends_with(path_suffix))
            .count()
    }

    fn requests_with(&self, path_suffix: &str) -> Vec<Recorded> {
        self.log
            .lock()
            .expect("mock log lock")
            .iter()
            .filter(|r| r.path.ends_with(path_suffix))
            .cloned()
            .collect()
    }
}

fn serve(listener: TcpListener, log: Arc<Mutex<Vec<Recorded>>>, responder: Responder) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { return };
        let log = Arc::clone(&log);
        let responder = Arc::clone(&responder);
        std::thread::spawn(move || handle_conn(stream, log, responder));
    }
}

fn handle_conn(stream: TcpStream, log: Arc<Mutex<Vec<Recorded>>>, responder: Responder) {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("set mock read timeout");
    let mut reader = BufReader::new(stream.try_clone().expect("clone mock socket"));

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let Some(path) = request_line.split_whitespace().nth(1).map(String::from) else {
        return;
    };

    let mut headers: Vec<(String, String)> = Vec::new();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim();
            headers.push((name.trim().to_ascii_lowercase(), value.to_string()));
            if name.eq_ignore_ascii_case("content-length") {
                content_length = value.parse().unwrap_or(0);
            }
        }
    }

    let mut body = vec![0u8; content_length];
    reader
        .read_exact(&mut body)
        .expect("mock reads declared body");

    let recorded = Recorded {
        path: path.clone(),
        headers,
        body,
    };
    log.lock().expect("mock log lock").push(recorded);

    // Responder sees the log INCLUDING the just-recorded request, so handlers
    // decide by attempt count.
    let reply = {
        let guard = log.lock().expect("mock log lock");
        responder(&guard)
    };

    let (status, header_block, body_out) = (reply.status, reply.headers, reply.body);
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "OK",
    };
    let mut out = stream;
    let mut response = format!("HTTP/1.1 {status} {reason}\r\n");
    for (name, value) in &header_block {
        response.push_str(name);
        response.push_str(": ");
        response.push_str(value);
        response.push_str("\r\n");
    }
    response.push_str(&format!(
        "Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body_out.len()
    ));
    out.write_all(response.as_bytes())
        .expect("mock writes head");
    out.write_all(body_out.as_bytes())
        .expect("mock writes body");
    out.flush().expect("mock flush");
}

// ---------------------------------------------------------------------------
// Per-test plumbing
// ---------------------------------------------------------------------------

/// Fixture-locked list_keys body (mirrors the shape test in `session.rs`).
fn list_keys_ok() -> String {
    r#"{"keys":[{"accountId":"acc-mock","bucketIds":null,"applicationKeyId":"4:acc-mock:key1","capabilities":["listBuckets","listFiles"],"expirationTimestamp":null,"keyName":"master-key","namePrefix":null}],"nextApplicationKeyId":null}"#.into()
}

fn expired_body() -> String {
    r#"{"status":401,"code":"expired_auth_token","message":"auth token expired"}"#.into()
}

fn too_many_body() -> String {
    r#"{"status":429,"code":"too_many_requests","message":"rate limit"}"#.into()
}

/// Authorize answer whose `apiUrl` points back at the mock itself (Host
/// header), so a re-authed session keeps hitting 127.0.0.1.
fn authorize_reply(cur: &Recorded) -> Reply {
    Reply::json(200, mock_auth_json(&cur.origin()))
}

fn mock_auth_json(base_url: &str) -> String {
    format!(
        r#"{{"accountId":"acc-mock","authorizationToken":"mock-session-token","applicationKeyExpirationTimestamp":null,"apiInfo":{{"storageApi":{{"apiUrl":"{base_url}","downloadUrl":"{base_url}/dl","s3ApiUrl":"{base_url}/s3","absoluteMinimumPartSize":5000000,"recommendedPartSize":100000000,"allowed":{{"capabilities":["listKeys"],"buckets":[],"namePrefix":null}}}}}}}}"#
    )
}

fn mock_auth(base_url: &str) -> AuthAccount {
    serde_json::from_str(&mock_auth_json(base_url)).expect("mock auth shape decodes")
}

/// Session that re-auths at the mock (realm override) and calls storage at the
/// mock (mock auth body).
fn session_for(base_url: &str) -> B2Session {
    B2Session::from_auth("mock-key-id", "mock-app-key", mock_auth(base_url))
        .with_realm(base_url.to_string())
}

fn err_b2(err: &B2Error) -> (&u16, &str, &str, Option<u64>) {
    match err {
        B2Error::B2 {
            status,
            code,
            message,
            retry_after,
        } => (status, code, message, *retry_after),
        other => panic!("expected B2Error::B2, got: {other}"),
    }
}

// ---------------------------------------------------------------------------
// Control-law tests
// ---------------------------------------------------------------------------

/// 401 `expired_auth_token` → re-auth → the IDENTICAL request replays once and
/// succeeds. Asserted at the wire: one authorize, two list_keys attempts, both
/// bodies byte-identical.
#[tokio::test]
async fn expired_token_reauths_and_replays_identical_body() {
    let server = MockServer::start(|log| {
        let cur = log.last().expect("log has current request");
        if cur.path.ends_with("b2_authorize_account") {
            return authorize_reply(cur);
        }
        let attempts = log
            .iter()
            .filter(|r| r.path.ends_with("b2_list_keys"))
            .count();
        match attempts {
            1 => Reply::json(401, expired_body()),
            _ => Reply::json(200, list_keys_ok()),
        }
    });

    let session = session_for(&server.base_url);
    let res = session.list_keys(None).await.expect("replay succeeds");
    assert_eq!(res.keys[0].key_name, "master-key");

    assert_eq!(server.count("b2_authorize_account"), 1);
    let attempts = server.requests_with("b2_list_keys");
    assert_eq!(attempts.len(), 2);
    assert_eq!(
        attempts[0].body, attempts[1].body,
        "the replay must be byte-identical — replay-identical law"
    );
}

/// Second 401 propagates: one re-auth, two attempts, then the error surfaces
/// with the wire code intact.
#[tokio::test]
async fn second_401_propagates_after_one_reauth() {
    let server = MockServer::start(|log| {
        let cur = log.last().expect("log has current request");
        if cur.path.ends_with("b2_authorize_account") {
            return authorize_reply(cur);
        }
        Reply::json(401, expired_body())
    });

    let session = session_for(&server.base_url);
    let err = session
        .list_keys(None)
        .await
        .expect_err("both attempts 401");
    let (status, code, _message, retry_after) = err_b2(&err);
    assert_eq!(*status, 401);
    assert_eq!(code, "expired_auth_token");
    assert_eq!(retry_after, None, "401s carry no Retry-After");

    assert_eq!(server.count("b2_authorize_account"), 1, "replay-once law");
    assert_eq!(server.requests_with("b2_list_keys").len(), 2);
}

/// 429 with `Retry-After: 1` is honored: the retry waits at least that long
/// and then succeeds.
#[tokio::test]
async fn rate_limit_honors_retry_after() {
    let server = MockServer::start(|log| {
        let cur = log.last().expect("log has current request");
        let attempts = log
            .iter()
            .filter(|r| r.path.ends_with("b2_list_keys"))
            .count();
        match attempts {
            1 => Reply::json(429, too_many_body()).with_retry_after(1),
            _ => {
                let _ = cur;
                Reply::json(200, list_keys_ok())
            }
        }
    });

    let session = session_for(&server.base_url);
    let t0 = Instant::now();
    let res = session.list_keys(None).await.expect("retry succeeds");
    assert_eq!(res.keys[0].key_name, "master-key");
    let elapsed = t0.elapsed();
    assert!(
        elapsed >= Duration::from_millis(950),
        "Retry-After: 1 must be honored (waited {elapsed:?})"
    );
    assert_eq!(server.requests_with("b2_list_keys").len(), 2);
    assert_eq!(server.count("b2_authorize_account"), 0, "429 is not 401");
}

/// Bounded retries: a persistent 429 gives exactly MAX_RATE_RETRIES (=3)
/// retries (4 attempts total), sleeps 1+1+1s at minimum, then surfaces the
/// error.
#[tokio::test]
async fn rate_limit_retry_cap_surfaces_error() {
    let server = MockServer::start(|_| Reply::json(429, too_many_body()).with_retry_after(1));

    let session = session_for(&server.base_url);
    let t0 = Instant::now();
    let err = session.list_keys(None).await.expect_err("cap reached");
    let (status, _code, _message, retry_after) = err_b2(&err);
    assert_eq!(*status, 429);
    assert_eq!(retry_after, Some(1), "parsed Retry-After rides the error");
    let elapsed = t0.elapsed();
    assert!(
        elapsed >= Duration::from_millis(2900),
        "three honored Retry-After: 1 sleeps = {elapsed:?}"
    );
    assert_eq!(server.requests_with("b2_list_keys").len(), 4);
    assert_eq!(server.count("b2_authorize_account"), 0);
}

/// Third-host law: a 401 on the UPLOAD token is not the session-expired path.
/// No re-auth fires; the client surfaces the failure and the caller's answer
/// is re-acquiring the upload URL (T010 policy).
#[tokio::test]
async fn upload_token_401_does_not_reauth() {
    let server = MockServer::start(|log| {
        let cur = log.last().expect("log has current request");
        match cur.path.as_str() {
            "/mock-upload-target" => Reply::json(401, expired_body()),
            _ => Reply::json(
                200,
                format!(
                    r#"{{"bucketId":"bucket-mock","uploadUrl":"{}/mock-upload-target","authorizationToken":"mock-upload-token"}}"#,
                    cur.origin()
                ),
            ),
        }
    });

    let session = session_for(&server.base_url);
    let up = session
        .get_upload_url("bucket-mock")
        .await
        .expect("upload url mock");
    let err = session
        .upload_file(&up, "t007-slice5.txt", "text/plain", b"abc123".to_vec())
        .await
        .expect_err("upload token 401 is fatal, not refreshable");
    let (status, code, _message, retry_after) = err_b2(&err);
    assert_eq!(*status, 401);
    assert_eq!(code, "expired_auth_token");
    assert_eq!(retry_after, None);

    // THE LAW: no authorize round-trip fired for an upload-token failure.
    assert_eq!(server.count("b2_authorize_account"), 0);
    assert_eq!(server.count("b2_get_upload_url"), 1);
    assert_eq!(server.requests_with("/mock-upload-target").len(), 1);
}

/// Upload success through the real HTTP stack, answered with the RAW captured
/// `upload_file_success.json` body — proves the third-host header contract and
/// the decode over the wire (not just offline shape tests).
#[tokio::test]
async fn upload_success_through_mock_matches_raw_capture() {
    let server = MockServer::start(|log| {
        let cur = log.last().expect("log has current request");
        match cur.path.as_str() {
            "/mock-upload-target" => Reply::json(
                200,
                fixture_response_with_wire_retention("upload_file_success"),
            ),
            _ => Reply::json(
                200,
                format!(
                    r#"{{"bucketId":"bucket-mock","uploadUrl":"{}/mock-upload-target","authorizationToken":"mock-upload-token"}}"#,
                    cur.origin()
                ),
            ),
        }
    });

    let session = session_for(&server.base_url);
    let up = session.get_upload_url("bucket-mock").await.expect("url");
    let payload = b"slice-5 mock payload".to_vec();
    let info = session
        .upload_file(
            &up,
            "Cargo.toml",
            "application/octet-stream",
            payload.clone(),
        )
        .await
        .expect("RAW captured body decodes as FileInfo");

    // Values verbatim from the RAW capture (identifiers redacted at capture
    // time; sha1/sizes/timestamps kept by custody law).
    assert_eq!(info.file_name, "Cargo.toml");
    assert_eq!(
        info.content_sha1,
        "2c8ec14df9ad2203b31cac06b187fe5a66c7bae9"
    );
    assert_eq!(info.content_length, 313);
    assert_eq!(info.upload_timestamp, 1_796_161_032_377);
    assert!(info.action.as_deref() == Some("upload"));

    // Third-host header contract actually sent.
    let req = &server.requests_with("/mock-upload-target")[0];
    assert_eq!(
        req.header("x-bz-content-sha1"),
        Some(content_sha1_hex(&payload).as_str())
    );
    assert_eq!(req.header("authorization"), Some("mock-upload-token"));
    assert!(
        req.header("x-bz-file-name").is_some(),
        "the encoded name header must ride every upload"
    );
}

/// Tier-B leg finding (2026-12-08): a ZERO-BYTE upload came back
/// `411 length_required` — B2 demands Content-Length on every upload, and
/// reqwest derives it from a non-empty body but OMITS it for an empty one.
/// The client must send `Content-Length: 0` explicitly.
#[tokio::test]
async fn upload_empty_body_sends_explicit_content_length_zero() {
    let server = MockServer::start(|log| {
        let cur = log.last().expect("log has current request");
        match cur.path.as_str() {
            "/mock-upload-target" => Reply::json(
                200,
                fixture_response_with_wire_retention("upload_file_success"),
            ),
            _ => Reply::json(
                200,
                format!(
                    r#"{{"bucketId":"bucket-mock","uploadUrl":"{}/mock-upload-target","authorizationToken":"mock-upload-token"}}"#,
                    cur.origin()
                ),
            ),
        }
    });

    let session = session_for(&server.base_url);
    let up = session.get_upload_url("bucket-mock").await.expect("url");
    session
        .upload_file(
            &up,
            "empty-marker.bin",
            "application/octet-stream",
            Vec::new(),
        )
        .await
        .expect("zero-byte upload posts clean");

    let req = &server.requests_with("/mock-upload-target")[0];
    assert_eq!(
        req.header("content-length"),
        Some("0"),
        "an empty upload rides an EXPLICIT Content-Length: 0 — B2 411s without it"
    );
}

// ---------------------------------------------------------------------------
// Download decode laws against the RAW header capture
// ---------------------------------------------------------------------------

fn header_map_from_fixture() -> (String, String) {
    let raw = std::fs::read_to_string(format!(
        "{FIXTURES}/download_headers_plus_encoding_success.json"
    ))
    .expect("locked RAW header fixture exists");
    let v: serde_json::Value = serde_json::from_str(&raw).expect("fixture is JSON");
    let pick = |prefix: &str| {
        v["headers"]
            .as_array()
            .expect("capture carries a headers array")
            .iter()
            .find_map(|l| l.as_str()?.strip_prefix(prefix).map(String::from))
            .unwrap_or_else(|| panic!("capture carries {prefix}"))
    };
    (pick("x-bz-file-name: "), pick("x-bz-content-sha1: "))
}

/// Pinned against the RAW capture: `x-bz-file-name` uses the URL-QUERY flavor
/// (`+` = space, `%C3%A9` = é) and the crate's decode is lossless. The sha1
/// rides through verbatim (custody law).
#[test]
fn download_query_flavor_decode_laws_from_raw_capture() {
    let (name_hdr, sha1_hdr) = header_map_from_fixture();
    let mut map = HeaderMap::new();
    map.insert(
        HeaderName::from_static("x-bz-file-name"),
        HeaderValue::from_str(&name_hdr).expect("captured name is ASCII-encoded"),
    );
    map.insert(
        HeaderName::from_static("x-bz-content-sha1"),
        HeaderValue::from_str(&sha1_hdr).expect("captured sha1 is hex"),
    );
    map.insert(
        HeaderName::from_static("x-bz-file-id"),
        HeaderValue::from_str("4_mockfileid").expect("synthetic file id"),
    );
    let dl = DownloadedFile::build(&map, Vec::new()).expect("required headers present");

    assert_eq!(
        dl.file_name, "t007 slice3 copy é 1796202321164.txt",
        "`+`→space and %C3%A9→é — the lossless QUERY-flavor decode"
    );
    assert_eq!(dl.content_sha1, "6127245ad9cac033fa373acf56aa38da544f50e6");
}

/// The same law's flip side, live-probed in slice 3 (see the fixture's note):
/// a LITERAL `+` cannot ride as `+`; it arrives `%2B` and must survive the
/// `+`→`%20` mapping.
#[test]
fn download_literal_plus_survives_decode() {
    let mut map = HeaderMap::new();
    map.insert(
        HeaderName::from_static("x-bz-file-name"),
        HeaderValue::from_static("a%2Bb+c.txt"),
    );
    map.insert(
        HeaderName::from_static("x-bz-content-sha1"),
        HeaderValue::from_static("da39a3ee5e6b4b0d3255bfef95601890afd80709"),
    );
    map.insert(
        HeaderName::from_static("x-bz-file-id"),
        HeaderValue::from_static("4_mockfileid"),
    );
    let dl = DownloadedFile::build(&map, Vec::new()).expect("required headers present");
    assert_eq!(dl.file_name, "a+b c.txt");
}

// ---------------------------------------------------------------------------
// T008 slice 1: large-file paging + part-URL re-acquire laws
// ---------------------------------------------------------------------------

/// `list_parts_all` walks `nextPartNumber` pages into one ASCENDING list —
/// the shape `finish_large_file` needs regardless of the wire's page order.
/// Second page's request carries `startPartNumber` verbatim (doc law).
#[tokio::test]
async fn list_parts_all_pages_and_sorts_ascending() {
    // list_parts_success.json is a RAW page-1 capture via its envelope:
    // parts 1+2 (newest first: 2 then 1), nextPartNumber null. Page 2: patch
    // in memory — nextPartNumber 3 on page one, page two carries part 3 and
    // ends. (Envelope in, response objects out; patching stays in memory.)
    let resp = fixture_value("list_parts_success")["response"].clone();
    let page1 = {
        let mut v = resp.clone();
        v.as_object_mut()
            .unwrap()
            .insert("nextPartNumber".into(), serde_json::Value::Number(3.into()));
        v.to_string()
    };
    let page2 = {
        let mut v = resp;
        v["parts"]
            .as_array_mut()
            .unwrap()
            .retain(|p| p["partNumber"].as_u64() == Some(2));
        // part 2 keeps its shape but takes part 3's slot for the second page.
        v["parts"][0] = {
            let mut p3 = v["parts"][0].clone();
            p3["partNumber"] = serde_json::Value::Number(3.into());
            p3["contentSha1"] = serde_json::Value::String("c".repeat(40));
            p3
        };
        v.to_string()
    };

    let server = MockServer::start(move |log| {
        let cur = log.last().expect("log has current request");
        match cur.path.rsplit('/').next().unwrap_or("") {
            "b2_list_parts" => {
                let page2_seen = log.iter().any(|r| {
                    std::str::from_utf8(&r.body)
                        .unwrap_or("")
                        .contains("startPartNumber")
                });
                if page2_seen {
                    Reply::json(200, page2.clone())
                } else {
                    Reply::json(200, page1.clone())
                }
            }
            _ => authorize_reply(cur),
        }
    });

    let session = session_for(&server.base_url);
    let all = session
        .list_parts_all("file-mock")
        .await
        .expect("both pages collected");
    let numbers: Vec<u32> = all.iter().map(|p| p.part_number).collect();
    assert_eq!(
        numbers,
        vec![1, 2, 3],
        "ascending across pages, wire order irrelevant"
    );

    let page2 = &server.requests_with("/b2_list_parts")[1];
    let body: serde_json::Value =
        serde_json::from_slice(&page2.body).expect("request body is json");
    assert_eq!(
        body["startPartNumber"], 3,
        "nextPartNumber feeds startPartNumber verbatim"
    );
    assert_eq!(body["fileId"], "file-mock");
}

/// Part-URL 401 is fatal per-call (third-host law) — and the caller's answer
/// is RE-ACQUIRING the part URL, then continuing. Pinned as the policy the
/// T010 engine will follow: two distinct part-url acquisitions, both request
/// bodies identical, exactly one authorize.
#[tokio::test]
async fn part_url_reacquire_after_failure_then_continue() {
    let server = MockServer::start(|log| {
        let cur = log.last().expect("log has current request");
        match cur.path.rsplit('/').next().unwrap_or("") {
            // Absolute part-upload URLs have no /b2api/v4 prefix; session
            // POSTs do — matching on the last segment covers both.
            "mock-part-target" => {
                // First part upload (part 1) fails with an upload-token 401;
                // the retry (same bytes, same part number, fresh URL) gets the
                // RAW captured part-1 receipt answer.
                let uploads = log.iter().filter(|r| r.path == "/mock-part-target").count();
                if uploads == 1 {
                    Reply::json(401, expired_body())
                } else {
                    Reply::json(
                        200,
                        fixture_response_with_wire_retention("upload_part_success"),
                    )
                }
            }
            "b2_get_upload_part_url" => Reply::json(
                200,
                format!(
                    r#"{{"fileId":"(redacted)","uploadUrl":"{}/mock-part-target","authorizationToken":"mock-part-token"}}"#,
                    cur.origin()
                ),
            ),
            _ => authorize_reply(cur),
        }
    });

    let session = session_for(&server.base_url);
    let creds = session
        .get_upload_part_url("file-mock")
        .await
        .expect("part url acquire #1");

    let bytes = vec![0u8; 100]; // tiny synthetic part; the mock doesn't care
    let err = session
        .upload_part(&creds.upload_url, &creds.authorization_token, 1, &bytes)
        .await
        .expect_err("upload-token 401 is fatal per-call");
    assert!(matches!(err, B2Error::B2 { status: 401, .. }));

    // THE POLICY: re-acquire, then continue.
    let creds2 = session
        .get_upload_part_url("file-mock")
        .await
        .expect("part url acquire #2");
    let receipt = session
        .upload_part(&creds2.upload_url, &creds2.authorization_token, 1, &bytes)
        .await
        .expect("same part against the fresh URL succeeds");

    // RAW upload_part_success.json receipt decodes (values verbatim —
    // fixture captured the 5,000,000-byte part 1; the retry's tiny synthetic
    // part is answered with the same captured shape by design).
    assert_eq!(receipt.part_number, 1);
    assert_eq!(receipt.content_length, 5_000_000);
    assert_eq!(
        receipt.content_sha1,
        "33cd638ed1299b90830f51dfa7821da5e4cd21cd"
    );

    // Both acquisitions had identical request bodies (same fileId).
    let acquires = server.requests_with("/b2_get_upload_part_url");
    assert_eq!(acquires.len(), 2);
    assert_eq!(
        acquires[0].body, acquires[1].body,
        "re-acquire replays the identical request"
    );
    // Exactly one authorize (session-level), two part-URLs, two part posts.
    assert_eq!(
        server.count("b2_authorize_account"),
        0,
        "session token never expired"
    );
}

// ---------------------------------------------------------------------------
// T011 slice 2: b2_list_unfinished_large_files — pagination walk + contract
// laws (the reconcile sweep's wire input).
// ---------------------------------------------------------------------------

/// The reconcile walk: both pagination keys feed the next page verbatim, and
/// the walk ends when BOTH are null. Live v4 carries both keys (fixture law);
/// the walk tolerates either arriving alone without inventing the other.
#[tokio::test]
async fn list_unfinished_files_all_walks_both_pagination_keys() {
    let resp = fixture_value("list_unfinished_large_files_success")["response"].clone();
    // Page 2 = the raw capture re-used as a second, named page; page 1 is the
    // raw capture with both continuation keys patched in (in memory only).
    let page1 = {
        let mut v = resp.clone();
        v.as_object_mut().unwrap().insert(
            "nextFileId".into(),
            serde_json::Value::String("4_zpage-one-end".into()),
        );
        v.as_object_mut().unwrap().insert(
            "nextFileName".into(),
            serde_json::Value::String("zz-last.txt".into()),
        );
        v.to_string()
    };
    let page2 = resp.to_string();

    let server = MockServer::start(move |log| {
        let cur = log.last().expect("log has current request");
        match cur.path.rsplit('/').next().unwrap_or("") {
            "b2_list_unfinished_large_files" => {
                let page2_seen = log.iter().any(|r| {
                    std::str::from_utf8(&r.body)
                        .unwrap_or("")
                        .contains("startFileId")
                });
                if page2_seen {
                    Reply::json(200, page2.clone())
                } else {
                    Reply::json(200, page1.clone())
                }
            }
            _ => authorize_reply(cur),
        }
    });

    let session = session_for(&server.base_url);
    let all = session
        .list_unfinished_files_all("bucket-mock")
        .await
        .expect("both pages collected");
    assert_eq!(all.len(), 2, "one file per mock page");
    assert_eq!(all[0].file_name, "t007 slice4 probe2 1796205866595.bin");

    // Page-1 request shape (contract law): no namePrefix default, no
    // continuation keys — bucketId only.
    let page1_req = &server.requests_with("/b2_list_unfinished_large_files")[0].body;
    let body: serde_json::Value = serde_json::from_slice(page1_req).expect("json body");
    assert_eq!(body["bucketId"], "bucket-mock");
    assert!(
        body.get("startFileId").is_none(),
        "first page never continues"
    );
    assert!(body.get("namePrefix").is_none(), "no namePrefix by default");

    // Page-2 request: BOTH keys verbatim.
    let page2_req = &server.requests_with("/b2_list_unfinished_large_files")[1].body;
    let body: serde_json::Value = serde_json::from_slice(page2_req).expect("json body");
    assert_eq!(body["startFileId"], "4_zpage-one-end");
    assert_eq!(body["startFileName"], "zz-last.txt");
}

/// The RAW capture decodes through the typed response — pinning that both
/// continuation keys exist on the live shape (the old harness type dropped
/// `nextFileName` silently; the typed law is both, Option).
#[test]
fn list_unfinished_fixture_decodes_both_pagination_keys() {
    let raw = fixture_value("list_unfinished_large_files_success")["response"].to_string();
    let page: crate::types::large_file::ListUnfinishedLargeFilesResponse =
        serde_json::from_str(&raw).expect("RAW shape decodes");
    assert_eq!(page.files.len(), 1);
    assert_eq!(page.next_file_id, None, "last page: both keys null");
    assert_eq!(page.next_file_name, None, "last page: both keys null");
    assert_eq!(page.files[0].action.as_deref(), Some("start"));
    assert_eq!(page.files[0].content_length, 0);
    assert_eq!(page.files[0].upload_timestamp, 1_796_205_882_791);
}
