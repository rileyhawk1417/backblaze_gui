//! Downloads — the THIRD host family (`downloadUrl`).
//!
//! Contract differences from the api-host calls, all verified in T004:
//! - metadata rides RESPONSE headers (`x-bz-file-id`, `x-bz-file-name`
//!   percent-encoded, `x-bz-content-sha1`, `x-bz-upload-timestamp`,
//!   `x-bz-info-*`), body is raw bytes;
//! - missing required headers are a contract violation →
//!   `B2Error::InvalidResponse` (the variant's first handler);
//! - `download_file_by_id` uses the SESSION token (private bucket);
//!   `get_download_authorization` issues prefix-scoped, time-boxed tokens
//!   for token-less downloads (share links, T019).

use reqwest::header::AUTHORIZATION;

use crate::error::B2Error;
use crate::session::{B2Session, BACK_BLAZE_API_VERSION};
use crate::types::download::{
    DownloadedFile, GetDownloadAuthorizationRequest, GetDownloadAuthorizationResponse,
};

impl B2Session {
    /// `b2_get_download_authorization`.
    pub async fn get_download_authorization(
        &self,
        bucket_id: &str,
        file_name_prefix: &str,
        valid_duration_in_seconds: u32,
    ) -> Result<GetDownloadAuthorizationResponse, B2Error> {
        let body = GetDownloadAuthorizationRequest {
            bucket_id: bucket_id.to_owned(),
            file_name_prefix: file_name_prefix.to_owned(),
            valid_duration_in_seconds,
        };
        self.post_json("b2_get_download_authorization", &body).await
    }

    /// `b2_download_file_by_id` — GET on the download host with the session
    /// token. Rate-limit retries are NOT bundled here yet (GET path lacks
    /// `post_json`'s loop; same answer lands with the transfer engine).
    pub async fn download_file_by_id(&self, file_id: &str) -> Result<DownloadedFile, B2Error> {
        // In-memory lock snapshots via the existing accessors; no lock held
        // across the network await.
        let download_url = self.storage_api().await.download_url;
        let token = self.authorization_token().await;
        let url = format!(
            "{download_url}/b2api/{BACK_BLAZE_API_VERSION}/b2_download_file_by_id?fileId={file_id}"
        );
        let res = self
            .client
            .get(url)
            .header(AUTHORIZATION, token)
            .send()
            .await?;
        let res = crate::session::b2_or_err(res).await?;
        // Custody law: headers() borrows, bytes() consumes — clone the map
        // out first.
        let headers = res.headers().clone();
        let bytes = res.bytes().await?;
        DownloadedFile::build(&headers, bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use crate::error::B2Error;
    use crate::types::download::DownloadedFile;
    use reqwest::header::{HeaderMap, HeaderValue};

    fn headers_from(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (k, v) in pairs {
            map.insert(
                reqwest::header::HeaderName::from_bytes(k.as_bytes()).expect("header name"),
                HeaderValue::from_str(v).expect("header value"),
            );
        }
        map
    }

    /// Mirrors the b2sdk-simulated + T004-captured download headers; the
    /// live-probed QUERY-flavor encoding decodes exactly (space→+, literal
    /// +→%2B, non-ASCII→%XX, ~ verbatim).
    #[test]
    fn downloaded_file_builds_from_headers() {
        let map = headers_from(&[
            ("x-bz-file-id", "4_zfile"),
            ("x-bz-file-name", "t007+plus%2Bprobe+%C3%A9%26~.txt"),
            ("x-bz-content-sha1", "abc123"),
            ("x-bz-upload-timestamp", "1700000000000"),
            ("x-bz-info-owner", "me%20myself"),
            ("content-type", "text/plain"),
        ]);
        let f = DownloadedFile::build(&map, b"body".to_vec()).expect("headers shape");
        assert_eq!(f.file_name, "t007 plus+probe é&~.txt");
        assert_eq!(f.info.get("owner").map(String::as_str), Some("me myself"));
        assert_eq!(f.upload_timestamp, Some(1_700_000_000_000));
        assert_eq!(f.bytes, b"body");
    }

    /// Missing required header = contract violation → InvalidResponse, the
    /// variant's first real handler.
    #[test]
    fn missing_required_header_is_invalid_response() {
        let map = headers_from(&[("x-bz-file-id", "4_zfile")]);
        match DownloadedFile::build(&map, Vec::new()) {
            Err(B2Error::InvalidResponse { what }) => {
                assert!(what.contains("x-bz-file-name"), "got: {what}");
            }
            other => panic!("expected InvalidResponse, got {other:?}"),
        }
    }
}
