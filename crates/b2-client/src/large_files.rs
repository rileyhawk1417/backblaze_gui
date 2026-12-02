//! Large-file call family: start → part uploads (one receipt each) → finish
//! (or cancel). Also the unfinished-large-file listing.
//!
//! Split law: `files.rs` carried 8 methods after slice 3; this family adds
//! 7 more, so it gets its own module (grow-then-split, no pre-empting).
//!
//! Live-probed facts baked in (2026-12-02, raw capture):
//! - An `uploadPartUrl` is REUSABLE across the parts of one file (probed:
//!   both parts of the shape-probe went through one URL, `partNumber` 2 on
//!   the second POST). One `get_upload_part_url` call per file is the v0
//!   pattern; the transfer engine (T010) owns the acquisition policy.
//! - `b2_upload_part` is a third-host call like `upload_file`: deliberately
//!   NOT reauthed, NOT rate-retried — the failure answer is re-acquiring a
//!   part URL (T010 policy), the session answer is a fresh session.
//! - Assembled-file `contentSha1` is `"none"` — verification is per-part
//!   SHA1s plus the assembled bytes' own hash (T008/T010 territory).

use std::collections::BTreeMap;

use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};

use crate::error::B2Error;
use crate::files::content_sha1_hex;
use crate::session::{B2Session, b2_or_err};
use crate::types::files::FileInfo;
use crate::types::large_file::{
    CancelLargeFileRequest, CancelLargeFileResponse, FinishLargeFileRequest,
    GetUploadPartUrlRequest, GetUploadPartUrlResponse, ListPartsRequest, ListPartsResponse,
    ListUnfinishedFilesParams, ListUnfinishedLargeFilesRequest, ListUnfinishedLargeFilesResponse,
    StartLargeFileRequest, UploadPartReceipt,
};

impl B2Session {
    /// `b2_start_large_file` — declare a large file; the response is the full
    /// `FileInfo` family object (with fileRetention/legalHold/SSE present),
    /// not a reduced receipt.
    pub async fn start_large_file(
        &self,
        bucket_id: &str,
        file_name: &str,
        content_type: &str,
        file_info: Option<&BTreeMap<String, String>>,
    ) -> Result<FileInfo, B2Error> {
        self.post_json(
            "b2_start_large_file",
            &StartLargeFileRequest {
                bucket_id: bucket_id.to_string(),
                file_name: file_name.to_string(),
                content_type: content_type.to_string(),
                file_info: file_info.cloned(),
            },
        )
        .await
    }

    /// `b2_get_upload_part_url` — per-file part-upload credentials. The URL
    /// is reusable across parts of the same file (live-probed); treat the
    /// token like the uploadAuthToken: never a session token.
    pub async fn get_upload_part_url(
        &self,
        file_id: &str,
    ) -> Result<GetUploadPartUrlResponse, B2Error> {
        self.post_json(
            "b2_get_upload_part_url",
            &GetUploadPartUrlRequest {
                file_id: file_id.to_string(),
            },
        )
        .await
    }

    /// `b2_upload_part` — one part to one `uploadPartUrl`. The part size, the
    /// part order, and the assembly of `partSha1Array` belong to the caller
    /// (this client ships primitives; the transfer engine owns chunking).
    /// SHA1 is computed here — same contract as `upload_file`.
    ///
    /// Third-host law: no re-auth replay, no rate retry — see the module doc.
    pub async fn upload_part(
        &self,
        part_url: &str,
        upload_auth_token: &str,
        part_number: u32,
        bytes: &[u8],
    ) -> Result<UploadPartReceipt, B2Error> {
        let sha1_hex = content_sha1_hex(bytes);
        let res = self
            .client
            .post(part_url)
            .header(AUTHORIZATION, upload_auth_token)
            .header("X-Bz-Part-Number", part_number)
            .header("X-Bz-Content-Sha1", sha1_hex)
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(bytes.to_vec())
            .send()
            .await?;
        let res = b2_or_err(res).await?;
        let receipt = res.json::<UploadPartReceipt>().await?;
        Ok(receipt)
    }

    /// `b2_list_parts` — every part uploaded so far for an unfinished large
    /// file, newest part first. No paging params yet: v0 has no paging caller
    /// (nextPartNumber is decoded for the T010 engine to use).
    pub async fn list_parts(&self, file_id: &str) -> Result<ListPartsResponse, B2Error> {
        self.post_json(
            "b2_list_parts",
            &ListPartsRequest {
                file_id: file_id.to_string(),
            },
        )
        .await
    }

    /// `b2_finish_large_file` — assemble the parts. REQUIRES ≥2 parts (400
    /// `bad_request` otherwise, live-proven at T004). The receipt is the full
    /// `FileInfo` with `content_sha1 == "none"` — verify via the assembled
    /// bytes (or trust the `partSha1Array` you sent).
    pub async fn finish_large_file(
        &self,
        file_id: &str,
        part_sha1_array: &[String],
    ) -> Result<FileInfo, B2Error> {
        self.post_json(
            "b2_finish_large_file",
            &FinishLargeFileRequest {
                file_id: file_id.to_string(),
                part_sha1_array: part_sha1_array.to_vec(),
            },
        )
        .await
    }

    /// `b2_cancel_large_file` — abort an unfinished large file and drop all
    /// uploaded parts. Response is exactly four fields (live-probed).
    pub async fn cancel_large_file(
        &self,
        file_id: &str,
    ) -> Result<CancelLargeFileResponse, B2Error> {
        self.post_json(
            "b2_cancel_large_file",
            &CancelLargeFileRequest {
                file_id: file_id.to_string(),
            },
        )
        .await
    }

    /// `b2_list_unfinished_large_files` — in-progress large files of one
    /// bucket. Both `nextFileId` and `nextFileName` paginate (live: both keys
    /// arrive, both may be null on the last page).
    pub async fn list_unfinished_large_files(
        &self,
        bucket_id: &str,
        params: &ListUnfinishedFilesParams,
    ) -> Result<ListUnfinishedLargeFilesResponse, B2Error> {
        self.post_json(
            "b2_list_unfinished_large_files",
            &ListUnfinishedLargeFilesRequest {
                bucket_id: bucket_id.to_string(),
                params: params.clone(),
            },
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The listing params travel flat (flatten) — verify the serialized
    /// request carries the exact wire keys the API expects.
    #[test]
    fn params_flatten_into_exact_wire_keys() {
        let p = ListUnfinishedFilesParams {
            max_file_count: Some(100),
            name_prefix: Some("t007".into()),
            start_file_id: None,
            start_file_name: None,
        };
        let req = ListUnfinishedLargeFilesRequest {
            bucket_id: "b".into(),
            params: p,
        };
        let v = serde_json::to_value(&req).expect("params flatten must serialize");
        assert_eq!(v.get("bucketId").and_then(|b| b.as_str()), Some("b"));
        assert_eq!(v.get("maxFileCount").and_then(|m| m.as_u64()), Some(100));
        assert_eq!(v.get("namePrefix").and_then(|n| n.as_str()), Some("t007"));
        assert!(v.get("startFileId").is_none());
        assert!(v.get("startFileName").is_none());
    }
}
