//! Slice-5 fixture-decode suite (integration, `b2_client` public surface
//! only): every locked fixture in `crates/harness/fixtures/` decodes through
//! the DTO it stands for. The seam is the same one T028 uses — these are the
//! agent-half of the fixture-test work; T028 stays the user's author-blind
//! suite on top.
//!
//! Custody laws pinned here:
//! - redacted identifiers decode as `"(redacted)"` strings (capture-time
//!   redaction must not break decoding),
//! - verbatim values (sha1s, sizes, ms timestamps, error bodies) survive
//!   round-trips,
//! - the six M2 TYPED ECHOES carry the old harness's flat `fileRetention`
//!   shape, which the required-bool law rejects LOUDLY — the RAW wire form
//!   comes from the batch-4 captures and decodes cleanly,
//! - hide receipts omit the retention/hold/SSE trio (all three `Option`
//!   decode to `None`).

use b2_client::types::download::GetDownloadAuthorizationResponse;
use b2_client::types::files::{FileInfo, GetUploadUrlResponse, ListFileNamesResponse};
use b2_client::types::large_file::{
    CancelLargeFileResponse, GetUploadPartUrlResponse, ListPartsResponse,
    ListUnfinishedLargeFilesResponse, UploadPartReceipt,
};
use serde_json::Value;

