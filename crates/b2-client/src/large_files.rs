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

use std::sync::Arc;

use bytes::Bytes;
use reqwest::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE};

use crate::error::B2Error;
use crate::files::content_sha1_hex;
use crate::session::{B2Session, b2_or_err};
use crate::types::files::FileInfo;
use crate::types::large_file::{
    CancelLargeFileRequest, CancelLargeFileResponse, CopyPartRequest, FinishLargeFileRequest,
    GetUploadPartUrlRequest, GetUploadPartUrlResponse, ListPartsParams, ListPartsRequest,
    ListPartsResponse, ListUnfinishedFilesParams, ListUnfinishedLargeFilesRequest,
    ListUnfinishedLargeFilesResponse, StartLargeFileRequest, UploadPartReceipt,
};

/// B2 caps a large file at 10,000 parts (b2_upload_part docs). Plan-level
/// guard, not a wire contract — the server rejects part #10,001 regardless.
pub const MAX_PART_COUNT: u32 = 10_000;

/// Bytes handed to the socket per intra-part progress tick in
/// [`B2Session::upload_part_streaming`].
pub const UPLOAD_PART_STREAM_CHUNK: usize = 4 * 1024 * 1024;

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
        self.upload_part_streaming(
            part_url,
            upload_auth_token,
            part_number,
            bytes,
            bytes.len(),
            None,
        )
        .await
    }

    /// `b2_upload_part` — streaming variant. Same wire contract as
    /// [`B2Session::upload_part`]: one part to one `uploadPartUrl`, SHA1 over
    /// the WHOLE part (computed here before streaming), `Content-Length`
    /// declared up front. The body is sent as `chunk_size`-byte slices of one
    /// in-memory copy; each slice handed to the socket fires `on_progress`
    /// with the PART-LOCAL cumulative byte count, so the caller gains
    /// intra-part progress without a second body copy.
    ///
    /// The explicit `Content-Length` is load-bearing: a streamed reqwest body
    /// carries no size hint and reqwest only sets the header when the body
    /// can report a length (its own `multipart()` pairs a streamed body with
    /// a manual header the same way). B2 — and our mock's exact-length
    /// body reader — require the header.
    pub async fn upload_part_streaming(
        &self,
        part_url: &str,
        upload_auth_token: &str,
        part_number: u32,
        bytes: &[u8],
        chunk_size: usize,
        on_progress: Option<Arc<dyn Fn(u64) + Send + Sync>>,
    ) -> Result<UploadPartReceipt, B2Error> {
        let total_len = bytes.len();
        let chunk_size = chunk_size.max(1);
        let sha1_hex = content_sha1_hex(bytes);
        let full = Bytes::copy_from_slice(bytes);

        // Part-local cumulative progress: chunk i reports `start + chunk_len`
        // as it is handed to the socket (the last chunk is short, so the
        // reported count lands exactly on the part length). Fired on the
        // sender side of ONE body copy; a transport failure after a tick is
        // at most one chunk late.
        let stream = futures_util::stream::unfold(
            (0usize, full, on_progress),
            move |(index, full, on_progress)| async move {
                let start = index * chunk_size;
                if start >= full.len() {
                    return None;
                }
                let end = (start + chunk_size).min(full.len());
                let chunk = full.slice(start..end);
                if let Some(report) = &on_progress {
                    report((start + chunk.len()) as u64);
                }
                Some((
                    Ok::<Bytes, std::io::Error>(chunk),
                    (index + 1, full, on_progress),
                ))
            },
        );

        let res = self
            .client
            .post(part_url)
            .header(AUTHORIZATION, upload_auth_token)
            .header("X-Bz-Part-Number", part_number)
            .header("X-Bz-Content-Sha1", sha1_hex)
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_LENGTH, total_len)
            .body(reqwest::Body::wrap_stream(stream))
            .send()
            .await?;
        let res = b2_or_err(res).await?;
        let receipt = res.json::<UploadPartReceipt>().await?;
        Ok(receipt)
    }

    /// `b2_copy_part` (v4) — server-side copy of ONE source range into one
    /// part of a started large file. No bytes cross the engine: the request
    /// names the source version's file id, the destination large file's id,
    /// and the contiguous part number; this method carves
    /// `source_offset..source_offset+source_len` (half-open here, sent as
    /// the inclusive wire form `bytes=<start>-<end>`).
    ///
    /// Doc facts baked in (2026-12-06, apidocs v4): request is
    /// `{sourceFileId, largeFileId, partNumber, range?}` — the response is
    /// the same receipt shape as an uploaded part ({fileId, partNumber,
    /// contentLength, contentSha1, ...}), so [`UploadPartReceipt`] is
    /// reused. The destination content type and encryption were already
    /// fixed by `b2_start_large_file`; the doc states no numeric cap on a
    /// copied range (partNumber ≤ 10000 is the only wired limit) — a range
    /// past the source's end is the server's own `416
    /// range_not_satisfiable`, and a source beyond the server-side ~5 GB
    /// single-call copy limit surfaces as `400 source_too_large`.
    pub async fn copy_part(
        &self,
        source_file_id: &str,
        large_file_id: &str,
        part_number: u32,
        source_offset: u64,
        source_len: u64,
    ) -> Result<UploadPartReceipt, B2Error> {
        debug_assert!(source_len > 0, "copy_part: an empty range is a plan bug");
        self.post_json(
            "b2_copy_part",
            &CopyPartRequest {
                source_file_id: source_file_id.to_string(),
                large_file_id: large_file_id.to_string(),
                part_number,
                range: Some(format!(
                    "bytes={}-{}",
                    source_offset,
                    source_offset + source_len - 1
                )),
            },
        )
        .await
    }

    /// `b2_list_parts` — every part uploaded so far for an unfinished large
    /// file, one page (at most 1000 parts). `nextPartNumber` (in the response)
    /// feeds `start_part_number` on the next call — or just use
    /// [`B2Session::list_parts_all`], which pages for you and sorts ascending.
    pub async fn list_parts(
        &self,
        file_id: &str,
        params: &ListPartsParams,
    ) -> Result<ListPartsResponse, B2Error> {
        self.post_json(
            "b2_list_parts",
            &ListPartsRequest {
                file_id: file_id.to_string(),
                params: params.clone(),
            },
        )
        .await
    }

    /// Every uploaded part, every page, ascending by part number — the shape
    /// `finish_large_file` wants (`partSha1Array` must be in part order).
    /// Use this for resume flows; plain [`B2Session::list_parts`] when a
    /// caller wants to page itself (the T010 engine, likely).
    ///
    /// Loop cap: 10 pages × 1000 parts covers the 10,000-part wire cap with
    /// slack; hitting it means the server pagination is not terminating, so
    /// it surfaces as `InvalidResponse` instead of a truncated, lying result.
    pub async fn list_parts_all(&self, file_id: &str) -> Result<Vec<UploadPartReceipt>, B2Error> {
        let mut params = ListPartsParams::default();
        let mut all = Vec::new();
        for _ in 0..10 {
            let page: ListPartsResponse = self.list_parts(file_id, &params).await?;
            all.extend(page.parts);
            match page.next_part_number {
                Some(next) => params.start_part_number = Some(next),
                None => {
                    all.sort_by_key(|p| p.part_number);
                    return Ok(all);
                }
            }
        }
        Err(B2Error::InvalidResponse {
            what: "b2_list_parts pagination did not terminate within the 10,000-part wire cap",
        })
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

    /// Every unfinished large file in one bucket, every page — the reconcile
    /// input (T011 slice 2). Walks BOTH pagination keys: live v4 pages carry
    /// `nextFileId` and `nextFileName`, and the response law is that EITHER
    /// key may be non-null mid-listing — the walk advances with whichever
    /// arrived and stops only when both are null. Single-page callers keep
    /// `list_unfinished_large_files`.
    ///
    /// No `maxFileCount` override: the default page size is honored (the
    /// walk is correct at any page size). Loop cap 100 — the bucket wire cap
    /// is 10,000 unfinished large files and the default page is 100, so a
    /// healthy walk never needs more; past it, pagination is not terminating
    /// and the call fails loud (same law as `list_parts_all`).
    pub async fn list_unfinished_files_all(
        &self,
        bucket_id: &str,
    ) -> Result<Vec<FileInfo>, B2Error> {
        let mut params = ListUnfinishedFilesParams::default();
        let mut all = Vec::new();
        for _ in 0..100 {
            let page = self.list_unfinished_large_files(bucket_id, &params).await?;
            all.extend(page.files);
            match (page.next_file_id, page.next_file_name) {
                (Some(id), Some(name)) => {
                    params.start_file_id = Some(id);
                    params.start_file_name = Some(name);
                }
                (Some(id), None) => params.start_file_id = Some(id),
                (None, Some(name)) => params.start_file_name = Some(name),
                (None, None) => return Ok(all),
            }
        }
        Err(B2Error::InvalidResponse {
            what: "b2_list_unfinished_large_files pagination exceeded the 10,000 unfinished-file bucket cap",
        })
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

// ---------------------------------------------------------------------------
// Pure policy layer — no HTTP, no session. The T010 engine consumes these.
// ---------------------------------------------------------------------------

/// One planned segment of a large file: 1-based part number, its offset into
/// the source stream, and its length in bytes. Filling layout: every part is
/// exactly `recommended_part_size` except the last, which is the remainder
/// (any size ≥ 1 — the wire allows a tiny last part, live-proven at T004 with
/// a 1KB last part).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartPlan {
    pub part_number: u32,
    pub offset: u64,
    pub len: u64,
}

/// Planning failures are caller-input errors, not B2 errors — a separate
/// enum so `B2Error` stays the HTTP/domain taxonomy (one enum, v0, no
/// explosion at the boundary it doesn't own).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LargePlanError {
    /// The file fits in at most one part: the small-file path (`upload_file`)
    /// covers it — the large path REQUIRES ≥ 2 parts (live-proven 400).
    #[error(
        "content_length {content_length} fits one part (≤ recommended {recommended}); use the small-file path — finish requires ≥2 parts"
    )]
    TooSmall {
        content_length: u64,
        recommended: u64,
    },
    /// `content_length / part_size` would exceed the 10,000-part wire cap.
    #[error("plan needs {count} parts; the wire caps a large file at {max}")]
    TooManyParts { count: usize, max: usize },
    /// Caller passed sizes that can't form a legal plan (middle parts must
    /// be ≥ the account's absoluteMinimumPartSize).
    #[error("recommended_part_size {recommended} < absolute_minimum_part_size {minimum}")]
    RecommendedBelowMinimum { recommended: u64, minimum: u32 },
    /// Receipts don't form the contiguous 1..=n sequence `finish` requires.
    #[error(
        "part receipts are not a contiguous 1..={seen_max} sequence (gap, duplicate, or unordered wire answer)"
    )]
    PartSequenceBroken { seen_max: u32 },
    /// Single-part finish — B2 rejects with 400; caught before the call.
    #[error(
        "only {count} part present; finish requires ≥2 — the upload did not progress as planned"
    )]
    TooFewParts { count: usize },
}

