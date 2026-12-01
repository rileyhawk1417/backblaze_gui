use super::B2Session;
use crate::types::buckets::{
    CreateBucketResponse, DeleteBucketResponse, GetBucketNotificationRulesResponse,
    ListBucketsResponse, SetBucketNotificationRulesResponse, UpdateBucketResponse,
};
use reqwest::header::AUTHORIZATION;

impl B2Session {
    pub async fn b2_create_bucket(
        &self,
        bucket_name: String,
        bucket_type: String,
    ) -> Result<CreateBucketResponse, Box<dyn std::error::Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/v4/b2_create_bucket",
                self.auth.api_info.storage_api.api_url
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "accountId": self.auth.account_id,
                "bucketName": bucket_name,
                "bucketType": bucket_type,
            }))
            .send()
            .await?;
        let response_json: CreateBucketResponse = res.error_for_status()?.json().await?;

        Ok(response_json)
    }

    pub async fn b2_delete_bucket(
        &self,
        bucket_id: String,
    ) -> Result<DeleteBucketResponse, Box<dyn std::error::Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/v4/b2_delete_bucket",
                self.auth.api_info.storage_api.api_url
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "accountId": self.auth.account_id,
                "bucketId": bucket_id,
            }))
            .send()
            .await?;
        let response_json: DeleteBucketResponse = res.error_for_status()?.json().await?;

        Ok(response_json)
    }

    pub async fn b2_list_buckets(
        &self,
        bucket_types: Vec<String>,
    ) -> Result<ListBucketsResponse, Box<dyn std::error::Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/v4/b2_list_buckets",
                self.auth.api_info.storage_api.api_url
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "accountId": self.auth.account_id,
                "bucketTypes": [..bucket_types]
            }))
            .send()
            .await?;
        let response_json: ListBucketsResponse = res.error_for_status()?.json().await?;

        Ok(response_json)
    }

    pub async fn b2_get_bucket_notification_rules(
        &self,
        bucket_id: String,
    ) -> Result<GetBucketNotificationRulesResponse, Box<dyn std::error::Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/v4/b2_get_bucket_notification_rules",
                self.auth.api_info.storage_api.api_url
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "bucketId": bucket_id,
            }))
            .send()
            .await?;
        let response_json: GetBucketNotificationRulesResponse =
            res.error_for_status()?.json().await?;

        Ok(response_json)
    }

    pub async fn b2_set_bucket_notification_rules(
        &self,
        bucket_rules: SetBucketNotificationRulesResponse,
    ) -> Result<SetBucketNotificationRulesResponse, Box<dyn std::error::Error>> {
        let bucket_rules_body = SetBucketNotificationRulesResponse {
            bucket_id: bucket_rules.bucket_id,
            event_notification_rules: bucket_rules.event_notification_rules,
        };
        let res = self
            .client
            .post(format!(
                "{}/b2api/v4/b2_set_bucket_notification_rules",
                self.auth.api_info.storage_api.api_url
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::to_string_pretty(&bucket_rules_body).unwrap())
            .send()
            .await?;
        let response_json: SetBucketNotificationRulesResponse =
            res.error_for_status()?.json().await?;

        Ok(response_json)
    }

    pub async fn b2_update_bucket(
        &self,
        bucket_type: String,
        bucket_id: String,
    ) -> Result<UpdateBucketResponse, Box<dyn std::error::Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/v4/b2_update_bucket",
                self.auth.api_info.storage_api.api_url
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
        let response_json: UpdateBucketResponse = res.error_for_status()?.json().await?;

        Ok(response_json)
    }
}