fn fixture_value(fixture: &str) -> Value {
    let path = format!(
        "{}/../harness/fixtures/{fixture}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let raw = std::fs::read_to_string(&path).expect("locked fixture exists");
    serde_json::from_str(&raw).expect("fixture is JSON")
}

fn response_of(fixture: &str) -> Value {
    fixture_value(fixture)["response"].clone()
}

/// The RAW wire `fileRetention` shape, lifted from the batch-4 start capture —
/// used only to patch TYPED ECHOES in memory (fixtures stay locked).
fn raw_capture_retention() -> Value {
    fixture_value("start_large_file_success")["response"]["fileRetention"].clone()
}

/// Typed-echo fixtures decode LOUDLY-fail on their flat fileRetention —
/// pinned proof that the required-bool law fires on mis-shaped wire data
/// instead of silently accepting it.
fn decode_upload_receipt_expect_echo_rejection(fixture: &str) -> FileInfo {
    let resp = response_of(fixture);
    let err = serde_json::from_value::<FileInfo>(resp.clone())
        .expect_err("typed-echo fileRetention must fail loudly");
    assert!(
        err.to_string().contains("isClientAuthorizedToRead"),
        "rejection should point at the required bool, got: {err}"
    );
    let mut patched = resp.clone();
    patched["fileRetention"] = raw_capture_retention();
    serde_json::from_value::<FileInfo>(patched).expect("RAW-retention form decodes")
}

#[test]
fn upload_credentials_decode_with_echoed_fileid_ignored() {
    let v = response_of("get_upload_url_success");
    let up: GetUploadUrlResponse =
        serde_json::from_value(v).expect("3 field response decodes (4th echoed key ignored)");
    assert_eq!(up.bucket_id, "(redacted)");
    assert_eq!(up.upload_url, "(redacted)");
    assert_eq!(up.authorization_token, "(redacted)");
}

#[test]
fn upload_receipt_and_get_file_info_decode_with_raw_retention() {
    for fixture in ["upload_file_success", "get_file_info_success"] {
        let info = decode_upload_receipt_expect_echo_rejection(fixture);
        assert_eq!(info.file_name, "Cargo.toml");
        assert_eq!(info.action.as_deref(), Some("upload"));
        assert_eq!(info.file_id, "(redacted)");
        assert_eq!(info.bucket_id.as_deref(), Some("(redacted)"));
        assert_eq!(info.content_length, 313);
        assert_eq!(
            info.content_sha1,
            "2c8ec14df9ad2203b31cac06b187fe5a66c7bae9"
        );
        assert_eq!(
            info.content_md5.as_deref(),
            Some("e592b224541ac325b044da19d5cca03c")
        );
        assert_eq!(info.upload_timestamp, 1_796_161_032_377);
        let sse = info
            .server_side_encryption
            .expect("upload receipt carries SSE");
        assert_eq!(sse.algorithm.as_deref(), Some("AES256"));
        assert!(info.file_retention.is_some());
        assert!(info.legal_hold.is_some());
    }
}

#[test]
fn hide_receipt_trio_absent_decodes_to_none() {
    let v = response_of("hide_file_success");
    let info: FileInfo = serde_json::from_value(v).expect("hide receipt (trio omitted) decodes");
    assert_eq!(info.action.as_deref(), Some("hide"));
    assert_eq!(info.content_length, 0);
    assert_eq!(
        info.content_sha1,
        "da39a3ee5e6b4b0d3255bfef95601890afd80709"
    );
    assert_eq!(
        info.content_md5.as_deref(),
        Some("d41d8cd98f00b204e9800998ecf8427e")
    );
    assert_eq!(
        info.file_name, "t007 slice3 smoke é 1796202321164.txt",
        "é rides verbatim through capture + decode"
    );
    assert!(
        info.file_retention.is_none()
            && info.legal_hold.is_none()
            && info.server_side_encryption.is_none(),
        "hide omits the trio — Option decode law"
    );
}

#[test]
fn start_and_finish_raw_captures_decode_with_full_wrapper() {
    for fixture in [
        "start_large_file_success",
        "finish_large_file_full_file_info",
    ] {
        let v = response_of(fixture);
        let info: FileInfo = serde_json::from_value(v).expect("RAW capture decodes");
        assert_eq!(info.content_sha1, "none", "large-file assembled sha1 law");
        assert!(
            info.content_md5.is_none(),
            "start/finish carry contentMd5: null"
        );
        assert_eq!(
            info.file_info.get("purpose").map(String::as_str),
            Some("t007 slice4 shape probe")
        );
        let ret = info.file_retention.expect("RAW form carries the wrapper");
        assert!(ret.is_client_authorized_to_read);
        let inner = ret
            .value
            .expect("wrapper's value object is present (null-mode retention)");
        assert!(inner.mode.is_none() && inner.retain_until_timestamp.is_none());
        let hold = info.legal_hold.expect("RAW form carries the wrapper");
        assert!(hold.is_client_authorized_to_read && hold.value.is_none());
    }
}

#[test]
fn upload_part_receipt_is_own_dto() {
    let v = response_of("upload_part_success");
    let part: UploadPartReceipt = serde_json::from_value(v).expect("8-key part receipt decodes");
    assert_eq!(part.part_number, 1);
    assert_eq!(part.content_length, 5_000_000);
    assert_eq!(
        part.content_sha1,
        "33cd638ed1299b90830f51dfa7821da5e4cd21cd"
    );
    assert!(
        part.content_md5.is_some(),
        "live v4 sends a real base64 md5"
    );
    assert!(part.b2_checksum.is_none(), "null on the SHA1-only path");
    assert_eq!(part.file_id, "(redacted)");
}

#[test]
fn list_parts_shapes_and_small_last_part() {
    let v = response_of("list_parts_success");
    let res: ListPartsResponse = serde_json::from_value(v).expect("list_parts decodes");
    assert_eq!(res.parts.len(), 2);
    assert_eq!(res.parts[0].content_length, 5_000_000);
    assert_eq!(res.parts[1].content_length, 1_024, "last part may be small");
    assert!(
        res.next_part_number.is_none(),
        "all parts returned, no cursor"
    );
}

#[test]
fn part_url_credentials_exact_shape() {
    let v = response_of("get_upload_part_url_success");
    let up: GetUploadPartUrlResponse = serde_json::from_value(v).expect("3 fields decode");
    assert_eq!(up.file_id, "(redacted)");
    assert_eq!(up.upload_url, "(redacted)");
    assert_eq!(up.authorization_token, "(redacted)");
}

#[test]
fn cancel_receipt_exactly_four_fields() {
    let v = response_of("cancel_large_file_success");
    let res: CancelLargeFileResponse = serde_json::from_value(v).expect("4 fields decode");
    assert_eq!(res.file_name, "t007 slice4 probe2 1796205866595.bin");
    assert_eq!(res.file_id, "(redacted)");
    assert_eq!(res.bucket_id, "(redacted)");
    assert_eq!(res.account_id, "(redacted)");
}

#[test]
fn unfinished_listing_carries_both_next_keys() {
    let v = response_of("list_unfinished_large_files_success");
    let res: ListUnfinishedLargeFilesResponse = serde_json::from_value(v).expect("decodes");
    assert_eq!(res.files.len(), 1);
    assert_eq!(res.files[0].action.as_deref(), Some("start"));
    assert_eq!(
        res.files[0].file_name,
        "t007 slice4 probe2 1796205866595.bin"
    );
    assert!(res.next_file_id.is_none() && res.next_file_name.is_none());
}

#[test]
fn download_authorization_is_exactly_three_fields() {
    let v = response_of("get_download_authorization_success");
    let res: GetDownloadAuthorizationResponse = serde_json::from_value(v).expect("decodes");
    assert_eq!(res.file_name_prefix, "t007");
    assert_eq!(res.bucket_id, "(redacted)");
    assert_eq!(res.authorization_token, "(redacted)");
}

#[test]
fn error_fixture_matches_b2_error_envelope() {
    let v = response_of("finish_large_file_fewer_than_2_parts.error");
    // Mirror of the crate's wire error shape ({status, code, message}) — the
    // real `B2ApiError` is pub(crate), so the public assertion is structural.
    #[derive(serde::Deserialize)]
    struct WireError {
        status: u16,
        code: String,
        message: String,
    }
    let err: WireError = serde_json::from_value(v).expect("error body is the envelope shape");
    assert_eq!(err.status, 400);
    assert_eq!(err.code, "bad_request");
    assert_eq!(err.message, "large files must have at least 2 parts");
}

#[test]
fn finish_large_file_success_carries_the_calls_nested_receipt() {
    let v = fixture_value("finish_large_file_success");
    // Structure law for this M2 fixture: the receipt nests under
    // `calls.<call>.response`, and the note carries the live discoveries.
    let resp = &v["calls"]["b2_finish_large_file"]["response"];
    assert!(resp.is_object(), "receipt present under calls.*.response");
    let note = v["note"].as_str().expect("variant carries its note");
    assert!(
        note.contains(">=2 parts"),
        "the ≥2-parts law lives in the note"
    );
    // The nested receipt decodes as FileInfo through the public surface
    // (typed-echo custody, but with the CORRECT nested retention form).
    let info: FileInfo = serde_json::from_value(resp.clone()).expect("receipt decodes");
    assert_eq!(info.content_sha1, "none", "assembled large-file sha1 law");
    assert_eq!(info.file_name, "finish-null-test-1795962847.bin");
    assert_eq!(info.content_length, 5_001_024);
    assert_eq!(info.upload_timestamp, 1_795_962_847_505);
}

#[test]
fn download_header_capture_preserves_query_flavor_verbatim() {
    // The RAW batch-3 capture: response headers as verbatim lines.
    let v = fixture_value("download_headers_plus_encoding_success");
    let headers = v["headers"]
        .as_array()
        .expect("RAW capture law: headers lines");
    let pick = |prefix: &str| {
        headers
            .iter()
            .find_map(|l| l.as_str()?.strip_prefix(prefix).map(String::from))
            .unwrap_or_else(|| panic!("capture carries {prefix}"))
    };
    let name = pick("x-bz-file-name: ");
    let sha1 = pick("x-bz-content-sha1: ");
    assert_eq!(sha1.len(), 40, "verbatim sha1 travels in the header");
    assert!(
        name.contains('+'),
        "the capture preserves the server's `+`-for-space encoding: {name}"
    );
    // The M2 typed echo folds the header values into a response object.
    let m2 = fixture_value("download_file_by_id_headers_success")["response"].clone();
    assert_eq!(m2["fileName"].as_str(), Some("Cargo.toml"));
    assert_eq!(
        m2["contentSha1"].as_str(),
        Some("2c8ec14df9ad2203b31cac06b187fe5a66c7bae9")
    );
}

/// The `namePrefix` half of the `prefix`/`namePrefix` asymmetry probed live in
/// slice 4 — the client's param struct serializes the right key. (The files-side
/// `prefix` half is pinned in-crate in `files.rs`, against the pub(crate)
/// request struct.)
#[test]
fn list_param_key_asymmetry_is_wired_correctly() {
    let large_params = b2_client::types::large_file::ListUnfinishedFilesParams {
        name_prefix: Some("p/".into()),
        ..Default::default()
    };
    let large_json =
        serde_json::to_value(&large_params).expect("params serialize (derive Serialize)");
    assert_eq!(
        large_json["namePrefix"], "p/",
        "b2_list_unfinished_large_files takes namePrefix, NOT prefix"
    );
}

/// The list responses themselves decode from the same public surface T028
/// exercises (typed echoes for these two families — no retention involved, so
/// they decode as captured).
#[test]
fn list_file_names_shape_decodes() {
    // No list_file_names fixture was captured in M2; this guards the T028
    // decode path with the exact shape the contract doc records.
    let json = r#"{
        "files": [{"accountId": "(redacted)", "action": "upload", "bucketId": "(redacted)",
                   "contentLength": 313, "contentMd5": null, "contentSha1": "2c8ec14df9ad2203b31cac06b187fe5a66c7bae9",
                   "contentType": "application/octet-stream", "fileId": "(redacted)", "fileInfo": {},
                   "fileRetention": {"isClientAuthorizedToRead": true, "value": {"mode": null, "retainUntilTimestamp": null}},
                   "fileName": "Cargo.toml", "legalHold": {"isClientAuthorizedToRead": true, "value": null},
                   "serverSideEncryption": {"algorithm": "AES256", "mode": "SSE-B2"}, "uploadTimestamp": 1796161032377}],
        "nextFileName": null
    }"#;
    let res: ListFileNamesResponse = serde_json::from_str(json).expect("shape decodes");
    assert_eq!(res.files.len(), 1);
    assert!(res.next_file_name.is_none());
}

