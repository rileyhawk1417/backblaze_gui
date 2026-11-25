use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::Client;
use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use std::env;
//TODO: useful to figure out when being given a key
//const capabilities: Vec<String> = [
//    "listBuckets",
//    "readBucketLogging",
//    "deleteFiles",
//    "readFiles",
//    "readFileLegalHolds",
//    "listKeys",
//    "writeBucketLogging",
//    "writeBucketNotifications",
//    "readFileRetentions",
//    "shareFiles",
//    "readBucketNotifications",
//    "deleteKeys",
//    "listFiles",
//    "writeBucketLifecycleRules",
//    "writeKeys",
//    "deleteBuckets",
//    "readBuckets",
//    "bypassGovernance",
//    "writeFileLegalHolds",
//    "readBucketEncryption",
//    "writeBucketRetentions",
//    "writeFileRetentions",
//    "writeBuckets",
//    "writeBucketEncryption",
//    "writeFiles",
//    "readBucketReplications",
//    "writeBucketReplications",
//    "readBucketLifecycleRules",
//    "readBucketRetentions",
//];

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct AllowedPermissions {
    buckets: Option<Vec<String>>,
    capabilities: Vec<String>,
    name_prefix: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct StorageApi {
    absolute_minimum_part_size: u32,
    allowed: AllowedPermissions,
    api_url: String,
    download_url: String,
    recommended_part_size: u32,
    s3_api_url: String,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct ApiInfo {
    storage_api: StorageApi,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct AuthAccount {
    account_id: String,
    api_info: ApiInfo,
    application_key_expiration_timestamp: Option<u32>,
    authorization_token: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let b2_key_id = env::var("B2_KEY_ID")?;
    let b2_app_key = env::var("B2_APP_KEY")?;
    let url = "https://api.backblazeb2.com/b2api/v4/b2_authorize_account";
    let client = Client::new();
    let auth_format = format!("{}:{}", b2_key_id, b2_app_key);
    let encoded_key = STANDARD.encode(auth_format);
    let auth_header = format!("Basic {}", encoded_key);
    let res = client
        .get(url)
        .header(AUTHORIZATION, auth_header)
        .send()
        .await?;
    let response_json: AuthAccount = res.error_for_status()?.json().await?;

    println!("Body:\n{:?}", response_json);
    Ok(())
}
