use crate::methods::auth::auth_account::auth_account;
use crate::types::files::{
    CancelLargeFileResponse, CopyFileResponse, CopyPartResponse, GetUploadUrlResponse,
    UploadFileResponse,
};
use crate::utils::constants::BACK_BLAZE_API;
use reqwest::Client;
use reqwest::header::AUTHORIZATION;
use sha1::{Digest, Sha1};
use std::{
    fs::{File, read},
    io::{self, Read},
    path::Path,
};

//TODO: Check if the token has already been issued if so use the cached entry, if not well ask for a new one
pub async fn b2_cancel_large_file(
    file_id: String,
) -> Result<CancelLargeFileResponse, Box<dyn std::error::Error>> {
    let client = Client::new();
    let auth_token = auth_account().await.unwrap();
    let url = format!("{}/b2_cancel_large_file", BACK_BLAZE_API);
    let res = client
        .post(url)
        .json(&serde_json::json!({
            "fileId": file_id
        }))
        .header(AUTHORIZATION, auth_token.authorization_token)
        .send()
        .await?;
    let response_json: CancelLargeFileResponse = res.error_for_status()?.json().await?;

    Ok(response_json)
}

pub async fn b2_copy_file(
    source_file_id: String,
    file_name: String,
    //NOTE: This is for when you want to partially copy the file
    //file_size_range: u32
) -> Result<CopyFileResponse, Box<dyn std::error::Error>> {
    let client = Client::new();
    let auth_token = auth_account().await.unwrap();
    let res = client
        .post(format!(
            "{}/b2api/v4/b2_copy_file",
            auth_token.api_info.storage_api.api_url
        ))
        .json(&serde_json::json!({
            "sourceFileId": source_file_id,
            "fileName": file_name,
            //NOTE: This is for when you want to partially copy the file
            //"range": format!("bytes=1000-2000")
        }))
        .header(AUTHORIZATION, auth_token.authorization_token)
        .send()
        .await?;
    let response_json: CopyFileResponse = res.error_for_status()?.json().await?;

    Ok(response_json)
}

pub async fn b2_copy_part(
    source_file_id: String,
    large_file_id: String,
    part_number: u32,
    //NOTE: This is for when you want to partially copy the file
    //file_size_range: u32
) -> Result<CopyPartResponse, Box<dyn std::error::Error>> {
    let client = Client::new();
    let auth_token = auth_account().await.unwrap();
    let res = client
        .post(format!(
            "{}/b2api/v4/b2_copy_part",
            auth_token.api_info.storage_api.api_url
        ))
        .header(AUTHORIZATION, auth_token.authorization_token)
        .json(&serde_json::json!({
            "sourceFileId": source_file_id,
            "largeFileId": large_file_id,
            "partNumber": part_number,
            //NOTE: This is for when you want to partially copy the file
            //"range": format!("bytes=1000-2000")
            "range": format!("bytes=1000-2000")
        }))
        .send()
        .await?;
    let response_json: CopyPartResponse = res.error_for_status()?.json().await?;

    Ok(response_json)
}

pub async fn b2_get_upload_url(
    bucket_id: String,
) -> Result<GetUploadUrlResponse, Box<dyn std::error::Error>> {
    let client = Client::new();
    let auth_token = auth_account().await.unwrap();
    let res = client
        .post(format!(
            "{}/b2api/v4/b2_get_upload_url",
            auth_token.api_info.storage_api.api_url
        ))
        .header(AUTHORIZATION, auth_token.authorization_token)
        .json(&serde_json::json!({
            "bucketId": bucket_id
        }))
        .send()
        .await?;
    let response_json: GetUploadUrlResponse = res.error_for_status()?.json().await?;

    Ok(response_json)
}

pub async fn b2_get_upload_file(
    upload_auth_token: String,
    upload_url: String,
    file_path: &Path,
) -> Result<UploadFileResponse, Box<dyn std::error::Error>> {
    let client = Client::new();
    let auth_token = auth_account().await.unwrap();
    let mut hasher = Sha1::new();
    let mut file = File::open(file_path)?;
    let metadata = std::fs::metadata(file_path)?;
    let file_bytes = std::fs::read(file_path).unwrap();
    let file_size = file_bytes.len();
    let file_name = std::path::Path::new(file_path)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let sha1_content = hex::encode(hasher.finalize());
    let res = client
        .post(upload_url)
        .header(AUTHORIZATION, upload_auth_token)
        .header("X-Bz-File-Name", file_name)
        .header("X-Bz-Info-Author", "")
        .header("X-Bz-Content-Sha1", sha1_content)
        .header("Content-Type", "")
        .header("X-Bz-Server-Side-Encryption", "AES256")
        .body(file_bytes)
        .send()
        .await?;
    let response_json: UploadFileResponse = res.error_for_status()?.json().await?;

    Ok(response_json)
}

pub async fn b2_get_file_info(
    file_id: String,
) -> Result<UploadFileResponse, Box<dyn std::error::Error>> {
    let client = Client::new();
    let auth_token = auth_account().await.unwrap();
    let res = client
        .post(format!(
            "{}/b2api/v4/b2_get_file_info",
            auth_token.api_info.storage_api.api_url
        ))
        .header(AUTHORIZATION, auth_token.authorization_token)
        .json(&serde_json::json!({
            "fileId": file_id
        }))
        .send()
        .await?;
    let response_json: UploadFileResponse = res.error_for_status()?.json().await?;

    Ok(response_json)
}