/// Split `content_length` into the v0 filling layout: parts of exactly
/// `recommended_part_size`, last part = remainder, contiguous part numbers
/// from 1. Pass `absolute_minimum_part_size` / `recommended_part_size`
/// straight from the session's `AuthAccount`.
///
/// T010 note: if the engine ever wants max-parallelism even splits instead
/// (same count, smaller parts), that's a plan-shape change HERE, not a wire
/// change — revisit then.
pub fn plan_large_parts(
    content_length: u64,
    minimum_part_size: u32,
    recommended_part_size: u64,
) -> Result<Vec<PartPlan>, LargePlanError> {
    if recommended_part_size < minimum_part_size as u64 {
        return Err(LargePlanError::RecommendedBelowMinimum {
            recommended: recommended_part_size,
            minimum: minimum_part_size,
        });
    }
    if content_length <= recommended_part_size {
        return Err(LargePlanError::TooSmall {
            content_length,
            recommended: recommended_part_size,
        });
    }
    let count = content_length.div_ceil(recommended_part_size);
    if count > MAX_PART_COUNT as u64 {
        return Err(LargePlanError::TooManyParts {
            count: count as usize,
            max: MAX_PART_COUNT as usize,
        });
    }
    let mut plans = Vec::with_capacity(count as usize);
    let mut offset = 0;
    for part_number in 1..=count {
        let len = recommended_part_size.min(content_length - offset);
        plans.push(PartPlan {
            part_number: part_number as u32,
            offset,
            len,
        });
        offset += len;
    }
    Ok(plans)
}

