//! Bucket-family DTOs.
//!
//! Scope decision (2026-11-30, user): the FULL bucket set stays in the client
//! even though the MVP file-manager never surfaces it — exposure is a
//! capability gate problem (`AppCapabilities` decides; the admin build gets
//! the buttons, client builds don't), not a code-pruning problem.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::files::ServerSideEncryptionValue;

/// `value` half of `defaultServerSideEncryption`. Option because a bucket
/// with no SSE default is authorized-but-empty; the live gate shows truth.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DefaultServerSideEncryption {
    pub is_client_authorized_to_read: bool,
    pub value: Option<ServerSideEncryptionValue>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DefaultRetention {
    pub mode: Option<String>,
    pub period: Option<u32>,
}

/// `value` half of `fileLockConfiguration` on the wire:
/// `{isFileLockEnabled, defaultRetention}`.
/// (Port catch: the harness decoded this as a bare `DefaultRetention` —
/// one nesting level short, silently wrong.)
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileConfigurationValue {
    pub default_retention: DefaultRetention,
    pub is_file_lock_enabled: bool,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileLockConfiguration {
    pub is_client_authorized_to_read: bool,
    pub value: Option<FileConfigurationValue>,
}

// TODO(t004): verify live — replication rules are an opaque object until a
// feature needs their shape; keeping the value honest instead of inventing it.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ReplicationConfiguration {
    pub is_client_authorized_to_read: bool,
    pub value: Option<serde_json::Value>,
}

/// One bucket object as returned by create/list/update/delete.
///
/// Port catches vs. the harness type: `bucketName` and `bucketType` were
/// silently dropped; `life_cycle_rules` camelized to the wrong wire name
/// (`lifeCycleRules` vs. `lifecycleRules`); `corsRules` is an array of rule
/// OBJECTS, not strings (kept opaque until a feature needs the shape).
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BucketInfo {
    pub account_id: String,
    pub bucket_id: String,
    pub bucket_name: String,
    pub bucket_type: String,
    pub bucket_info: BTreeMap<String, String>,
    // TODO(t004): verify live — rule objects kept opaque (empty on fresh
    // buckets either way).
    pub cors_rules: Option<Vec<serde_json::Value>>,
    pub default_server_side_encryption: DefaultServerSideEncryption,
    pub file_lock_configuration: FileLockConfiguration,
    // TODO(t004): verify live — rule objects kept opaque.
    pub lifecycle_rules: Option<Vec<serde_json::Value>>,
    pub options: Vec<String>,
    pub replication_configuration: ReplicationConfiguration,
    pub revision: u32,
}

/// `b2_list_buckets` returns a LIST of bucket objects, not one.
/// (Port catch: the harness aliased `ListBucketsResponse = BucketInfo` —
/// that decode cannot represent the wire.)
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListBucketsResponse {
    pub buckets: Vec<BucketInfo>,
    pub next_bucket_id: Option<String>,
}

// create/update/delete all return a single bucket object -> BucketInfo.

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateBucketRequest {
    pub account_id: String,
    pub bucket_name: String,
    pub bucket_type: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteBucketRequest {
    pub account_id: String,
    pub bucket_id: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListBucketsRequest {
    pub account_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bucket_types: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_bucket_name: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateBucketRequest {
    pub account_id: String,
    pub bucket_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bucket_type: Option<String>,
}
