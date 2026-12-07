//! T028 timing fixture (live): the auto-hide / purge-lag observation arm.
//!
//! `arm` — pid-named scratch bucket, then TRY the trash rule with
//! `daysFromUploadingToHiding: 0` FIRST: whether B2 accepts 0 or rejects
//! with a minimum-of-1 error IS the live minimum capture. Fall back to
//! the design's hide@1d. Then upload a tiny probe under the rule's prefix.
//! The bucket + probe STAY (the observation needs days); the fixture
//! coordinates ride a receipt json under B2UI_T028_TIMING_DIR.
//!
//! `check` — READ-ONLY: list_file_versions under the fixture prefix and
//! print the stage + exact row shapes with UTC ages:
//!   fresh   [upload]              — not yet hidden
//!   hidden  [hide, upload]        — auto-hide flip captured (age ≥ 1 day)
//!   purged  []                    — lifecycle purge captured (lag = now − hide flip)
//! The purge truth is what the contract doc needs: `≈` timing, no guarantee.
//!
//! Env: B2_KEY_ID, B2_APP_KEY, B2UI_T028_TIMING_DIR (repo-local var/run).

use b2_client::B2Session;
use b2_client::types::buckets::LifecycleRule;
use b2_client::types::files::ListFilesParams;
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key_id = std::env::var("B2_KEY_ID")?;
    let app_key = std::env::var("B2_APP_KEY")?;
    let dir = PathBuf::from(std::env::var("B2UI_T028_TIMING_DIR")?);
    std::fs::create_dir_all(&dir)?;
    let receipt = dir.join("timing-fixture.json");
    let session = B2Session::authorize(&key_id, &app_key).await?;

    match std::env::args().nth(1).as_deref() {
        Some("arm") => {
            let scratch = format!("zz-t028-timing-{}", std::process::id());
            let created = session.create_bucket(&scratch, "allPrivate").await?;
            println!("timing bucket up: {}", created.bucket_name);

            // minimum capture: try hide@0 first — the wire verdict settles it
            let zero = LifecycleRule {
                file_name_prefix: "t028-timing/".to_owned(),
                days_from_uploading_to_hiding: 0,
                days_from_hiding_to_deleting: 1,
            };
            let (accepted, rule) = match session
                .update_bucket_lifecycle(&created.bucket_id, vec![zero.clone()])
                .await
            {
                Ok(_) => {
                    println!("WIRE MINIMUM: hide@0 accepted — immediate-hide semantics live");
                    (0, zero)
                }
                Err(e) => {
                    println!("WIRE MINIMUM: hide@0 rejected ({e}) — falling back to hide@1");
                    let one = LifecycleRule {
                        file_name_prefix: "t028-timing/".to_owned(),
                        days_from_uploading_to_hiding: 1,
                        days_from_hiding_to_deleting: 1,
                    };
                    session
                        .update_bucket_lifecycle(&created.bucket_id, vec![one.clone()])
                        .await?;
                    (1, one)
                }
            };
            let with_rule = session.get_bucket(&created.bucket_id).await?;
            let rules = with_rule.lifecycle_rules.clone().unwrap_or_default();
            assert_eq!(
                rules.as_slice(),
                std::slice::from_ref(&rule),
                "rule read-back"
            );

            // tiny probe under the rule's prefix — this object ages visibly
            let key = "t028-timing/lag-probe.bin";
            let data: Vec<u8> = (0..256).map(|i| 0x2D ^ (i as u8)).collect();
            let upload = session.get_upload_url(&created.bucket_id).await?;
            let up = session
                .upload_file(&upload, key, "application/x-t028-probe", data)
                .await?;
            println!("probe up: {} ({})", key, up.content_sha1);

            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs();
            let receipt_body = serde_json::json!({
                "bucket_id": created.bucket_id,
                "bucket_name": created.bucket_name,
                "key": key,
                "armed_at_utc": stamp,
                "hide_days_accepted": accepted,
                "purge_days": rule.days_from_hiding_to_deleting,
            });
            std::fs::write(&receipt, serde_json::to_string_pretty(&receipt_body)?)?;
            println!("armed: receipt at {}", receipt.display());
            println!(
                "TIMING-ARMED hide={}d purge={}d",
                accepted, rule.days_from_hiding_to_deleting
            );
        }
        Some("check") => {
            let body: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&receipt)?)?;
            let bucket_id = body["bucket_id"].as_str().expect("bucket_id").to_owned();
            let key = body["key"].as_str().expect("key").to_owned();
            let armed = body["armed_at_utc"].as_u64().expect("armed_at_utc");
            let versions = session
                .list_file_versions(
                    &bucket_id,
                    &ListFilesParams {
                        start_file_name: None,
                        start_file_id: None,
                        max_file_count: Some(10),
                        prefix: Some(key.clone()),
                    },
                )
                .await?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis() as u64;
            let stage = match versions.files.as_slice() {
                [] => "PURGED",
                [f] if f.action.as_deref() == Some("upload") => "FRESH",
                [hide_marker, upload_row]
                    if hide_marker.action.as_deref() == Some("hide")
                        && upload_row.action.as_deref() == Some("upload") =>
                {
                    "HIDDEN"
                }
                other => {
                    println!("UNEXPECTED shape: {:?}", other.len());
                    return Ok(());
                }
            };
            let shape: Vec<String> = versions
                .files
                .iter()
                .map(|f| {
                    format!("{}:{}h", f.action.clone().unwrap_or("?".into()), {
                        (now.saturating_sub(f.upload_timestamp)) / 3_600_000
                    })
                })
                .collect();
            let hours = (now / 1000 - armed) / 3600;
            println!("T028-TIMING stage={stage} armed_ago={hours}h rows={shape:?}");
            if stage == "PURGED" {
                println!("PURGE-LAG captured — this is the contract's ≈ confirmation");
            }
        }
        other => {
            eprintln!("usage: trash_timing_live <arm|check> (got {other:?})");
            std::process::exit(2);
        }
    }
    Ok(())
}