/// The `partSha1Array` for `finish_large_file`, from whatever receipts you
/// hold — sorted ascending by part number, then checked for the contiguous
/// 1..=n sequence with no gaps or duplicates (feed it `list_parts_all`
/// output, or receipts you collected while uploading; both work). Single-part
/// finishes are rejected here instead of as a live 400.
pub fn finish_sha1_array(receipts: &[UploadPartReceipt]) -> Result<Vec<String>, LargePlanError> {
    if receipts.len() < 2 {
        return Err(LargePlanError::TooFewParts {
            count: receipts.len(),
        });
    }
    let mut ordered: Vec<&UploadPartReceipt> = receipts.iter().collect();
    ordered.sort_by_key(|r| r.part_number);
    let seen_max = ordered
        .last()
        .map(|r| r.part_number)
        .expect("len ≥ 2 checked above");
    for (idx, receipt) in ordered.iter().enumerate() {
        if receipt.part_number != idx as u32 + 1 {
            return Err(LargePlanError::PartSequenceBroken { seen_max });
        }
    }
    Ok(ordered
        .into_iter()
        .map(|r| r.content_sha1.clone())
        .collect())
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

    // ----- planning: v0 filling layout -------------------------------

    const MIN: u32 = 5_000_000;
    const REC: u64 = 100_000_000; // live M1 account values

    #[test]
    fn plan_rejects_small_files_with_the_small_path_alternative() {
        for len in [0, 1, REC - 1, REC] {
            let err = plan_large_parts(len, MIN, REC).expect_err("≤ one part must be TooSmall");
            assert_eq!(
                err,
                LargePlanError::TooSmall {
                    content_length: len,
                    recommended: REC
                }
            );
        }
    }

    #[test]
    fn plan_boundary_one_byte_over_starts_two_parts() {
        let plans = plan_large_parts(REC + 1, MIN, REC).expect("rec+1 plans");
        assert_eq!(plans.len(), 2);
        assert_eq!(
            plans[0],
            PartPlan {
                part_number: 1,
                offset: 0,
                len: REC
            }
        );
        assert_eq!(
            plans[1],
            PartPlan {
                part_number: 2,
                offset: REC,
                len: 1
            }
        );
    }

    #[test]
    fn plan_fill_remainder_layout_and_totals_are_consistent() {
        let plans = plan_large_parts(REC * 2 + (MIN as u64), MIN, REC).expect("plan");
        assert_eq!(plans.len(), 3);
        assert_eq!(plans[2].len, MIN as u64); // remainder rides the last part
        let total: u64 = plans.iter().map(|p| p.len).sum();
        assert_eq!(total, REC * 2 + MIN as u64);
        assert_eq!(
            plans.last().map(|p| p.part_number),
            Some(plans.len() as u32)
        );
        for pair in plans.windows(2) {
            assert_eq!(
                pair[1].offset,
                pair[0].offset + pair[0].len,
                "offsets are contiguous"
            );
            assert_eq!(pair[1].part_number, pair[0].part_number + 1);
        }
    }

    #[test]
    fn plan_exact_multiple_has_no_undersized_last_part() {
        let plans = plan_large_parts(REC * 3, MIN, REC).expect("plan");
        assert_eq!(plans.len(), 3, "div_ceil must not add an empty last part");
        assert!(plans.iter().all(|p| p.len == REC));
    }

    #[test]
    fn plan_rejects_oversized_part_counts() {
        // min-sized parts over the 10,000 cap: 5MB × 10,001 = too many.
        let len = 5_000_000_u64 * (MAX_PART_COUNT as u64 + 1);
        let err = plan_large_parts(len, MIN, MIN as u64)
            .expect_err("past the wire cap must be TooManyParts");
        assert_eq!(
            err,
            LargePlanError::TooManyParts {
                count: MAX_PART_COUNT as usize + 1,
                max: MAX_PART_COUNT as usize
            }
        );
    }

    #[test]
    fn plan_rejects_recommended_below_minimum() {
        let err = plan_large_parts(REC * 2, MIN, (MIN as u64) - 1).expect_err("tiny rec");
        assert_eq!(
            err,
            LargePlanError::RecommendedBelowMinimum {
                recommended: (MIN as u64) - 1,
                minimum: MIN
            }
        );
    }

    // ----- finish_sha1_array: resume-order policy ---------------------

    fn receipt(n: u32, sha1: &str) -> UploadPartReceipt {
        serde_json::from_value(serde_json::json!({
            "fileId": "(redacted)",
            "partNumber": n,
            "contentLength": n as u64 * 10,
            "contentSha1": sha1,
            "contentMd5": null,
            "b2Checksum": null,
            "serverSideEncryption": {"algorithm": "AES256", "mode": "SSE-B2"},
            "uploadTimestamp": 1
        }))
        .expect("synthetic receipt decodes (8-key wire shape)")
    }

    #[test]
    fn finish_array_sorts_newest_first_pages_into_part_order() {
        // list_parts answers arrive newest-first; the helper reorders loudly.
        let receipts = vec![receipt(2, "bbbb"), receipt(1, "aaaa")];
        let arr = finish_sha1_array(&receipts).expect("contiguous 1..2");
        assert_eq!(arr, vec!["aaaa".to_string(), "bbbb".to_string()]);
    }

    #[test]
    fn finish_array_rejects_single_part_and_sequence_gaps() {
        assert_eq!(
            finish_sha1_array(&[receipt(1, "aaaa")]),
            Err(LargePlanError::TooFewParts { count: 1 })
        );
        let gapped = vec![receipt(1, "aaaa"), receipt(3, "cccc")];
        assert_eq!(
            finish_sha1_array(&gapped),
            Err(LargePlanError::PartSequenceBroken { seen_max: 3 })
        );
        let duped = vec![receipt(1, "aaaa"), receipt(1, "aaaa-copy")];
        assert!(
            finish_sha1_array(&duped).is_err(),
            "duplicate part numbers break 1..=n"
        );
    }
}
