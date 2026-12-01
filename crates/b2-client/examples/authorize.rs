//! Slice-1 live smoke (T007): authorize against the realm, print storage-api
//! facts, then `b2_list_keys` — the first `post_json` round-trip proving the
//! next-hop plumbing (api_url + bearer token). Harness equivalent:
//!
//! ```text
//! source crates/harness/env_loader.sh && cargo run -p b2-client --example authorize
//! ```
//!
//! Prints no tokens — secrets never reach stdout (fixture redaction law, and
//! this file gets committed).

use b2_client::B2Session;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key_id = std::env::var("B2_KEY_ID")?;
    let app_key = std::env::var("B2_APP_KEY")?;

    let session = B2Session::authorize(&key_id, &app_key).await?;

    let api = session.storage_api().await;
    println!("auth ok — account {}", session.account_id().await);
    println!("api_url:      {}", api.api_url);
    println!("download_url: {}", api.download_url);
    println!("s3_api_url:   {}", api.s3_api_url);
    println!("recommended part size:      {}", api.recommended_part_size);
    println!(
        "absolute minimum part size: {}",
        api.absolute_minimum_part_size
    );
    println!(
        "capabilities: {} (master key)",
        api.allowed.capabilities.len()
    );

    let keys = session.list_keys(None).await?;
    println!("b2_list_keys ok — {} key(s)", keys.keys.len());
    for key in &keys.keys {
        println!(
            "  - {:?}: {} capabilities{}",
            key.key_name,
            key.capabilities.len(),
            if key.expiration_timestamp.is_some() {
                " (expiring)"
            } else {
                ""
            }
        );
    }
    if keys.next_application_key_id.is_some() {
        println!("  pagination cursor present (not followed in slice 1)");
    }
    Ok(())
}
