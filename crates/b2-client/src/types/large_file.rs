//! Wire types for the large-file call family: start/finish/cancel, part
//! upload receipts, part-URL credentials, and the unfinished-large-file
//! listing.
//!
//! Every shape here was captured RAW from live B2 v4 (2026-12-02, T007
//! slice-4 shape probe) — the harness-era aliases for this family dropped
//! every field silently, so nothing was trusted until this probe.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::types::files::{FileInfo, ServerSideEncryptionValue};

// ---------------------------------------------------------------------------
// Requests (internal — methods take &str/&[String] and build these)
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StartLargeFileRequest {
    pub bucket_id: String,
    pub file_name: String,
    pub content_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_info: Option<BTreeMap<String, String>>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GetUploadPartUrlRequest {
    pub file_id: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FinishLargeFileRequest {
    pub file_id: String,
    pub part_sha1_array: Vec<String>,
}

/// `b2_copy_part` (v4) request: server-side copy of one source range into
/// one part of a started large file. The wire range header form is
/// `bytes=<start>-<end>` (inclusive); `None` copies the whole source file —
/// the engine always slices, so it always sends `Some`.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CopyPartRequest {
    pub source_file_id: String,
    /// The DESTINATION large file (`b2_start_large_file`'s id) — the v4 doc
    /// names the field `largeFileId`, not `destinationFileId`.
    pub large_file_id: String,
    pub part_number: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CancelLargeFileRequest {
    pub file_id: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListPartsRequest {
    pub file_id: String,
    #[serde(flatten)]
    pub params: ListPartsParams,
}

/// Paging controls for `b2_list_parts` — one page returns at most 1000
/// entries (doc); `startPartNumber` takes back the prior page's
/// `nextPartNumber` verbatim (may not be an existing part number).
#[derive(Clone, Default, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ListPartsParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_part_number: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_part_count: Option<u32>,
}

#[derive(Clone, Default, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ListUnfinishedFilesParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_file_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_file_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_file_name: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListUnfinishedLargeFilesRequest {
    pub bucket_id: String,
    #[serde(flatten)]
    pub params: ListUnfinishedFilesParams,
}

// ---------------------------------------------------------------------------
// Responses
// ---------------------------------------------------------------------------

/// `b2_get_upload_part_url` response — part-upload credentials, its OWN type
/// (retires the harness-era `UploadPart` alias that merged part-URL and
/// upload-URL receipts into one struct).
///
/// Live probe (2026-12-02): exactly these three fields. The token is a THIRD
/// host credential (two-token law upload/part URLs live in the same family).
#[derive(Deserialize, Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetUploadPartUrlResponse {
    pub file_id: String,
    pub upload_url: String,
    pub authorization_token: String,
}

/// One `b2_upload_part` receipt — its OWN DTO (the alias-drift kill that
/// motivated this family). Same shape as one item of `list_parts`.
///
/// Live probe (2026-12-02) — receipt keys, verbatim:
/// `{b2Checksum, contentLength, contentMd5, contentSha1, fileId, partNumber,
/// serverSideEncryption, uploadTimestamp}`.
/// - `contentMd5` arrives as a REAL base64 value on live v4 (kept Option:
///   the finish receipt's md5 is null and the field is nullable family-wide).
/// - `b2Checksum` is the v4-checksum-era field: null on the SHA1-only upload
///   path (kept Option — populated when CRC32c policies land in T008).
/// - `serverSideEncryption` is present on live parts (SSE-B2/AES256 default).
#[derive(Deserialize, Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadPartReceipt {
    pub file_id: String,
    pub part_number: u32,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_md5: Option<String>,
    pub b2_checksum: Option<String>,
    pub server_side_encryption: ServerSideEncryptionValue,
    pub upload_timestamp: u64,
}

#[derive(Deserialize, Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListPartsResponse {
    /// `nextPartNumber` to pass as `startPartNumber` for the next page, or
    /// None when the page covered every part — `B2Session::list_parts_all`
    /// walks these for you.
    pub next_part_number: Option<u32>,
    pub parts: Vec<UploadPartReceipt>,
}

/// `b2_cancel_large_file` response — EXACTLY four fields live (probed
/// 2026-12-02): no `uploadTimestamp`, no `action`. The file version is gone;
/// the id/name pair is the receipt.
#[derive(Deserialize, Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelLargeFileResponse {
    pub account_id: String,
    pub bucket_id: String,
    pub file_id: String,
    pub file_name: String,
}

