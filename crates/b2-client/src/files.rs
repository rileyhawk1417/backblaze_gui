//! Slice-2 call surface: the small-file upload path + listing.
//!
//! Host/token custody (contract doc):
//! - `get_upload_url` → `api_url` + session token (goes through `post_json`,
//!   so auto-reauth applies).
//! - `upload_file` → the per-call `uploadUrl` + per-call `uploadAuthToken`
//!   (THIRD host, DIFFERENT token). Deliberately NOT routed through
//!   `post_json`: an upload-token failure is NOT an expired session — the
//!   policy answer is re-acquiring the upload URL, which lands with the
//!   upload-URL reuse decision (slice 3). Until then upload failures
//!   propagate as-is.
//! - Metadata rides REQUEST headers on upload: `X-Bz-File-Name` is
//!   percent-encoded client-side and %DECODED% server-side (our download-side
//!   decode of `x-bz-file-name` mirrors this, so B2 provably round-trips it).

use percent_encoding::NON_ALPHANUMERIC;
use reqwest::header::{AUTHORIZATION, CONTENT_LENGTH};
use sha1::{Digest, Sha1};

use crate::error::B2Error;
use crate::session::B2Session;
use crate::types::files::{
    CopyFileRequest, DeleteFileVersionRequest, DeleteFileVersionResponse, FileInfo,
    GetFileInfoRequest, GetUploadUrlResponse, HideFileRequest, ListFileNamesRequest,
    ListFileNamesResponse, ListFileVersionsRequest, ListFileVersionsResponse, ListFilesParams,
};

