use std::collections::BTreeMap;

use percent_encoding::percent_decode_str;
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::types::errors::HarnessError;

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CancelLargeFileResponse {
    pub account_id: String,
    pub bucket_id: String,
    pub file_id: String,
    pub file_name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileRetentionValue {
    pub mode: Option<String>,
    pub retain_until_timestamp: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LegalHoldValue {
    pub is_client_authorized_to_read: bool,
    pub value: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ServerSideEncryptionValue {
    pub algorithm: Option<String>,
    pub mode: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileRetention {
    pub is_client_authorized_to_read: bool,
    /// Live (2026-11-29, slice-2 gate): an AUTHORIZED key gets a present-but-empty
    /// object {mode: null, retainUntilTimestamp: null}, NOT null. An UNAUTHORIZED
    /// key gets value: null (b2sdk simulator: isClientAuthorizedToRead: False).
    pub value: Option<FileRetentionValue>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFileRetentionResponse {
    pub file_name: String,
    pub file_id: String,
    pub file_retention: FileRetentionValue,
}

pub type CopyFileResponse = FileInfo;

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CopyPartResponse {
    pub content_length: u64,
    pub content_md5: String,
    pub content_sha1: String,
    pub file_id: String,
    pub part_number: u32,
    pub server_side_encryption: ServerSideEncryptionValue,
    pub upload_timestamp: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UploadPart {
    pub bucket_id: Option<String>,
    pub upload_url: String,
    pub authorization_token: String,
    pub file_id: Option<String>,
}

pub type GetUploadUrlResponse = UploadPart;
pub type UploadPartResponse = UploadPart;
pub type GetUploadPartUrlResponse = UploadPart;
pub type HideFileResponse = FileInfo;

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
    /// NESTED {isClientAuthorizedToRead, value} — slice-2 live gate proved the
    /// old flat FileRetentionValue here silently swallowed the real value.
    /// Required bool on purpose: a flat shape fails decode loudly.
    pub file_retention: FileRetention,
    pub legal_hold: LegalHoldValue,
    pub server_side_encryption: ServerSideEncryptionValue,
    pub upload_timestamp: u64,
    pub content_md5: Option<String>,
}

pub type UploadFileResponse = FileInfo;
pub type FinishLargeFileUploadResponse = FileInfo;
pub type GetFileInfoResponse = FileInfo;
pub type StartLargeFileResponse = FileInfo;

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeleteFileVersionResponse {
    pub file_id: String,
    pub file_name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DownloadedFile {
    pub file_id: String,
    pub file_name: String,
    pub content_type: String,
    pub content_sha1: String,
    pub upload_timestamp: Option<u64>,
    pub info: BTreeMap<String, String>,
    pub bytes: Vec<u8>,
}

impl DownloadedFile {
    pub fn from_headers(headers: &HeaderMap) -> Result<Self, HarnessError> {
        let get = |name: &str| -> Option<String> {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok().map(String::from))
        };

        let decoded = |s: Option<String>| -> Option<String> {
            s.map(|v| percent_decode_str(&v).decode_utf8_lossy().into_owned())
        };
        let mut info = BTreeMap::new();
        for (name, value) in headers {
            if let Some(key) = name.as_str().strip_prefix("x-bz-info-") {
                let raw = value.to_str().unwrap_or("");
                info.insert(
                    key.to_owned(),
                    percent_decode_str(raw).decode_utf8_lossy().into_owned(),
                );
            }
        }
        Ok(Self {
            file_id: get("x-bz-file-id").ok_or(HarnessError::InvalidResponse {
                what: "missing x-bz-file-id header",
            })?,
            file_name: decoded(get("x-bz-file-name")).ok_or(HarnessError::InvalidResponse {
                what: "missing x-bz-file-name header",
            })?,
            content_sha1: get("x-bz-content-sha1").ok_or(HarnessError::InvalidResponse {
                what: "missing x-bz-content-sha1 header",
            })?,
            content_type: get("content-type").unwrap_or_default(),
            upload_timestamp: get("x-bz-upload-timestamp").and_then(|v| v.parse().ok()),
            info,
            bytes: Vec::new(),
        })
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GetDownloadAuthorizationResponse {
    pub authorization_token: String,
    pub bucket_id: String,
    pub file_name_prefix: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListFileNamesResponse {
    pub files: Vec<FileInfo>,
    pub next_file_name: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListFileVersionsResponse {
    pub files: Vec<FileInfo>,
    pub next_file_id: Option<String>,
    pub next_file_name: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FilePartsMetadata {
    pub content_length: u64,
    pub file_id: String,
    pub part_number: u32,
    pub upload_timestamp: u64,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListFilePartsResponse {
    pub next_part_number: Option<u32>,
    pub parts: Vec<FilePartsMetadata>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ListUnfinishedLargeFilesResponse {
    pub files: Vec<FileInfo>,
    pub next_file_id: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLegalHoldResponse {
    pub file_id: String,
    pub file_name: String,
    pub legal_hold: String,
}
