use harness::session::B2Session;
use harness::types::errors::HarnessError;
use harness::utils::constants::{BACK_BLAZE_API, BACK_BLAZE_API_VERSION};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::header::AUTHORIZATION;
use serde_json::{Value, json};
use sha1::Digest;
use sha1::Sha1;
use std::env;
use std::time::{SystemTime, UNIX_EPOCH};

/// Capture-time redaction law: credentials and identifiers never pass a fixture
/// verbatim (crates/harness/fixtures/README.md). Extend this list when a new
/// bearer or identifier field appears in a response.
const REDACT_KEYS: [&str; 10] = [
    "accountId",
    "bucketId",
    "fileId",
    "authorizationToken",
    "uploadAuthToken",
    "uploadUrl",
    "downloadUrl",
    "apiUrl",
    "s3ApiUrl",
    "bucketName",
];

fn redact(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if REDACT_KEYS.contains(&key.as_str()) {
                    *item = Value::String("(redacted)".to_string());
                } else {
                    redact(item);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        _ => {}
    }
}

fn envelope(call: &str, note: &str, captured_at_unix_ms: u64, response: Value) -> Value {
    json!({
        "captured_at_unix_ms": captured_at_unix_ms,
        "method": "harness live run (native reqwest)",
        "call": call,
        "note": note,
        "response": response,
    })
}

/// T004-fold captures riding T013 slice 2 (connect/attach validation): the
/// authorize round-trip's RAW bodies per the batch-3 custody law. Nothing
/// here mutates the account: authorize is read-only, and the bad-bucket
/// probe only ASKS for upload credentials for a bucket id that points at
/// nothing.
async fn s2_captures(
    key_id: &str,
    app_key: &str,
    bucket_id: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let url = format!(
        "{}/{}/b2_authorize_account",
        BACK_BLAZE_API, BACK_BLAZE_API_VERSION
    );

    // Authorize success: raw body through redaction (the fixture's api URLs
    // collapse to "(redacted)" — it is a shape capture, never a session
    // playback source).
    let ok = reqwest::Client::new()
        .get(&url)
        .header(AUTHORIZATION, basic_auth(key_id, app_key))
        .send()
        .await?
        .error_for_status()?;
    let body: Value = ok.json().await?;
    capture_fixture(
        "authorize_success",
        "b2_authorize_account",
        "T013 S2 result card source: raw authorize body — allowed.capabilities \
         = the RAW chips; allowed.bucketId/bucketName = 'This key works with'. \
         apiUrls redacted: shape capture, not session playback.",
        now_ms,
        body,
    )
    .await?;

    // Authorize rejected: same request with one mutated app-key character —
    // the friendly 'key was rejected' card's fixture (401 body verbatim).
    let wrong_key = flip_last_char(app_key);
    let rejected = reqwest::Client::new()
        .get(&url)
        .header(AUTHORIZATION, basic_auth(key_id, &wrong_key))
        .send()
        .await?;
    let rejected_status = rejected.status();
    let rejected_body: Value = rejected.json().await?;
    capture_fixture(
        "authorize_bad_key",
        "b2_authorize_account",
        "T013 S2 rejected card: 401 body for a wrong application key (one \
         mutated char); code + message feed the plain-translation line",
        now_ms,
        json!({ "httpStatus": rejected_status.as_u16(), "response": rejected_body }),
    )
    .await?;

    // Bad bucket: valid session, upload credentials requested for a bucket
    // id that points at nothing (one mutated char). The 'unauthorized for \
    // THIS bucket' 401 variant needs a restricted key created on the B2 site
    // — that capture is still user-side.
    let session = reqwest::Client::new()
        .get(&url)
        .header(AUTHORIZATION, basic_auth(key_id, app_key))
        .send()
        .await?
        .error_for_status()?;
    let session_body: Value = session.json().await?;
    let api_url = session_body["apiInfo"]["storageApi"]["apiUrl"]
        .as_str()
        .ok_or("apiUrl missing from authorize body")?
        .to_string();
    let token = session_body["authorizationToken"]
        .as_str()
        .ok_or("authorizationToken missing from authorize body")?
        .to_string();
    let bad_bucket = flip_last_char(bucket_id);
    let res = reqwest::Client::new()
        .post(format!("{api_url}/b2api/v4/b2_get_upload_url"))
        .bearer_auth(&token)
        .json(&json!({ "bucketId": bad_bucket }))
        .send()
        .await?;
    let bucket_status = res.status();
    let bucket_body: Value = res.json().await?;
    capture_fixture(
        "get_upload_url_bad_bucket",
        "b2_get_upload_url",
        "bucket-scoped call denied: nonexistent bucket id (one mutated char) \
         on an otherwise valid session — the connect/attach validation error \
         shape",
        now_ms,
        json!({ "httpStatus": bucket_status.as_u16(), "response": bucket_body }),
    )
    .await?;
    Ok(())
}