impl B2Session {
    /// `b2_get_upload_url` — acquire fresh per-call upload credentials.
    /// Upload URLs expire (~24h) and are bound to the bucket + the token that
    /// asked for them; the reuse policy is slice 3.
    pub async fn get_upload_url(&self, bucket_id: &str) -> Result<GetUploadUrlResponse, B2Error> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct GetUploadUrlRequest<'a> {
            bucket_id: &'a str,
        }
        self.post_json("b2_get_upload_url", &GetUploadUrlRequest { bucket_id })
            .await
    }

    /// `b2_upload_file` — the small-file path. Takes the file BYTES (the
    /// client never touches the filesystem — that's the app's job).
    ///
    /// The SHA1 is computed here because it is a wire contract (mandatory
    /// `X-Bz-Content-Sha1` header), not a policy choice. The 7000-byte
    /// header-name limit is B2's to judge — no client-side pre-validation
    /// (the UI will pre-validate; the backend must not block silently).
    pub async fn upload_file(
        &self,
        upload: &GetUploadUrlResponse,
        file_name: &str,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<FileInfo, B2Error> {
        let sha1_hex = content_sha1_hex(&data);
        let encoded_name = percent_encoding::utf8_percent_encode(file_name, NON_ALPHANUMERIC);
        let res = self
            .client
            .post(&upload.upload_url)
            .header(AUTHORIZATION, &upload.authorization_token)
            .header("X-Bz-File-Name", encoded_name.to_string())
            .header("X-Bz-Content-Sha1", sha1_hex)
            .header(reqwest::header::CONTENT_TYPE, content_type)
            // B2 demands Content-Length on EVERY upload — even a zero-byte
            // body gets `411 length_required` without it (Tier-B leg finding,
            // 2026-12-08). reqwest derives the header from a non-empty body
            // but OMITS it for an empty one; set it explicitly (same law as
            // the part upload in large_files.rs).
            .header(CONTENT_LENGTH, data.len())
            .body(data)
            .send()
            .await?;
        let res = crate::session::b2_or_err(res).await?;
        let info = res.json::<FileInfo>().await?;
        Ok(info)
    }

    /// `b2_get_file_info` — decode the full file object for one id.
    pub async fn get_file_info(&self, file_id: &str) -> Result<FileInfo, B2Error> {
        self.post_json(
            "b2_get_file_info",
            &GetFileInfoRequest {
                file_id: file_id.to_string(),
            },
        )
        .await
    }

    /// `b2_list_file_names` — current names in one bucket, newest name first.
    pub async fn list_file_names(
        &self,
        bucket_id: &str,
        params: &ListFilesParams,
    ) -> Result<ListFileNamesResponse, B2Error> {
        let body = ListFileNamesRequest {
            bucket_id: bucket_id.to_string(),
            start_file_name: params.start_file_name.clone(),
            max_file_count: params.max_file_count,
            prefix: params.prefix.clone(),
        };
        self.post_json("b2_list_file_names", &body).await
    }

    /// `b2_list_file_versions` — every version + hide markers. Two cursors.
    pub async fn list_file_versions(
        &self,
        bucket_id: &str,
        params: &ListFilesParams,
    ) -> Result<ListFileVersionsResponse, B2Error> {
        let body = ListFileVersionsRequest {
            bucket_id: bucket_id.to_string(),
            start_file_name: params.start_file_name.clone(),
            start_file_id: params.start_file_id.clone(),
            max_file_count: params.max_file_count,
            prefix: params.prefix.clone(),
        };
        self.post_json("b2_list_file_versions", &body).await
    }

    /// `b2_delete_file_version` — removes ONE version (id = version).
    /// Deleting a name entirely = delete every version, hide markers included.
    pub async fn delete_file_version(
        &self,
        file_id: &str,
        file_name: &str,
    ) -> Result<DeleteFileVersionResponse, B2Error> {
        let body = DeleteFileVersionRequest {
            file_id: file_id.to_owned(),
            file_name: file_name.to_owned(),
        };
        self.post_json("b2_delete_file_version", &body).await
    }

    /// `b2_hide_file` — soft-delete: creates a `hide` marker version that
    /// masks the name. The marker itself is a FileInfo-shaped receipt (with
    /// `action: "hide"` and its OWN fileId) and is deletable like any version.
    pub async fn hide_file(&self, bucket_id: &str, file_name: &str) -> Result<FileInfo, B2Error> {
        let body = HideFileRequest {
            bucket_id: bucket_id.to_owned(),
            file_name: file_name.to_owned(),
        };
        self.post_json("b2_hide_file", &body).await
    }

    /// `b2_copy_file` — server-side copy by source fileId into the SAME
    /// bucket under `file_name`. Returns the copy's own FileInfo. (The
    /// metadataDirective / range variants are deferred — grow-then-split.)
    pub async fn copy_file(
        &self,
        source_file_id: &str,
        file_name: &str,
    ) -> Result<FileInfo, B2Error> {
        let body = CopyFileRequest {
            source_file_id: source_file_id.to_owned(),
            file_name: file_name.to_owned(),
        };
        self.post_json("b2_copy_file", &body).await
    }
}

