use super::B2Session;
use crate::{
    types::buckets::{
        CreateBucketResponse, DeleteBucketResponse, GetBucketNotificationRulesResponse,
        ListBucketsResponse, SetBucketNotificationRulesResponse, UpdateBucketResponse,
    },
    utils::constants::BACK_BLAZE_API_VERSION,
};
use reqwest::header::AUTHORIZATION;
use std::error::Error;

impl B2Session {
    pub async fn b2_create_bucket(
        &self,
        bucket_name: String,
        bucket_type: String,
    ) -> Result<CreateBucketResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_create_bucket",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "accountId": self.auth.account_id,
                "bucketName": bucket_name,
                "bucketType": bucket_type,
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: CreateBucketResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_delete_bucket(
        &self,
        bucket_id: String,
    ) -> Result<DeleteBucketResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_delete_bucket",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "accountId": self.auth.account_id,
                "bucketId": bucket_id,
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: DeleteBucketResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_list_buckets(
        &self,
        bucket_types: Vec<String>,
    ) -> Result<ListBucketsResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_list_buckets",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "accountId": self.auth.account_id,
                "bucketTypes": [..bucket_types]
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: ListBucketsResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_get_bucket_notification_rules(
        &self,
        bucket_id: String,
    ) -> Result<GetBucketNotificationRulesResponse, Box<dyn Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/{}/b2_get_bucket_notification_rules",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "bucketId": bucket_id,
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: GetBucketNotificationRulesResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_set_bucket_notification_rules(
        &self,
        bucket_rules: SetBucketNotificationRulesResponse,
    ) -> Result<SetBucketNotificationRulesResponse, Box<dyn Error>> {
        let bucket_rules_body = SetBucketNotificationRulesResponse {
            bucket_id: bucket_rules.bucket_id,
            event_notification_rules: bucket_rules.event_notification_rules,
        };
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_set_bucket_notification_rules",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::to_string_pretty(&bucket_rules_body).unwrap())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: SetBucketNotificationRulesResponse = res.json().await?;

        Ok(response_json)
    }

    pub async fn b2_update_bucket(
        &self,
        bucket_type: String,
        bucket_id: String,
    ) -> Result<UpdateBucketResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_update_bucket",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!(
                {
                    "accountId": self.auth.account_id,
                    "bucketId": bucket_id,
                    "bucketType": bucket_type
                }
            ))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: UpdateBucketResponse = res.json().await?;

        Ok(response_json)
    }
}