// ---------------------------------------------------------------------------
// Batch 5 (T008 slice 2, capture 2026-12-02): 100MB-part receipt, 105MB
// finish receipt, checksum-mismatch error. Calls-nested custody like the
// other live captures.
// ---------------------------------------------------------------------------

#[test]
fn upload_part_100mb_recept_decodes_verbatim() {
    let v = fixture_value("upload_part_100mb_success");
    let resp = &v["calls"]["b2_upload_part"]["response"];
    let r: UploadPartReceipt = serde_json::from_value(resp.clone()).expect("receipt decodes");
    assert_eq!(r.part_number, 1);
    assert_eq!(
        r.content_length, 100_000_000,
        "full recommendedPartSize part"
    );
    assert_eq!(
        r.content_sha1, "59fed1c040c8d25451bf7378b4e48c6b52915c01",
        "verbatim sha1 echo of the sent data"
    );
    assert!(
        r.b2_checksum.is_none(),
        "SHA1-only path: b2Checksum is null"
    );
    assert_eq!(r.file_id, "(redacted)");
    assert_eq!(r.upload_timestamp, 1_796_209_176_291);
}

#[test]
fn finish_large_file_105mb_receipt_decodes_and_carries_the_done_condition() {
    let v = fixture_value("finish_large_file_105mb_success");
    let resp = &v["calls"]["b2_finish_large_file"]["response"];
    let info: FileInfo = serde_json::from_value(resp.clone()).expect("assembled receipt decodes");
    assert_eq!(
        info.content_length, 105_000_000,
        ">100MB done-condition proof"
    );
    assert_eq!(info.content_sha1, "none", "assembled large-file sha1 law");
    assert_eq!(info.file_id, "(redacted)");
    assert_eq!(info.bucket_id.as_deref(), Some("(redacted)"));
    // partCount is NOT a finish-response field (verified against 14-key shape)
    assert!(
        resp.get("partCount").is_none(),
        "finish receipt has no parts array"
    );
}

#[test]
fn upload_part_checksum_mismatch_error_decodes_to_the_envelope() {
    let v = fixture_value("upload_part_checksum_mismatch.error");
    #[derive(serde::Deserialize)]
    struct WireError {
        status: u16,
        code: String,
        message: String,
    }
    let err: WireError = serde_json::from_value(v["calls"]["b2_upload_part"]["response"].clone())
        .expect("error body is the envelope shape");
    assert_eq!(err.status, 400);
    assert_eq!(
        err.code, "bad_request",
        "mismatch is bad_request, not a b2 code"
    );
    assert_eq!(err.message, "Checksum did not match data received");
    // The request mirror recorded what was SENT vs the truth — the proof that
    // the wrong digest (not the payload) was the problem.
    let req = &v["calls"]["b2_upload_part"]["request"];
    assert_ne!(req["x-bz-content-sha1-sent"], req["correct-sha1-was"]);
}
