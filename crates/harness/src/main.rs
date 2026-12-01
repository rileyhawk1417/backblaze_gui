use harness::session::B2Session;
use harness::types::errors::HarnessError;
use harness::types::*;
use harness::utils::*;
use reqwest::Client;
use reqwest::header::AUTHORIZATION;
use sha1::Digest;
use sha1::Sha1;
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

//TODO: Check if the token has already been issued if so use the cached entry, if not well ask for a new one
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let b2_key_id = env::var("B2_KEY_ID")?;
    let b2_app_key = env::var("B2_APP_KEY")?;
    let client = B2Session::authorize(&b2_key_id, &b2_app_key).await?;
    let file_read = tokio::fs::read(std::path::Path::new("Cargo.toml"))
        .await
        .map_err(|e| HarnessError::Io {
            path: "Cargo.toml".to_string(),
            source: e,
        })?;
    let file_hash = hex::encode(Sha1::digest(&file_read));
    let upload_token = client.b2_get_upload_url("".to_string()).await?;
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
    let get_file_info = client.b2_get_file_info(&upload_file_result.file_id).await?;
    println!(
        "File Info:\n{}",
        serde_json::to_string_pretty(&get_file_info).unwrap()
    );
    let download_file = client
        .b2_download_file_by_id(&get_file_info.file_id)
        .await?;
    println!(
        "Downloaded File Info:\n{}",
        serde_json::to_string_pretty(&download_file).unwrap()
    );
    if file_hash == upload_file_result.content_sha1
        && file_hash == get_file_info.content_sha1
        && file_hash == download_file.content_sha1
    {
        println!("Hashes Match");

        println!(
            "Upload sha1: {}\n Cloud Sha1: {}\n Downloaded Sha1: {}\n",
            upload_file_result.content_sha1.clone(),
            get_file_info.content_sha1.clone(),
            download_file.content_sha1.clone()
        );
    } else {
        println!("Files dont match!");

        println!(
            "Upload sha1: {}\n Cloud Sha1: {}\n Downloaded Sha1: {}\n",
            upload_file_result.content_sha1.clone(),
            get_file_info.content_sha1.clone(),
            download_file.content_sha1.clone()
        );
    }

    //client.await.unwrap().
    //client.b2_upload_file(upload_auth_token, upload_url, file_path)

    println!("Body:\n{}", "");
    Ok(())
}
