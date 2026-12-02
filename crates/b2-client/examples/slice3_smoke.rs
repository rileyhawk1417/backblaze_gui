//! Slice-3 live gate: delete / hide / copy / download-authorization /
//! download-by-id + the full scratch-bucket CRUD cycle, against real B2.
//!
//! Order matters — this gate leaves ZERO B2 objects behind:
//! 1. deletes the slice-2 leftover smoke file (its live `delete_file_version`
//!    gate, promised since T007 slice 2);
//! 2. uploads A → copy_file A→B → get_download_authorization →
//!    download_file_by_id B (SHA1 + name round-trip both checked — the name
//!    still carries a space and a non-ASCII letter);
//! 3. hide_file A → deletes the hide-marker version, the A upload version,
//!    and B — three `delete_file_version` calls;
//! 4. scratch bucket: create (allPrivate) → same-type update → delete →
//!    count check via list_buckets. The allPublic flip is account-tier-
//!    blocked (see the comment at that step). Nothing else in the account
//!    is touched and no other bucket names are printed.
//!
//! Prints no tokens, urls, file ids or bucket/account ids; the only bucket
//! name it prints is the scratch bucket whose name THIS example composes
//! (redact law — the example file is committed).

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

    // ---- 1. clean up the slice-2 leftover through delete_file_version ----
    let params = ListFilesParams {
        prefix: Some("t007".to_string()),
        max_file_count: Some(20),
        ..Default::default()
    };
    let leftovers = session.list_file_names(&bucket_id, &params).await?;
    for f in &leftovers.files {
        let del = session
            .delete_file_version(&f.file_id, &f.file_name)
            .await?;
        println!("deleted leftover: {:?}", del.file_name);
    }

    // ---- 2. upload A, copy to B, authorize downloads, download B ----
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let name_a = format!("t007 slice3 smoke é {ms}.txt");
    let name_b = format!("t007 slice3 copy é {ms}.txt");
    let body = format!("slice-3 live gate payload, captured_at_ms={ms}\n").into_bytes();
    let body_sha1 = hex::encode(Sha1::digest(&body));

    let upload = session.get_upload_url(&bucket_id).await?;
    let a = session
        .upload_file(&upload, &name_a, "text/plain", body.clone())
        .await?;
    println!(
        "uploaded A: name={:?} size={}",
        a.file_name, a.content_length
    );

    let b = session.copy_file(&a.file_id, &name_b).await?;
    println!("copy A→B: action={:?} name={:?}", b.action, b.file_name);

    let dl_auth = session
        .get_download_authorization(&bucket_id, "t007", 3600)
        .await?;
    println!(
        "download authorization: prefix={:?} valid=3600s (no expirationTimestamp on wire)",
        dl_auth.file_name_prefix
    );

    let downloaded = session.download_file_by_id(&b.file_id).await?;
    println!(
        "download B: name-round-trip={} sha1-matches={} bytes={}",
        downloaded.file_name == name_b,
        downloaded.content_sha1 == body_sha1,
        downloaded.bytes.len()
    );

    // ---- 3. hide A, then delete all three versions ----
    let marker = session.hide_file(&bucket_id, &name_a).await?;
    println!(
        "hide A: action={:?} (receipt has no retention/legalHold/sse — live fact)",
        marker.action
    );

    let d_marker = session
        .delete_file_version(&marker.file_id, &name_a)
        .await?;
    let d_a = session.delete_file_version(&a.file_id, &name_a).await?;
    let d_b = session.delete_file_version(&b.file_id, &name_b).await?;
    println!(
        "deleted versions: marker={:?} original={:?} copy={:?}",
        d_marker.file_name, d_a.file_name, d_b.file_name
    );

    let after = session.list_file_names(&bucket_id, &params).await?;
    println!("prefix list after cleanup: {} file(s)", after.files.len());

    // ---- 4. scratch bucket cycle (create → update → delete) ----
    // The allPublic flip is deliberately NOT attempted: the live run
    // discovered this account tier rejects public buckets (401
    // no_payment_history). Same-type updates are the live-passing form; a
    // family user on this tier literally cannot create a public bucket —
    // a product-relevant safety note.
    let scratch = format!("t007-scratch-{ms}");
    let created = session.create_bucket(&scratch, "allPrivate").await?;
    println!("scratch bucket created: type={}", created.bucket_type);

    let updated = session
        .update_bucket(&created.bucket_id, "allPrivate")
        .await?;
    println!(
        "update_bucket: type={:?} revision {} → {} (same-type update ok)",
        updated.bucket_type, created.revision, updated.revision
    );

    let list_before = session.list_buckets(None).await?;
    let deleted = session.delete_bucket(&created.bucket_id).await?;
    let list_after = session.list_buckets(None).await?;
    println!(
        "bucket cycle: list-count {} → deleted {:?} → list-count {}",
        list_before.buckets.len(),
        deleted.bucket_name,
        list_after.buckets.len()
    );
    println!("scratch bucket gone: {}", deleted.bucket_name == scratch);

    Ok(())
}
