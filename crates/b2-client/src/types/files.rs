//! DTOs for the small-file upload path (slice 2): `get_upload_url`,
//! `upload_file`, `get_file_info`, `list_file_names`/`list_file_versions`.
//!
//! Wire laws carried from the contract doc + fixtures:
//! - camelCase, unknown fields ignored (forward-compat).
//! - `uploadTimestamp` is ms-epoch → u64.
//! - `fileRetention` and `legalHold` are NESTED `{isClientAuthorizedToRead, value}`
//!   objects (b2sdk simulator is the structure source; the M2 fixtures cannot
//!   arbitrate this — they are typed echoes of the harness structs, see
//!   `docs/contract_b2_behaviour.md`). `isClientAuthorizedToRead` is a REQUIRED
//!   bool on purpose: a flat wire shape fails decode loudly instead of
//!   silently swallowing the retention object.
//! - `contentSha1` may be the literal `"none"` (assembled large files; hide
//!   markers) — still a String, never a numeric type.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The retention value object — `mode` + `retainUntilTimestamp`, both null
/// unless Object Lock is actually engaged.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileRetentionValue {
    pub mode: Option<String>,
    pub retain_until_timestamp: Option<u64>,
}

/// The `fileRetention` wire object: `{isClientAuthorizedToRead, value}`.
/// `value` is null when the file has no retention (or the key may not read it).
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileRetention {
    pub is_client_authorized_to_read: bool,
    pub value: Option<FileRetentionValue>,
}

/// The `legalHold` wire object: `{isClientAuthorizedToRead, value}` where
/// value is "on"/"off" or null.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LegalHoldValue {
    pub is_client_authorized_to_read: bool,
    pub value: Option<String>,
}

/// The `serverSideEncryption` wire object. SSE-B2/AES256 is the default and
/// arrives explicitly (live-verified M2: non-null with explicit values).
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ServerSideEncryptionValue {
    pub algorithm: Option<String>,
    pub mode: Option<String>,
}

/// The consolidated file object. ONE wire object shape ⇒ ONE type (upload
/// receipts, `get_file_info`, copy/finish/hide responses, list entries).
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub file_id: String,
    pub action: Option<String>,
    pub file_name: String,
    pub bucket_id: Option<String>,
    pub account_id: String,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_type: String,
    pub file_info: BTreeMap<String, String>,
    /// Slice-3 live fact: the b2_hide_file receipt omits these three (raw
    /// capture keys: accountId, action, bucketId, contentLength, contentMd5,
    /// contentSha1, contentType, fileId, fileInfo, fileName, uploadTimestamp)
    /// while upload/get_file_info receipts always carry them. Option = "may
    /// be absent on receipts"; when present, the required-bool law inside the
    /// nested structs still fires loudly on flat wire shapes.
    pub file_retention: Option<FileRetention>,
    pub legal_hold: Option<LegalHoldValue>,
    pub server_side_encryption: Option<ServerSideEncryptionValue>,
    pub upload_timestamp: u64,
    pub content_md5: Option<String>,
}

/// The `b2_get_upload_url` response: per-call upload credentials.
///
/// NOTE: the harness `UploadPart` struct carried an `Option<file_id>` echo —
/// that was a fixture artifact (typed re-serialization), not wire data. The
/// doc + b2sdk agree the response is exactly these three fields.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GetUploadUrlResponse {
    pub bucket_id: String,
    pub upload_url: String,
    pub authorization_token: String,
}

/// The `b2_list_file_names` response. Entries are full `FileInfo` objects
/// (v4 lists carry the rich fields).
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListFileNamesResponse {
    pub files: Vec<FileInfo>,
    pub next_file_name: Option<String>,
}

/// The `b2_list_file_versions` response — two cursors (name AND id) because
/// file versions share names.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListFileVersionsResponse {
    pub files: Vec<FileInfo>,
    pub next_file_name: Option<String>,
    pub next_file_id: Option<String>,
}

/// Shared listing controls for names/versions. `delimiter` is deferred — no
/// caller needs folder collapsing yet (grow-then-split).
#[derive(Debug, Default, Clone)]
pub struct ListFilesParams {
    pub start_file_name: Option<String>,
    pub start_file_id: Option<String>,
    pub max_file_count: Option<u32>,
    pub prefix: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListFileNamesRequest {
    pub bucket_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_file_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListFileVersionsRequest {
    pub bucket_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_file_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_file_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GetFileInfoRequest {
    pub file_id: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteFileVersionRequest {
    pub file_id: String,
    pub file_name: String,
}

/// `b2_delete_file_version` removes ONE version (the id is the version), so
/// removing a name entirely means deleting every version of it — hide markers
/// included.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeleteFileVersionResponse {
    pub file_id: String,
    pub file_name: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HideFileRequest {
    pub bucket_id: String,
    pub file_name: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CopyFileRequest {
    pub source_file_id: String,
    pub file_name: String,
}
// Note: copy_file also accepts metadataDirective / contentType / fileInfo /
// sourceRange (partial copy) — deferred to the polish slice that first needs
// them (grow-then-split).
