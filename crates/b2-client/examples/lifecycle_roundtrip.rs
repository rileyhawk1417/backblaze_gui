//! T028 slice 1 live fixture: the lifecycle-rule round-trip on a scratch
//! bucket, against real B2 — set the trash rule, read it back verbatim,
//! clear it, read back the cleared shape, delete the bucket. Captured
//! ONCE (capture-once fixtures law); the run prints only the scratch
//! bucket name it composes itself and OK/shape lines — no tokens, ids,
//! or account data (redact law; this file is committed).
//!
//! Env: B2_KEY_ID, B2_APP_KEY (+ B2_BUCKET_ID accepted but unused — the
//! fixture makes its own bucket and names it after this pid).

use b2_client::B2Session;
use b2_client::types::buckets::LifecycleRule;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key_id = std::env::var("B2_KEY_ID")?;
    let app_key = std::env::var("B2_APP_KEY")?;

    let session = B2Session::authorize(&key_id, &app_key).await?;
    println!("authorized");

    // 1. scratch bucket (never pre-existing: name carries the pid)
    let scratch = format!("zz-t028-rule-{}", std::process::id());
    let created = session.create_bucket(&scratch, "allPrivate").await?;
    println!("scratch bucket up: {}", created.bucket_name);

    // 2. set the T028 trash rule (hide ~1d after arrival, purge N later)
    // and read it back verbatim through b2_get_bucket.
    let rule = LifecycleRule::trash(7);
    session
        .update_bucket_lifecycle(&created.bucket_id, vec![rule.clone()])
        .await?;
    let with_rule = session.get_bucket(&created.bucket_id).await?;
    let rules = with_rule.lifecycle_rules.clone().unwrap_or_default();
    println!("SET+READ: {} rule(s)", rules.len());
    for r in &rules {
        println!(
            "rule: prefix={:?} hide@{}d purge@{}d",
            r.file_name_prefix, r.days_from_uploading_to_hiding, r.days_from_hiding_to_deleting
        );
    }
    assert_eq!(
        rules.as_slice(),
        std::slice::from_ref(&rule),
        "rule read-back verbatim"
    );

    // 3. clear (empty vec = present-and-empty on the wire) + read back.
    session
        .update_bucket_lifecycle(&created.bucket_id, vec![])
        .await?;
    let cleared = session.get_bucket(&created.bucket_id).await?;
    let n = cleared
        .lifecycle_rules
        .as_ref()
        .map(|r| r.len())
        .unwrap_or(0);
    println!("CLEAR+READ: leftover_rules={n}");
    assert_eq!(n, 0, "cleared rules read back as none/empty");

    // 4. the fixture never lingers.
    session.delete_bucket(&created.bucket_id).await?;
    println!("scratch bucket deleted — ROUND-TRIP COMPLETE");
    Ok(())
}
