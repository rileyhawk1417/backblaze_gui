//! T028 restore-trust leg (live, capture-once): does `b2_copy_file` accept a
//! HIDDEN source version by fileId and land a VISIBLE upload version on the
//! target key — the exact wire shape the restore verb needs when a trash copy
//! has auto-hidden (day 1 → day N window)? If yes, restore needs NO un-hide;
//! the copy alone resurrects the key on top of any hide marker.
//!
//! Capture: upload pattern → hide it → list versions (upload + hide marker
//! rows) → copy the HIDDEN upload's fileId back onto the SAME key (restore
//! over its own marker) → assert: copy receipt is an `upload` action with the
//! exact pattern sha; versions listing shows the new visible version ON TOP
//! with the marker preserved beneath; `list_file_names` sees the key (visible).
//! Prints only OK/shape lines (redact law; this file is committed).
//!
//! Env: B2_KEY_ID, B2_APP_KEY. Makes its own pid-named scratch bucket.

use b2_client::B2Session;
use b2_client::types::files::ListFilesParams;

const KEY: &str = "t028-live/restore-probe.bin";
const PATTERN: u8 = 0xB7;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key_id = std::env::var("B2_KEY_ID")?;
    let app_key = std::env::var("B2_APP_KEY")?;
    let session = B2Session::authorize(&key_id, &app_key).await?;
    println!("authorized");

    // 1. scratch bucket (pid-named, never pre-existing)
    let scratch = format!("zz-t028-restore-{}", std::process::id());
    let created = session.create_bucket(&scratch, "allPrivate").await?;
    println!("scratch bucket up: {}", created.bucket_name);

    // 2. upload the probe (1 MiB pattern) and its sha
    let data: Vec<u8> = (0..1024 * 1024).map(|i| PATTERN ^ (i as u8)).collect();
    let upload = session.get_upload_url(&created.bucket_id).await?;
    let uploaded = session
        .upload_file(&upload, KEY, "application/x-t028-probe", data.clone())
        .await?;
    println!(
        "probe up: action={:?} len={} sha={}",
        uploaded.action, uploaded.content_length, uploaded.content_sha1
    );

    // 3. hide it — post-1-day trash copy behaves EXACTLY so (hidden version)
    let marker = session.hide_file(&created.bucket_id, KEY).await?;
    println!(
        "hide marker: action={:?} file_id={}",
        marker.action, marker.file_id
    );
    let versions = session
        .list_file_versions(
            &created.bucket_id,
            &ListFilesParams {
                start_file_name: None,
                start_file_id: None,
                max_file_count: Some(10),
                prefix: Some(KEY.to_string()),
            },
        )
        .await?;
    let actions: Vec<String> = versions
        .files
        .iter()
        .map(|f| f.action.clone().unwrap_or_else(|| "?".into()))
        .collect();
    println!("versions after hide: {actions:?}");
    assert_eq!(
        actions,
        vec!["hide", "upload"],
        "marker rides on top (T017 law)"
    );
    let hidden_upload_id = versions.files[1].file_id.clone();

    // 4. THE TRUST QUESTION: b2_copy_file FROM the hidden version's fileId,
    // restored onto the SAME key (restore semantics: trash copy → original).
    let copy = session.copy_file(&hidden_upload_id, KEY).await?;
    println!(
        "copy-of-hidden receipt: action={:?} len={} sha={}",
        copy.action, copy.content_length, copy.content_sha1
    );
    let pattern_sha = sha1_hex(&data);
    assert_eq!(
        copy.action.as_deref(),
        Some("upload"),
        "copy = fresh upload version"
    );
    assert_eq!(
        copy.content_sha1, pattern_sha,
        "content byte-exact through hidden source"
    );

    // 5. versions listing: new VISIBLE version ON TOP, marker+original beneath
    let after = session
        .list_file_versions(
            &created.bucket_id,
            &ListFilesParams {
                start_file_name: None,
                start_file_id: None,
                max_file_count: Some(10),
                prefix: Some(KEY.to_string()),
            },
        )
        .await?;
    let actions: Vec<String> = after
        .files
        .iter()
        .map(|f| f.action.clone().unwrap_or_else(|| "?".into()))
        .collect();
    println!("versions after copy: {actions:?}");
    assert_eq!(
        actions,
        vec!["upload", "hide", "upload"],
        "copy lands on top of the marker"
    );
    let top = &after.files[0];
    assert_eq!(
        top.content_sha1, pattern_sha,
        "top version holds the pattern"
    );

    // 6. visibility truth: the KEY is visible again (no un-hide needed)
    let names = session
        .list_file_names(
            &created.bucket_id,
            &ListFilesParams {
                start_file_name: None,
                start_file_id: None,
                max_file_count: Some(10),
                prefix: Some(KEY.to_string()),
            },
        )
        .await?;
    assert_eq!(
        names.files.len(),
        1,
        "key visible again after copy-of-hidden"
    );
    assert_eq!(names.files[0].content_sha1, pattern_sha);
    println!("DIR-TRUST: key visible again — restore needs NO un-hide");

    // 7. the fixture never lingers: every version + the bucket
    for f in &after.files {
        session
            .delete_file_version(&f.file_id, &f.file_name)
            .await?;
    }
    session.delete_bucket(&created.bucket_id).await?;
    println!("scratch swept — RESTORE-TRUST CAPTURED");
    Ok(())
}

fn sha1_hex(data: &[u8]) -> String {
    use sha1::Digest;
    sha1::Sha1::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
