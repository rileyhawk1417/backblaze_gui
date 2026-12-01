use serde::Deserialize;

pub mod auth_acc;
pub mod buckets;
pub mod errors;
pub mod files;

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ServerSideEncryptionValue {
    pub algorithm: Option<String>,
    pub mode: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileRetentionValue {
    pub mode: Option<String>,
    pub retain_until_timestamp: Option<u32>,
}
