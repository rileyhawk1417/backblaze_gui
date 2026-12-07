//! T029 slice 1 — the settings-gate surface: the download collision mode
//! (Ask / Skip-identical / Save-as-new), persisted in the shared `app.db`
//! preferences table. Process state, not per-connection state; free fns
//! over [`app_core::db::shared_db`] like the vault's row deletes. The thin
//! shape is the law here: app-core owns the mode + fallback-to-Ask rules,
//! this seam only crosses the values.

use app_core::config::DownloadCollision;
use app_core::db::shared_db;

use super::app_surface::BridgeError;

/// The gate mode as Dart sees it. Missing/unknown stored value = Ask —
/// mirrored from app-core (`config::DownloadCollision::parse_pref`) so the
/// gate never silently skips or overwrites.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadCollisionDto {
    Ask,
    SkipIdentical,
    SaveAsNew,
}

impl From<DownloadCollision> for DownloadCollisionDto {
    fn from(mode: DownloadCollision) -> Self {
        match mode {
            DownloadCollision::Ask => Self::Ask,
            DownloadCollision::SkipIdentical => Self::SkipIdentical,
            DownloadCollision::SaveAsNew => Self::SaveAsNew,
        }
    }
}

impl From<DownloadCollisionDto> for DownloadCollision {
    fn from(mode: DownloadCollisionDto) -> Self {
        match mode {
            DownloadCollisionDto::Ask => Self::Ask,
            DownloadCollisionDto::SkipIdentical => Self::SkipIdentical,
            DownloadCollisionDto::SaveAsNew => Self::SaveAsNew,
        }
    }
}

fn map_db_err(err: app_core::db::DbAccessError<String>) -> BridgeError {
    BridgeError::Local {
        message: err.to_string(),
    }
}

/// Read the persisted gate mode (db-backed; defaults cross as Ask).
pub fn get_download_collision() -> Result<DownloadCollisionDto, BridgeError> {
    shared_db()
        .with_sql(|db| db.get_download_collision())
        .map(DownloadCollisionDto::from)
        .map_err(map_db_err)
}

/// Persist the gate mode.
pub fn set_download_collision(mode: DownloadCollisionDto) -> Result<(), BridgeError> {
    shared_db()
        .with_sql(|db| db.set_download_collision(mode.into()))
        .map_err(map_db_err)
}

/// Generic preferences seam for the settings family (T029 s2 remembers the
/// last download destination as `download.last_destination`). Typed enums
/// like the collision gate keep their own pair above — this carries the
/// plain strings only and never substitutes for validated config.
pub fn get_config(key: String) -> Result<Option<String>, BridgeError> {
    shared_db()
        .with_sql(|db| db.get_preference(&key))
        .map_err(map_db_err)
}

/// Persist one plain-string preference (`None` clears it).
pub fn set_config(key: String, value: Option<String>) -> Result<(), BridgeError> {
    shared_db()
        .with_sql(|db| db.set_preference(&key, value.as_deref()))
        .map_err(map_db_err)
}

/// T030 slice 2 — the user-declared daily download cap in bytes, persisted
/// as pref key `download.daily_cap_bytes`. The number comes from the
/// Backblaze web console's Caps & Alerts page (apps get no caps API); an
/// unset cap is honest absence — the usage card shows bytes, not percent.
/// An unparsable stored value counts as unset rather than wedging the card.
const DAILY_CAP_KEY: &str = "download.daily_cap_bytes";

/// Read the persisted cap in bytes (`None` = unset).
pub fn get_daily_download_cap() -> Result<Option<u64>, BridgeError> {
    let stored = shared_db()
        .with_sql(|db| db.get_preference(DAILY_CAP_KEY))
        .map_err(map_db_err)?;
    Ok(stored.and_then(|v| v.trim().parse::<u64>().ok()))
}

/// Persist the cap in bytes (`None` clears it).
pub fn set_daily_download_cap(cap_bytes: Option<u64>) -> Result<(), BridgeError> {
    shared_db()
        .with_sql(|db| {
            db.set_preference(DAILY_CAP_KEY, cap_bytes.map(|b| b.to_string()).as_deref())
        })
        .map_err(map_db_err)
}
