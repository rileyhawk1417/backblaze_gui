use serde::Deserialize;

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AllowedPermissions {
    pub buckets: Option<Vec<String>>,
    pub capabilities: Vec<String>,
    pub name_prefix: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StorageApi {
    pub absolute_minimum_part_size: u32,
    pub allowed: AllowedPermissions,
    pub api_url: String,
    pub download_url: String,
    pub recommended_part_size: u32,
    pub s3_api_url: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ApiInfo {
    pub storage_api: StorageApi,
}
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AuthAccount {
    pub account_id: String,
    pub api_info: ApiInfo,
    pub application_key_expiration_timestamp: Option<u32>,
    pub authorization_token: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub account_id: String,
    pub application_key: Option<String>,
    pub application_key_id: String,
    pub bucket_ids: Vec<String>,
    pub capabilities: Vec<String>,
    pub expiration_time_stamp: u64,
    pub key_name: String,
    pub name_prefix: String,
    pub options: Vec<String>,
}

pub type CreateKeyResponse = KeyInfo;
pub type DeleteKeyResponse = KeyInfo;

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListKeysResponse {
    pub keys: Vec<KeyInfo>,
    pub next_application_key_id: Option<String>,
}
