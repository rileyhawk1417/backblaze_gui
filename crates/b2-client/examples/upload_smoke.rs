//! Slice-2 live gate: upload path end-to-end against the real bucket.
//!
//! What this proves (T007 slice 2 acceptance):
//! 1. `b2_get_upload_url` → per-call credentials decode.
//! 2. `b2_upload_file` on the THIRD host with upload-auth-token + header
//!    metadata; `X-Bz-File-Name` percent-encoded client-side. The file NAME
//!    deliberately contains a SPACE and a non-ASCII letter — if the name comes
//!    back correct in `b2_list_file_names`, B2 decoded our encoding.
//! 3. SHA1 echo: computed locally == upload response == `b2_get_file_info`.
//! 4. `FileInfo` NESTED retention/hold decode: `isClientAuthorizedToRead` is
//!    a required bool — a flat wire shape fails LOUDLY here (that is the
//!    arbiter run the M2 typed-echo fixtures couldn't provide).
//!
//! Prints no tokens, urls, file ids or bucket/account ids (redact law — the
//! example file is committed).

use b2_client::B2Session;
use b2_client::types::files::ListFilesParams;
use sha1::{Digest, Sha1};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key_id = std::env::var("B2_KEY_ID")?;
    let app_key = std::env::var("B2_APP_KEY")?;
    let bucket_id = std::env::var("B2_BUCKET_ID")?;

    let session = B2Session::authorize(&key_id, &app_key).await?;
    println!("authorized");

    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let file_name = format!("t007 slice2 smoke é {ms}.txt");
    let body = format!("slice-2 live gate payload, captured_at_ms={ms}\n").into_bytes();
    let sha1_hex = hex::encode(Sha1::digest(&body));

    let upload = session.get_upload_url(&bucket_id).await?;
    println!("upload url acquired");

    let info = session
        .upload_file(&upload, &file_name, "text/plain", body)
        .await?;
    println!(
        "uploaded: name={:?} size={} sha1-matches-local={}",
        info.file_name,
        info.content_length,
        info.content_sha1 == sha1_hex
    );
    println!(
        "fileRetention: authorized={} value={:?}",
        info.file_retention
            .as_ref()
            .expect("retention present")
            .is_client_authorized_to_read,
        info.file_retention.as_ref().unwrap().value
    );
    println!(
        "legalHold: authorized={} value={:?}",
        info.legal_hold
            .as_ref()
            .expect("hold present")
            .is_client_authorized_to_read,
        info.legal_hold.as_ref().unwrap().value
    );

    let refetched = session.get_file_info(&info.file_id).await?;
    println!(
        "get_file_info: name={:?} sha1-matches={} action={:?}",
        refetched.file_name,
        refetched.content_sha1 == sha1_hex,
        refetched.action
    );

    let params = ListFilesParams {
        prefix: Some("t007".to_string()),
        max_file_count: Some(10),
        ..Default::default()
    };
    let listing = session.list_file_names(&bucket_id, &params).await?;
    println!("list_file_names: {} hit(s)", listing.files.len());
    for f in &listing.files {
        println!("  - {:?}", f.file_name);
    }
    println!(
        "nextFileName cursor present: {}",
        listing.next_file_name.is_some()
    );

    Ok(())
}