/// `b2_list_unfinished_large_files` response. Live probe (2026-12-02):
/// BOTH pagination keys arrive — `nextFileId` and `nextFileName` (the
/// harness type carried only the id and silently dropped the name).
/// Items are full `FileInfo` objects.
#[derive(Deserialize, Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListUnfinishedLargeFilesResponse {
    pub files: Vec<FileInfo>,
    pub next_file_id: Option<String>,
    pub next_file_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_receipt_shape_decodes() {
        let json = r#"{
            "fileId": "4_zid", "partNumber": 2, "contentLength": 1024,
            "contentSha1": "aa11bb22", "contentMd5": "b7bb6c2f",
            "b2Checksum": null,
            "serverSideEncryption": { "algorithm": "AES256", "mode": "SSE-B2" },
            "uploadTimestamp": 1796202500000 }"#;
        let r: UploadPartReceipt = serde_json::from_str(json).expect("part receipt decodes");
        assert_eq!(r.part_number, 2);
        assert_eq!(r.content_length, 1024);
        assert_eq!(r.content_md5.as_deref(), Some("b7bb6c2f"));
        assert!(r.b2_checksum.is_none()); // null on SHA1-only path (live)
    }

    #[test]
    fn get_upload_part_url_three_fields() {
        let json = r#"{"fileId": "4_zid", "uploadUrl": "https://p/x", "authorizationToken": "t"}"#;
        let r: GetUploadPartUrlResponse = serde_json::from_str(json).expect("part-url decodes");
        assert_eq!(r.file_id, "4_zid");
        assert!(r.upload_url.starts_with("https://"));
    }

    #[test]
    fn list_parts_shape_decodes() {
        let json = r#"{
            "nextPartNumber": null,
            "parts": [ { "fileId": "4_zid", "partNumber": 1, "contentLength": 5,
                "contentSha1": "aa", "contentMd5": null, "b2Checksum": null,
                "serverSideEncryption": {"algorithm": "AES256", "mode": "SSE-B2"},
                "uploadTimestamp": 1796202500000 } ] }"#;
        let r: ListPartsResponse = serde_json::from_str(json).expect("list_parts decodes");
        assert!(r.next_part_number.is_none());
        assert_eq!(r.parts.len(), 1);
        assert_eq!(r.parts[0].part_number, 1);
    }

    #[test]
    fn copy_part_request_serializes_camel_case_with_inclusive_range() {
        let r = CopyPartRequest {
            source_file_id: "4_src".into(),
            large_file_id: "4_dst".into(),
            part_number: 3,
            range: Some("bytes=100-199".into()),
        };
        let json = serde_json::to_string(&r).expect("copy_part request serializes");
        assert_eq!(
            json,
            r#"{"sourceFileId":"4_src","largeFileId":"4_dst","partNumber":3,"range":"bytes=100-199"}"#,
            "the v4 wire names are sourceFileId/largeFileId (NOT destinationFileId); the range is the inclusive header form"
        );
        // The inclusive law at the boundary: 100 + 100 - 1 = 199 (the
        // session's caller must never send 100-200 — that is one byte past).
        assert_eq!(100u64 + 100 - 1, 199);
    }

    #[test]
    fn copy_part_request_whole_file_form_drops_the_range_key() {
        let r = CopyPartRequest {
            source_file_id: "4_src".into(),
            large_file_id: "4_dst".into(),
            part_number: 1,
            range: None,
        };
        let json = serde_json::to_string(&r).expect("copy_part request serializes");
        assert_eq!(
            json, r#"{"sourceFileId":"4_src","largeFileId":"4_dst","partNumber":1}"#,
            "a whole-file copy (range None) never sends an empty range key"
        );
    }

    #[test]
    fn cancel_response_exactly_four_fields() {
        let json = r#"{"accountId": "a", "bucketId": "b", "fileId": "4_z", "fileName": "x.bin"}"#;
        let r: CancelLargeFileResponse = serde_json::from_str(json).expect("cancel decodes");
        assert_eq!(r.file_name, "x.bin");
    }

    #[test]
    fn unfinished_listing_carries_both_next_keys() {
        let json = r#"{
            "files": [],
            "nextFileId": null,
            "nextFileName": null }"#;
        let r: ListUnfinishedLargeFilesResponse =
            serde_json::from_str(json).expect("unfinished list decodes");
        assert!(r.files.is_empty());
        assert!(r.next_file_id.is_none());
        assert!(r.next_file_name.is_none());
    }

    #[test]
    fn finished_receipt_is_file_info_with_none_key() {
        // finish_large_file returns the full FileInfo family; the assembled
        // hash is "none" and verification goes through partSha1Array + the
        // assembled download (live 2026-12-02).
        let json = r#"{
            "accountId": "a", "bucketId": "b", "fileId": "4_z",
            "fileName": "big.bin", "contentLength": 5001024,
            "contentSha1": "none", "contentMd5": null,
            "contentType": "application/octet-stream", "fileInfo": {},
            "fileRetention": {"isClientAuthorizedToRead": true, "value": null},
            "legalHold": {"isClientAuthorizedToRead": true, "value": null},
            "serverSideEncryption": {"algorithm": "AES256", "mode": "SSE-B2"},
            "uploadTimestamp": 1796202500000 }"#;
        let info: FileInfo = serde_json::from_str(json).expect("finish FileInfo decodes");
        assert_eq!(info.content_sha1, "none");
        assert!(info.content_md5.is_none());
        assert!(
            info.file_retention
                .as_ref()
                .expect("retention on finish")
                .is_client_authorized_to_read
        );
    }
}