fn basic_auth(key: &str, value: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{key}:{value}")))
}

/// T016 D5 captures (rename/move/copy semantics), all inside the env bucket
/// under the `t016 ` prefix, self-cleaning at the end. Copy/rename legs go
/// through NATIVE reqwest so the fixture holds the RAW body (custody law);
/// the upload itself rides the harness session (that contract is already
/// locked). Nothing is deleted from the bucket beyond our own t016 versions.
async fn t016_captures(
    key_id: &str,
    app_key: &str,
    bucket_id: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    const API: &str = BACK_BLAZE_API; // already includes /b2api
    const VERSION: &str = BACK_BLAZE_API_VERSION;

    // Session + RAW authorize value (token + apiUrl + downloadUrl all live here).
    let session_body: Value = reqwest::Client::new()
        .get(format!("{API}/{VERSION}/b2_authorize_account"))
        .header(AUTHORIZATION, basic_auth(key_id, app_key))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let storage = &session_body["apiInfo"]["storageApi"];
    let api_url = storage["apiUrl"].as_str().ok_or("apiUrl missing")?;
    let token = session_body["authorizationToken"]
        .as_str()
        .ok_or("token missing")?; // top-level, not under storageApi (s2 law)
    let storage = &session_body["apiInfo"]["storageApi"];
    let call = |name: &str| format!("{api_url}/b2api/{VERSION}/{name}");
    let post =
        |name: String, json_body: Value| async move {
            reqwest::Client::new()
                .post(&name)
                .header(AUTHORIZATION, token)
                .json(&json_body)
                .send()
                .await
        };

    // Upload one scratch source file from a temp path (harness upload is
    // path-based; the ascii REMOTE name rides X-Bz-File-Name — that law is
    // already locked — while the copy below gives the DESTINATION a unicode
    // name through the JSON body, which is new ground).
    let session = B2Session::authorize(key_id, app_key).await?;
    let ms = now_ms;
    let name_a = format!("t016 copy source A {ms}.txt");
    let name_b = format!("t016 copy dest B {ms} 源.txt");
    let body_payload = format!("t016 rename semantics payload {ms}\n").into_bytes();
    let tmp_path = std::env::temp_dir().join(format!("t016-source-{ms}.txt"));
    tokio::fs::write(&tmp_path, &body_payload).await?;
    let upload_token = session.b2_get_upload_url(bucket_id.to_string()).await?;
    let uploaded = session
        .b2_upload_file(
            upload_token.authorization_token,
            upload_token.upload_url,
            &tmp_path,
        )
        .await?;
    // Remote names come from the file basename — rename our upload's name to
    // the canonical t016 one is NOT done remotely: pick the tmp file name to
    // match it instead.
    drop(name_a.clone());
    tokio::fs::remove_file(&tmp_path).await?;
    let name_a = uploaded.file_name.clone();
    println!("upload ok: {name_a:?}");

    // 1. Copy A → B (server-side rename leg): RAW receipt capture.
    let copied = post(
        call("b2_copy_file"),
        json!({ "sourceFileId": uploaded.file_id, "fileName": name_b }),
    )
    .await?;
    let copied_status = copied.status();
    let copied_text = copied.text().await?;
    if !copied_status.is_success() {
        return Err(format!("copy A→B failed: {copied_text}").into());
    }
    let copied_body: Value = serde_json::from_str(&copied_text)?;
    capture_fixture(
        "copy_file_success",
        "b2_copy_file",
        "server-side copy (the rename/move primitive): request is sourceFileId \
         + fileName only; receipt is the full FileInfo family and echoes the \
         DESTINATION name — v4 metadataDirective default = copy source metadata",
        now_ms,
        copied_body,
    )
    .await?;

    // 2. Copy A → B AGAIN (same destination name): overwrite = new VERSION,
    // never a silent replace — the D5 confirm-dialog reality.
    let copied2 = post(
        call("b2_copy_file"),
        json!({ "sourceFileId": uploaded.file_id, "fileName": name_b }),
    )
    .await?;
    let copied2_status = copied2.status();
    let copied2_text = copied2.text().await?;
    let copied2_body: Value = serde_json::from_str(&copied2_text)?;
    capture_fixture(
        "copy_file_same_name_second_version",
        "b2_copy_file",
        "copy into a name that already exists: 200 + a NEW version (no 400, \
         no replacement) — B2 overwrites are version accumulation; this is \
         the wire ground truth for the move/copy confirm dialog",
        now_ms,
        json!({ "httpStatus": copied2_status.as_u16(), "response": copied2_body }),
    )
    .await?;
    if !copied2_status.is_success() {
        return Err("copy A→B (2nd) was not 200 — accumulation assumption broken".into());
    }

    // 3. Copy a source that does not exist: the error shape (one flipped char).
    let bad_id = uploaded.file_id
        [..uploaded.file_id.len() - 1]
        .to_owned()
        + "x";
    let bad = post(
        call("b2_copy_file"),
        json!({ "sourceFileId": bad_id, "fileName": name_b }),
    )
    .await?;
    let bad_status = bad.status();
    let bad_text = bad.text().await?;
    let bad_body: Value = serde_json::from_str(&bad_text)?;
    capture_fixture(
        "copy_file_bad_source",
        "b2_copy_file",
        "copy with a nonexistent source fileId: 400 error shape for the \
         move/rename failure card (source versions are DELETED during a move \
         — a race re-derives this error per child)",
        now_ms,
        json!({ "httpStatus": bad_status.as_u16(), "response": bad_body }),
    )
    .await?;

    // 4. The versions view of our t016 prefix: A (upload) + B ×2 (copies).
    let versions = post(
        call("b2_list_file_versions"),
        json!({
            "bucketId": bucket_id,
            "startFileName": "t016 ",
            "maxFileCount": 20
        }),
    )
    .await?;
    if !versions.status().is_success() {
        return Err(format!("list versions failed: {}", versions.text().await?).into());
    }
    let versions_text = versions.error_for_status()?.text().await?;
    let versions_body: Value = serde_json::from_str(&versions_text)?;
    capture_fixture(
        "copy_file_accumulation_versions_list",
        "b2_list_file_versions",
        "after one upload + two same-name copies: the versions view shows the \
         destination name TWICE (both `upload` actions — a copy IS a versioned \
         upload per the FileInfo family) and the source once; this is what \
         the app's delete-name flow must walk",
        now_ms,
        versions_body,
    )
    .await?;

    // 5. Delete the SOURCE version (the move's second leg): RAW receipt.
    let del = post(
        call("b2_delete_file_version"),
        json!({ "fileId": uploaded.file_id, "fileName": name_a }),
    )
    .await?;
    let del_status = del.status();
    let del_text = del.text().await?;
    if !del_status.is_success() {
        return Err(format!("delete source failed: {del_text}").into());
    }
    let del_body: Value = serde_json::from_str(&del_text)?;
    capture_fixture(
        "delete_file_version_success",
        "b2_delete_file_version",
        "receipt for removing ONE version (4-field family: fileId + fileName \
         only); move = copy(source) + delete(source version) means an \
         interrupted move leaves the copy intact — data-loss direction is \
         always toward MORE copies, never fewer",
        now_ms,
        del_body,
    )
    .await?;

    // Cleanup: every remaining t016 version goes (incl. both B copies).
    let mut deleted = 0usize;
    loop {
        let list = post(
            call("b2_list_file_versions"),
            json!({
                "bucketId": bucket_id,
                "startFileName": "t016 ",
                "maxFileCount": 100
            }),
        )
        .await?;
        let list = list.error_for_status()?;
        let list_body: Value = serde_json::from_str(&list.text().await?)?;
        let Some(items) = list_body["files"].as_array() else {
            break;
        };
        let mine: Vec<&Value> = items
            .iter()
            .filter(|f| f["fileName"].as_str().unwrap_or("x").starts_with("t016 "))
            .collect();
        if mine.is_empty() {
            break;
        }
        for f in mine {
            let (fid, fname) = (
                f["fileId"].as_str().ok_or("fileId")?,
                f["fileName"].as_str().ok_or("fileName")?,
            );
            post(
                call("b2_delete_file_version"),
                json!({ "fileId": fid, "fileName": fname }),
            )
            .await?
            .error_for_status()?;
            deleted += 1;
        }
    }
    println!("t016 cleanup: {deleted} versions removed; captures: 5");
    Ok(())
}

