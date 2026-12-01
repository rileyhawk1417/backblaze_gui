use std::collections::BTreeMap;

use crate::types::ServerSideEncryptionValue;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DefaultServerSideEncryption {
    pub is_client_authorized_to_read: bool,
    pub value: ServerSideEncryptionValue,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DefaultRetention {
    pub mode: Option<String>,
    pub period: Option<u32>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileConfigurationValue {
    pub default_retention: DefaultRetention,
    pub is_file_lock_enabled: bool,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ReplicationConfiguration {
    pub is_client_authorized_to_read: bool,
    //TODO: Change the type later
    pub value: Option<DefaultRetention>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileLockConfiguration {
    pub is_client_authorized_to_read: bool,
    pub value: DefaultRetention,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BucketInfo {
    pub account_id: String,
    pub bucket_id: String,
    pub bucket_info: Option<BTreeMap<String, String>>,
    pub cors_rules: Vec<String>,
    pub default_server_side_encryption: DefaultServerSideEncryption,
    pub file_lock_configuration: FileLockConfiguration,
    pub life_cycle_rules: Option<Vec<String>>,
    pub options: Vec<String>,
    pub replication_configuration: ReplicationConfiguration,
    pub revision: u32,
}

pub type CreateBucketResponse = BucketInfo;
pub type UpdateBucketResponse = BucketInfo;
pub type DeleteBucketResponse = BucketInfo;
pub type ListBucketsResponse = BucketInfo;

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BucketEventNotificationRules {
    pub name: String,
    pub event_types: Vec<String>,
    pub target_url: String,
    pub object_name_prefix: String,
    pub is_enabled: String,
    pub hmac_sha256_signing_secret: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BucketNotificationRules {
    pub bucket_id: String,
    pub event_notification_rules: BucketEventNotificationRules,
}

pub type GetBucketNotificationRulesResponse = BucketNotificationRules;
pub type SetBucketNotificationRulesResponse = BucketNotificationRules;
