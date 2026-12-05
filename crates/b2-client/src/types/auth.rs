//! DTOs for `b2_authorize_account` (v4 — response nests under `apiInfo.storageApi`).
//!
//! Wire laws carried from the contract doc: camelCase, unknown fields ignored,
//! ms-epoch timestamps are `u64` (never u32), sizes that can outgrow 32 bits
//! (`recommendedPartSize`) are `u64`.

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AllowedPermissions {
    /// Legacy wire field for the grant scope; current responses carry the
    /// single `bucketId`/`bucketName` pair below instead. Both tolerated.
    pub buckets: Option<Vec<String>>,
    pub capabilities: Vec<String>,
    /// Restricted-key scope: the one bucket this key grants. `None` (and
    /// `bucket_name: None`) = an all-buckets key.
    pub bucket_id: Option<String>,
    pub bucket_name: Option<String>,
    pub name_prefix: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StorageApi {
    /// Fits u32 by construction: B2 documents 5_000_000.
    pub absolute_minimum_part_size: u32,
    pub allowed: AllowedPermissions,
    /// Next-hop law: every non-authorize, non-download call goes here.
    pub api_url: String,
    /// Third-host law: all downloads go here.
    pub download_url: String,
    /// Auth-sourced, never a literal (T004: binary-GiB literals were the
    /// standing trap). u64 — 100_000_000 fits u32 but growth is B2's call.
    pub recommended_part_size: u64,
    pub s3_api_url: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ApiInfo {
    pub storage_api: StorageApi,
}

/// The `b2_authorize_account` response body.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AuthAccount {
    pub account_id: String,
    pub api_info: ApiInfo,
    /// ms-epoch when using an expiring application key; null for master keys.
    /// Port fix: the harness had `Option<u32>` — a u32 can't hold ~1.8e12, so
    /// any expiring key would have failed decode. ms-epoch → u64 (wire law).
    pub application_key_expiration_timestamp: Option<u64>,
    pub authorization_token: String,
}

// TODO(t004): verify live — doc/simulator-sourced, no fixture yet
// (b2_list_keys fixture capture is a T028 target; the gate's live run is the
// first decode proof).

// Wire source: b2sdk raw_simulator `as_key` / `list_keys` (the fetched doc page
// lost its response table in the scrape). Three port fixes vs. harness KeyInfo:
// - `expiration_time_stamp` renames to `expirationTimeStamp` — wrong wire name,
//   real keys would have failed decode; it's `expiration_timestamp` now.
// - `namePrefix` is null for unrestricted keys → Option.
// - `bucketIds` is null for all-bucket keys → Option.

/// A decoded application key. `application_key` (the secret) arrives ONLY in
/// the b2_create_key response — list responses never carry it.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub account_id: String,
    pub application_key: Option<String>,
    pub application_key_id: String,
    pub bucket_ids: Option<Vec<String>>,
    pub capabilities: Vec<String>,
    /// ms-epoch, or null for a key that never expires.
    pub expiration_timestamp: Option<u64>,
    pub key_name: String,
    pub name_prefix: Option<String>,
}

/// The `b2_list_keys` response body.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListKeysResponse {
    pub keys: Vec<KeyInfo>,
    pub next_application_key_id: Option<String>,
}

/// The `b2_list_keys` request body (POST form; v4 also allows GET+query).
/// Pagination (`startApplicationKeyId`) is deferred — no caller needs it yet.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListKeysRequest {
    pub account_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_key_count: Option<u32>,
}