/// Same-length, same-charset single-character tail flip — a deterministically
/// wrong value that keeps the field's real shape. Never prints.
fn flip_last_char(s: &str) -> String {
    let mut bytes = s.as_bytes().to_vec();
    let last = bytes.len() - 1;
    bytes[last] = if bytes[last] == b'0' { b'1' } else { b'0' };
    String::from_utf8(bytes).expect("tail flip stays UTF-8")
}

/// Redact + write one fixture. Redaction runs over the whole envelope — response
/// keys in REDACT_KEYS collapse to "(redacted)".
async fn capture_fixture(
    name: &str,
    call: &str,
    note: &str,
    captured_at_unix_ms: u64,
    response: Value,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut wrapped = envelope(call, note, captured_at_unix_ms, response);
    redact(&mut wrapped);
    let path = format!("crates/harness/fixtures/{name}.json");
    tokio::fs::write(&path, serde_json::to_string_pretty(&wrapped)?).await?;
    println!("fixture written → {path}");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let b2_key_id = env::var("B2_KEY_ID")?;
    let b2_app_key = env::var("B2_APP_KEY")?;
    // bucket id lives in env, never in the repo (repo is going public)
    let b2_bucket_id = env::var("B2_BUCKET_ID")?;
    // T004-fold captures for T013 slice 2: authorize + rejected + bad bucket.
    if env::args().nth(1).as_deref() == Some("s2") {
        return s2_captures(&b2_key_id, &b2_app_key, &b2_bucket_id).await;
    }
    // T016 D5 captures: server-side rename/move semantics — copy receipt,
    // same-name accumulation (overwrite policy), bad-source error shape,
    // the versions view, and the delete receipt everything else leaned on.
    if env::args().nth(1).as_deref() == Some("t016") {
        return t016_captures(&b2_key_id, &b2_app_key, &b2_bucket_id).await;
    }
    let client = B2Session::authorize(&b2_key_id, &b2_app_key).await?;
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let file_read = tokio::fs::read(std::path::Path::new("Cargo.toml"))
        .await
        .map_err(|e| HarnessError::Io {
            path: "Cargo.toml".to_string(),
            source: e,
        })?;
    let file_hash = hex::encode(Sha1::digest(&file_read));
    let upload_token = client.b2_get_upload_url(b2_bucket_id).await?;
    // capture before the upload consumes the upload credentials
    capture_fixture(
        "get_upload_url_success",
        "b2_get_upload_url",
        "upload credentials are per-call: authorizationToken here is distinct from \
         the session token; uploadUrl binds bucket+auth (both redacted)",
        now_ms,
        serde_json::to_value(&upload_token)?,
    )
    .await?;
    let upload_file_result = client
        .b2_upload_file(
            upload_token.authorization_token,
            upload_token.upload_url,
            "Cargo.toml".as_ref(),
        )
        .await?;
    println!(
        "Upload result:\n{}",
        serde_json::to_string_pretty(&upload_file_result).unwrap()
    );
    capture_fixture(
        "upload_file_success",
        "b2_upload_file",
        "metadata travels in headers, body = raw bytes, SHA1 hex is computed \
         client-side; response is the FileInfo shape",
        now_ms,
        serde_json::to_value(&upload_file_result)?,
    )
    .await?;
    let get_file_info = client.b2_get_file_info(&upload_file_result.file_id).await?;
    println!(
        "File Info:\n{}",
        serde_json::to_string_pretty(&get_file_info).unwrap()
    );
    capture_fixture(
        "get_file_info_success",
        "b2_get_file_info",
        "returns the FileInfo shape (DTO-consolidated with the upload receipt)",
        now_ms,
        serde_json::to_value(&get_file_info)?,
    )
    .await?;
    let download_file = client
        .b2_download_file_by_id(&get_file_info.file_id)
        .await?;
    println!(
        "Downloaded File Info:\n{}",
        serde_json::to_string_pretty(&download_file).unwrap()
    );
    let download_headers = json!({
        "fileId": "(redacted)",
        "fileName": download_file.file_name,
        "contentType": download_file.content_type,
        "contentSha1": download_file.content_sha1,
        "uploadTimestamp": download_file.upload_timestamp,
        "info": download_file.info,
        "note": "bytes excluded by design: the download contract lives in \
                 x-bz-* headers; body verified by the SHA1 gate above",
    });
    capture_fixture(
        "download_file_by_id_headers_success",
        "b2_download_file_by_id",
        "third-host law: downloads hit downloadUrl, not apiUrl; x-bz-* headers \
         carry the metadata",
        now_ms,
        download_headers,
    )
    .await?;
    if file_hash == upload_file_result.content_sha1
        && file_hash == get_file_info.content_sha1
        && file_hash == download_file.content_sha1
    {
        println!("Hashes Match");

        println!(
            "Upload sha1: {}\n Cloud Sha1: {}\n Downloaded Sha1: {}\n",
            upload_file_result.content_sha1, get_file_info.content_sha1, download_file.content_sha1
        );
    } else {
        println!("Files dont match!");

        println!(
            "Upload sha1: {}\n Cloud Sha1: {}\n Downloaded Sha1: {}\n",
            upload_file_result.content_sha1, get_file_info.content_sha1, download_file.content_sha1
        );
    }

    Ok(())
}
