//! Download-side DTOs. The download contract lives in RESPONSE headers
//! (third-host GET — next-hop law), body is raw bytes.

use std::collections::BTreeMap;

use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};

use crate::error::B2Error;

/// One downloaded file: metadata parsed from `x-bz-*` RESPONSE headers,
/// body bytes attached. The mirror of the upload path's header contract.
#[derive(Debug, Clone)]
pub struct DownloadedFile {
    pub file_id: String,
    pub file_name: String,
    pub content_type: String,
    pub content_sha1: String,
    pub upload_timestamp: Option<u64>,
    /// `x-bz-info-*` custom metadata, prefix stripped, percent-decoded
    /// (the server encodes header values, same law as `X-Bz-File-Name`).
    pub info: BTreeMap<String, String>,
    pub bytes: Vec<u8>,
}

impl DownloadedFile {
    /// Parse the header contract. Missing REQUIRED headers fail LOUDLY with
    /// `B2Error::InvalidResponse` — the whole reason that variant got its
    /// first handler in slice 3.
    pub(crate) fn build(
        headers: &reqwest::header::HeaderMap,
        bytes: Vec<u8>,
    ) -> Result<Self, B2Error> {
        let get = |name: &str| -> Option<String> {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok().map(String::from))
        };
        // Slice-3 live fact (raw header capture): B2 URL-encodes
        // `x-bz-file-name` and `x-bz-info-*` in the QUERY flavor — space
        // becomes `+` and a LITERAL `+` becomes `%2B` (live-probed), so
        // `+`→space is lossless. Decode = map `+` to `%20` first, then
        // percent-decode; embedded `%2B` survives the mapping intact.
        let decoded = |v: Option<String>| -> Option<String> {
            v.map(|s| {
                percent_decode_str(&s.replace('+', "%20"))
                    .decode_utf8_lossy()
                    .into_owned()
            })
        };
        let mut info = BTreeMap::new();
        for (name, value) in headers {
            if let Some(key) = name.as_str().strip_prefix("x-bz-info-") {
                let raw = value.to_str().unwrap_or("");
                info.insert(
                    key.to_owned(),
                    percent_decode_str(&raw.replace('+', "%20"))
                        .decode_utf8_lossy()
                        .into_owned(),
                );
            }
        }
        Ok(Self {
            file_id: get("x-bz-file-id").ok_or(B2Error::InvalidResponse {
                what: "missing x-bz-file-id header",
            })?,
            file_name: decoded(get("x-bz-file-name")).ok_or(B2Error::InvalidResponse {
                what: "missing x-bz-file-name header",
            })?,
            content_sha1: get("x-bz-content-sha1").ok_or(B2Error::InvalidResponse {
                what: "missing x-bz-content-sha1 header",
            })?,
            content_type: get("content-type").unwrap_or_default(),
            upload_timestamp: get("x-bz-upload-timestamp").and_then(|v| v.parse::<u64>().ok()),
            info,
            bytes,
        })
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GetDownloadAuthorizationRequest {
    pub bucket_id: String,
    pub file_name_prefix: String,
    pub valid_duration_in_seconds: u32,
}

/// The `b2_get_download_authorization` response. With this token, downloads
/// under `file_name_prefix` work WITHOUT the session token for a limited
/// time — the basis of T019 share links.
///
/// Slice-3 live fact: the response is EXACTLY three fields — there is NO
/// `expirationTimestamp` on the wire (the doc-scrape-era Optional field is
/// gone; if a future server adds it back, serde ignores unknown fields).
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GetDownloadAuthorizationResponse {
    pub authorization_token: String,
    pub bucket_id: String,
    pub file_name_prefix: String,
}
