use super::B2Session;
use crate::{
    types::auth_acc::{CreateKeyResponse, DeleteKeyResponse, ListKeysResponse},
    utils::constants::BACK_BLAZE_API_VERSION,
};
use reqwest::header::AUTHORIZATION;
use std::error::Error;

impl B2Session {
    pub async fn b2_create_key(
        &self,
        capabilities: Vec<String>,
        key_name: String,
        valid_duration: u32,
        name_prefix: String,
        bucket_ids: Vec<String>,
    ) -> Result<CreateKeyResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_create_key",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "accountId": self.auth.account_id,
                "capabilities": capabilities,
                "keyName": key_name,
                "validDurationInSeconds": valid_duration,
                "bucketIds": bucket_ids,
                "namePrefix": name_prefix
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: CreateKeyResponse = res.json().await?;
        Ok(response_json)
    }

    pub async fn b2_delete_key(
        &self,
        application_key_id: String,
    ) -> Result<DeleteKeyResponse, Box<dyn Error>> {
        let res = self
            .client
            .post(format!(
                "{}/b2api/{}/b2_delete_key",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .json(&serde_json::json!({
                "applicationKeyId": application_key_id,
            }))
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: DeleteKeyResponse = res.json().await?;
        Ok(response_json)
    }

    pub async fn b2_list_keys(&self) -> Result<ListKeysResponse, Box<dyn Error>> {
        let res = self
            .client
            .get(format!(
                "{}/b2api/{}/b2_list_keys",
                self.auth.api_info.storage_api.api_url, BACK_BLAZE_API_VERSION
            ))
            .json(&serde_json::json!({
                "accountId": self.auth.account_id,
            }))
            .header(AUTHORIZATION, self.auth.authorization_token.clone())
            .send()
            .await?;
        let res = self.b2_or_err(res).await?;
        let response_json: ListKeysResponse = res.json().await?;

        Ok(response_json)
    }
}
