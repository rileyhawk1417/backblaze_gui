//! T029 slice 1 — the download collision gate's config field.
//!
//! One user-facing setting: "when a file with the same name already exists
//! where you're downloading" — Ask (default, every collision opens an
//! enqueue-time dialog) / SkipIdentical (byte-identical only: size AND
//! sha1, every file size) / SaveAsNew (never overwrite). This module owns
//! the persisted mode; the dialogs and per-download overrides are slice 2+
//! and read it at plan time. An unreadable or unknown stored value falls
//! back to ASK — the safe default, the one that never skips or overwrites
//! silently.

use crate::db::Database;

/// The preference key in the `preferences` table.
pub const PREF_KEY_DOWNLOAD_COLLISION: &str = "download.collision_mode";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadCollision {
    /// Every collision opens a decision dialog at enqueue time.
    Ask,
    /// Skip only byte-identical existing files (size + sha1 match).
    SkipIdentical,
    /// Never overwrite — the next free `name (N).ext` wins.
    SaveAsNew,
}

impl DownloadCollision {
    /// Stored representation. Kept flat (no serde) so the preferences
    /// table stays diffable by eye.
    pub fn as_pref_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::SkipIdentical => "skip_identical",
            Self::SaveAsNew => "save_as_new",
        }
    }

    /// Unknown/missing values resolve to the safe default — never a
    /// silent skip or overwrite.
    pub fn parse_pref(value: &str) -> Self {
        match value {
            "skip_identical" => Self::SkipIdentical,
            "save_as_new" => Self::SaveAsNew,
            _ => Self::Ask,
        }
    }
}

impl Database {
    /// The persisted gate mode; a missing row means Ask.
    pub fn get_download_collision(&self) -> rusqlite::Result<DownloadCollision> {
        Ok(self
            .get_preference(PREF_KEY_DOWNLOAD_COLLISION)?
            .as_deref()
            .map(DownloadCollision::parse_pref)
            .unwrap_or(DownloadCollision::Ask))
    }

    /// Persist the gate mode.
    pub fn set_download_collision(&self, mode: DownloadCollision) -> rusqlite::Result<()> {
        self.set_preference(PREF_KEY_DOWNLOAD_COLLISION, Some(mode.as_pref_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Database {
        Database::open_in_memory().expect("in-memory db")
    }

    #[test]
    fn default_is_ask_when_no_row_exists() {
        let db = db();
        assert_eq!(
            db.get_download_collision().expect("read"),
            DownloadCollision::Ask
        );
    }

    #[test]
    fn roundtrip_every_mode() {
        let db = db();
        for mode in [
            DownloadCollision::Ask,
            DownloadCollision::SkipIdentical,
            DownloadCollision::SaveAsNew,
        ] {
            db.set_download_collision(mode).expect("write");
            assert_eq!(db.get_download_collision().expect("read"), mode);
        }
    }

    #[test]
    fn unknown_stored_value_falls_back_to_ask() {
        let db = db();
        db.set_preference(PREF_KEY_DOWNLOAD_COLLISION, Some("garbage"))
            .expect("seed");
        assert_eq!(
            db.get_download_collision().expect("read"),
            DownloadCollision::Ask
        );
    }

    #[test]
    fn parse_pref_is_the_roundtable_for_every_str() {
        assert_eq!(
            DownloadCollision::parse_pref(DownloadCollision::Ask.as_pref_str()),
            DownloadCollision::Ask
        );
        assert_eq!(
            DownloadCollision::parse_pref(DownloadCollision::SkipIdentical.as_pref_str()),
            DownloadCollision::SkipIdentical
        );
        assert_eq!(
            DownloadCollision::parse_pref(DownloadCollision::SaveAsNew.as_pref_str()),
            DownloadCollision::SaveAsNew
        );
        // The default of defaults: anything unrecognized lands on Ask.
        assert_eq!(DownloadCollision::parse_pref(""), DownloadCollision::Ask);
    }
}
