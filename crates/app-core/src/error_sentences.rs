//! Error sentences (T015) — the taxonomy → human-words mapping table.
//!
//! Family UX law (plan §1): the UI renders a human sentence plus an
//! expandable detail, never raw HTTP status text. The taxonomy (T007:
//! B2/Transport/InvalidResponse/Local) crosses the bridge as structured
//! data; THIS table is the single place that turns codes into words, so the
//! mapping can be reviewed (the T015 done-condition) and localized in one
//! file. The UI pass wires it; nothing here does IO.
//!
//! Engine job failures (the `transfer_history` detail text) keep their raw
//! rendered message for the expandable detail; whenever the error path
//! carries a B2 code, [`sentence_for`] is the sentence.

/// Sentence for an error code or a taxonomy kind key
/// (`transport` / `invalid_response` / `local`). Unknown codes fall back to
/// an honest sentence that still shows the code — a review-only mapping
/// table must never swallow a code it has not met.
pub fn sentence_for(code: &str) -> String {
    match code {
        // --- taxonomy kinds (non-B2 variants) ---
        "transport" => {
            "Lost contact with Backblaze — check the network connection and try again.".to_owned()
        }
        "invalid_response" => {
            "Backblaze sent something this app could not understand — the details are below."
                .to_owned()
        }
        "local" => {
            "This app hit a local problem before reaching Backblaze — the details are below."
                .to_owned()
        }
        // --- b2_authorize_account / key scope ---
        "unauthorized" => {
            "Backblaze declined these credentials — the application key may be wrong or revoked."
                .to_owned()
        }
        "missing_scope" => {
            "This application key is not allowed to do that (missing capability).".to_owned()
        }
        "not_allowed" | "access_denied" => {
            "This application key isn't allowed to do that.".to_owned()
        }
        // --- buckets ---
        "bad_bucket_id" => "That bucket no longer exists, or the key can't see it.".to_owned(),
        "duplicate_bucket_name" => {
            "A bucket with that name already exists on this account.".to_owned()
        }
        // --- files / listings ---
        "no_such_file" | "file_not_present" => {
            "That file is gone — it may have been deleted or renamed on the server.".to_owned()
        }
        "file_already_exists" => {
            "A file with that name already exists there (with different content).".to_owned()
        }
        "already_hidden" => "That file was already hidden — nothing to do.".to_owned(),
        "bad_file_name" => "Backblaze rejected that file name for this bucket.".to_owned(),
        // --- limits / availability ---
        "storage_cap_exceeded" => {
            "This account is at its storage limit — free up space or raise the cap.".to_owned()
        }
        "transaction_cap_exceeded" => {
            "This account hit its daily transfer limit — try again after the reset.".to_owned()
        }
        // The download/Class-C cap wall (T028 live finding: it also halts
        // b2_copy_file) — downloads wait, nothing is lost, retries succeed
        // after Backblaze's reset.
        "download_cap_exceeded" => {
            "Backblaze has cut us off until your daily download cap resets — usually by \
             midnight UTC. Finishing transfers waits; nothing is lost."
                .to_owned()
        }
        "too_many_requests" => {
            "Backblaze is asking us to slow down — wait a moment and try again.".to_owned()
        }
        "service_unavailable" | "internal_error" => {
            "Backblaze is having trouble right now — this is usually temporary.".to_owned()
        }
        // --- request shape ---
        "bad_request" => {
            "Backblaze rejected the request as malformed — the details are below.".to_owned()
        }
        // --- fallback: honest, code-preserving ---
        other => format!("Backblaze reported an unexpected problem ({other})."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes_map_to_reviewed_sentences() {
        assert_eq!(
            sentence_for("unauthorized"),
            "Backblaze declined these credentials — the application key may be wrong or revoked."
        );
        assert_eq!(
            sentence_for("no_such_file"),
            "That file is gone — it may have been deleted or renamed on the server."
        );
        assert!(sentence_for("transport").starts_with("Lost contact"));
        assert!(sentence_for("local").starts_with("This app hit a local problem"));
    }

    #[test]
    fn download_cap_has_its_own_reset_sentence() {
        assert_eq!(
            sentence_for("download_cap_exceeded"),
            "Backblaze has cut us off until your daily download cap resets — usually by \
             midnight UTC. Finishing transfers waits; nothing is lost."
        );
    }

    #[test]
    fn unknown_codes_fall_back_preserving_the_code() {
        let s = sentence_for("some_brand_new_code");
        assert!(s.contains("some_brand_new_code"), "the code must survive");
        assert!(s.starts_with("Backblaze reported an unexpected problem"));
    }

    #[test]
    fn codes_never_crash_and_never_go_blank() {
        for code in [
            "",
            "ok",
            "unauthorized",
            "storage_cap_exceeded",
            "download_cap_exceeded",
        ] {
            assert!(!sentence_for(code).trim().is_empty());
        }
    }
}