/// SHA1 as lowercase hex — the exact wire form B2 expects in
/// `X-Bz-Content-Sha1`. Test vector lives in the test module.
pub(crate) fn content_sha1_hex(data: &[u8]) -> String {
    hex::encode(Sha1::digest(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::download::GetDownloadAuthorizationResponse;
    use crate::types::files::{
        FileInfo, GetUploadUrlResponse, ListFileNamesResponse, ListFileVersionsResponse,
    };

    /// Shape test mirroring the LIVE upload/get_file_info wire (b2sdk
    /// simulator structure + M2 live facts): nested fileRetention, nested
    /// legalHold, explicit SSE, null contentMd5.
    #[test]
    fn file_info_shape_decodes() {
        let json = r#"{
            "fileId": "4_fake_file_id",
            "action": "upload",
            "fileName": "t007 slice2 smoke é.txt",
            "bucketId": "fake_bucket",
            "accountId": "fake_acc",
            "contentLength": 123,
            "contentSha1": "a9993e364706816aba3e25717850c26c9cd0d89d",
            "contentType": "text/plain",
            "fileInfo": { "src_last_modified_millis": "1700000000000" },
            "fileRetention": { "isClientAuthorizedToRead": true, "value": null },
            "legalHold": { "isClientAuthorizedToRead": true, "value": null },
            "serverSideEncryption": { "algorithm": "AES256", "mode": "SSE-B2" },
            "uploadTimestamp": 1700000000001,
            "contentMd5": null
        }"#;
        let info: FileInfo = serde_json::from_str(json).expect("file info shape must decode");
        assert_eq!(info.file_name, "t007 slice2 smoke é.txt");
        assert_eq!(info.upload_timestamp, 1_700_000_000_001); // ms-epoch u64
        assert!(
            info.file_retention
                .as_ref()
                .expect("retention present")
                .is_client_authorized_to_read
        ); // nested wrapper
        assert!(info.file_retention.as_ref().unwrap().value.is_none());
        assert_eq!(
            info.server_side_encryption
                .as_ref()
                .expect("sse present")
                .mode
                .as_deref(),
            Some("SSE-B2") // default arrives explicitly (M2 fact)
        );
        assert!(info.content_md5.is_none());
    }

    /// A REAL retention value must decode into the inner object — the harness
    /// struct dropped this field entirely (silent-wrong decode; now loud).
    #[test]
    fn file_retention_with_value_decodes() {
        let json = r#"{ "isClientAuthorizedToRead": true,
                         "value": { "mode": "compliance", "retainUntilTimestamp": 1790000000000 } }"#;
        let fr: crate::types::files::FileRetention =
            serde_json::from_str(json).expect("real retention must decode");
        let value = fr.value.expect("value object present");
        assert_eq!(value.mode.as_deref(), Some("compliance"));
        assert_eq!(value.retain_until_timestamp, Some(1_790_000_000_000));
    }

    #[test]
    fn get_upload_url_shape_decodes() {
        let json = r#"{
            "bucketId": "fake_bucket",
            "uploadUrl": "https://f003.backblazeb2.com/b2api/v4/b2_upload_file",
            "authorizationToken": "fake_upload_token"
        }"#;
        let res: GetUploadUrlResponse = serde_json::from_str(json).expect("shape must decode");
        assert_eq!(res.bucket_id, "fake_bucket");
    }

    #[test]
    fn list_file_names_shape_decodes() {
        let json = r#"{
            "files": [ { "fileId": "4_fake", "fileName": "a.txt", "action": "upload",
                         "bucketId": "fake_bucket", "accountId": "fake_acc",
                         "contentLength": 1, "contentSha1": "none", "contentType": "text/plain",
                         "fileInfo": {}, "uploadTimestamp": 1700000000000,
                         "fileRetention": { "isClientAuthorizedToRead": true, "value": null },
                         "legalHold": { "isClientAuthorizedToRead": true, "value": null },
                         "serverSideEncryption": { "algorithm": null, "mode": null } } ],
            "nextFileName": null
        }"#;
        let res: ListFileNamesResponse =
            serde_json::from_str(json).expect("list shape must decode");
        assert_eq!(res.files.len(), 1);
        assert_eq!(res.files[0].content_sha1, "none"); // literal string, not numeric
    }

    #[test]
    fn list_file_versions_cursors_decode() {
        let json = r#"{ "files": [], "nextFileName": "zz.txt", "nextFileId": "4_next" }"#;
        let res: ListFileVersionsResponse = serde_json::from_str(json).expect("versions shape");
        assert_eq!(res.next_file_name.as_deref(), Some("zz.txt"));
        assert_eq!(res.next_file_id.as_deref(), Some("4_next"));
    }

    #[test]
    fn delete_file_version_shape_decodes() {
        let json = r#"{ "fileId": "4_zid", "fileName": "gone.txt" }"#;
        let res: DeleteFileVersionResponse = serde_json::from_str(json).expect("delete shape");
        assert_eq!(res.file_name, "gone.txt");
    }

    /// RAW hide receipt (live capture, slice 3) carries NO retention / hold /
    /// sse objects — the Option trio absorbs receipts as-is while upload and
    /// get_file_info keep decoding the populated values.
    #[test]
    fn hide_receipt_minimal_shape_decodes() {
        let json = r#"{
            "accountId": "a", "bucketId": "b", "fileId": "4_x",
            "fileName": "n.txt", "contentLength": 0, "contentMd5": "YndD6w==",
            "contentSha1": "0000000000000000000000000000000000000000",
            "contentType": "none", "fileInfo": {}, "action": "hide",
            "uploadTimestamp": 1700000000000 }"#;
        let info: FileInfo = serde_json::from_str(json).expect("raw hide receipt must decode");
        assert_eq!(info.action.as_deref(), Some("hide"));
        assert!(info.file_retention.is_none());
        assert!(info.legal_hold.is_none());
        assert!(info.server_side_encryption.is_none());
    }

    /// get_download_authorization is EXACTLY three fields live — no
    /// expirationTimestamp (raw capture, slice 3).
    #[test]
    fn download_authorization_shape_decodes() {
        let json = r#"{ "authorizationToken": "t", "bucketId": "b", "fileNamePrefix": "p/" }"#;
        let res: GetDownloadAuthorizationResponse =
            serde_json::from_str(json).expect("dl-auth shape");
        assert_eq!(res.file_name_prefix, "p/");
    }

    /// hide/copy receipts are FileInfo-shaped on the wire — the consolidation
    /// law says one wire object = one type, so no alias structs exist.
    #[test]
    fn hide_and_copy_receipts_decode_as_file_info() {
        for action in ["hide", "copy"] {
            let json = format!(
                r#"{{ "accountId": "a", "bucketId": "b", "fileId": "4_x",
                     "fileName": "n.txt", "contentLength": 5, "contentSha1": "abc",
                     "contentType": "text/plain", "fileInfo": {{}},
                     "action": "{action}", "uploadTimestamp": 1700000000000,
                     "fileRetention": {{ "isClientAuthorizedToRead": true, "value": null }},
                     "legalHold": {{ "isClientAuthorizedToRead": true, "value": null }},
                     "serverSideEncryption": {{ "algorithm": null, "mode": null }} }}"#,
                action = action
            );
            let info: FileInfo = serde_json::from_str(&json)
                .unwrap_or_else(|e| panic!("{action} receipt must decode as FileInfo: {e}"));
            assert_eq!(info.action.as_deref(), Some(action));
        }
    }

    /// Known SHA1 vector — the exact bytes → hex the wire expects.
    #[test]
    fn sha1_vector_abc() {
        assert_eq!(
            content_sha1_hex(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }

    /// X-Bz-File-Name percent-encoding: spaces + unicode encode, and decode
    /// (what B2 does server-side) round-trips to the original.
    #[test]
    fn file_name_percent_encoding_round_trips() {
        let name = "a b/é.txt";
        let encoded = percent_encoding::utf8_percent_encode(name, NON_ALPHANUMERIC).to_string();
        assert!(!encoded.contains(' '));
        let decoded = percent_encoding::percent_decode_str(&encoded)
            .decode_utf8()
            .expect("encoded name must round-trip")
            .into_owned();
        assert_eq!(decoded, name);
    }

    /// Slice-4 live probe (`prefix` vs `namePrefix` asymmetry): crossed keys
    /// are a 400 `unknown field`. `b2_list_file_names` takes `prefix` — the
    /// request must serialize that exact key (the `namePrefix` half is pinned
    /// in tests/fixtures_decode.rs against the public params struct).
    #[test]
    fn list_file_names_request_takes_prefix_not_name_prefix() {
        let req = crate::types::files::ListFileNamesRequest {
            bucket_id: "b".into(),
            start_file_name: None,
            max_file_count: None,
            prefix: Some("p/".into()),
        };
        let json = serde_json::to_value(&req).expect("request serializes");
        assert_eq!(json["prefix"], "p/");
        assert!(
            json.get("namePrefix").is_none(),
            "crossing to namePrefix is a live 400 unknown-field error"
        );
    }
}
