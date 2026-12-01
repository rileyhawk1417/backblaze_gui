use harness::session::B2Session;
use harness::types::errors::HarnessError;
use serde_json::{json, Value};
use sha1::Digest;
use sha1::Sha1;
use std::env;
use std::time::{SystemTime, UNIX_EPOCH};

/// Capture-time redaction law: credentials and identifiers never pass a fixture
/// verbatim (crates/harness/fixtures/README.md). Extend this list when a new
/// bearer or identifier field appears in a response.
const REDACT_KEYS: [&str; 7] = [
    "accountId",
    "bucketId",
    "fileId",
    "authorizationToken",
    "uploadAuthToken",
    "uploadUrl",
    "downloadUrl",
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
    let client = B2Session::authorize(&b2_key_id, &b2_app_key).await?;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis() as u64;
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
            upload_file_result.content_sha1,
            get_file_info.content_sha1,
            download_file.content_sha1
        );
    } else {
        println!("Files dont match!");

        println!(
            "Upload sha1: {}\n Cloud Sha1: {}\n Downloaded Sha1: {}\n",
            upload_file_result.content_sha1,
            get_file_info.content_sha1,
            download_file.content_sha1
        );
    }

    Ok(())
}
