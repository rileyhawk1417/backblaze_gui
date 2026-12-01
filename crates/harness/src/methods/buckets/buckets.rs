use crate::methods::auth::auth_account::auth_account;
use crate::types::buckets::CreateBucketResponse;
use crate::types::files::{CancelLargeFileResponse, CopyFileResponse, CopyPartResponse};
use reqwest::Client;
use reqwest::header::AUTHORIZATION;

pub async fn b2_create_bucket(
    bucket_name: String,
    bucket_type: String,
    //NOTE: This is for when you want to partially copy the file
    //file_size_range: u32
) -> Result<CreateBucketResponse, Box<dyn std::error::Error>> {
    let client = Client::new();
    let auth_token = auth_account().await.unwrap();
    let res = client
        .post(format!(
            "{}/b2api/v4/b2_create_bucket",
            auth_token.api_info.storage_api.api_url
        ))
        .header(AUTHORIZATION, auth_token.authorization_token)
        .json(&serde_json::json!({
            "accountId": auth_token.account_id,
            "bucketName": bucket_name,
            "bucketType": bucket_type,
        }))
        .send()
        .await?;
    let response_json: CreateBucketResponse = res.error_for_status()?.json().await?;

    Ok(response_json)
}
