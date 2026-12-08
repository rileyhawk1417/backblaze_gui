//! App data locations. Both the DB ([`crate::db`]) and the vault fallback
//! file ([`crate::vault`]) live under one XDG data root so uninstalling =
//! deleting one directory. Nothing else in app-core touches the environment.

use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;

/// The host-declared data root (T022 s1). Android has no `$HOME`; at boot
/// the host sends filesDir over the bridge ONCE, and from then on this
/// overrides the XDG derivation for every [`app_data_dir`] caller — the
/// db, the vault fallback file, anything yet to come — so all app state
/// still lives under one directory (uninstall = deleting one directory).
/// Same-path re-sets are accepted (hot restarts), a conflicting second
/// root is a loud error — two roots in one process would silently split
/// the user's data.
static DATA_ROOT_OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Declare the data root explicitly. Returns the concrete app directory it
/// will serve (i.e. `base/backblaze-gui`, created on demand) so the host
/// can echo it back for receipts.
pub fn set_app_data_root(base: &Path) -> io::Result<PathBuf> {
    let dir = app_data_dir_in(base)?;
    let mut guard = DATA_ROOT_OVERRIDE
        .lock()
        .expect("data root override lock");
    if let Some(prev) = guard.as_ref() {
        if *prev == dir {
            return Ok(dir);
        }
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("data root already set to {} — refusing {}", prev.display(), dir.display()),
        ));
    }
    *guard = Some(dir.clone());
    Ok(dir)
}

/// The data root for a given base (`$XDG_DATA_HOME` or `~/.local/share`).
/// Creates the `backblaze-gui` directory on first use.
pub fn app_data_dir_in(base: &Path) -> io::Result<PathBuf> {
    let dir = base.join("backblaze-gui");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// `$XDG_DATA_HOME` when set and non-empty, else `$HOME/.local/share`.
/// Loud error when neither exists — headless environments must pass the
/// base explicitly if they want persistence. A host-declared root set via
/// [`set_app_data_root`] wins over both.
pub fn app_data_dir() -> io::Result<PathBuf> {
    if let Some(dir) = DATA_ROOT_OVERRIDE
        .lock()
        .expect("data root override lock")
        .clone()
    {
        return Ok(dir);
    }
    let base = match std::env::var_os("XDG_DATA_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => match std::env::var_os("HOME") {
            Some(h) if !h.is_empty() => PathBuf::from(h).join(".local").join("share"),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "neither XDG_DATA_HOME nor HOME is set — no place for app data",
                ));
            }
        },
    };
    app_data_dir_in(&base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_creates_the_backblaze_gui_folder_and_joins_paths() {
        let base = tempfile::tempdir().expect("tempdir");
        let dir = app_data_dir_in(base.path()).expect("dir exists");
        assert_eq!(dir, base.path().join("backblaze-gui"));
        assert!(dir.is_dir(), "directory must be created on demand");
    }

    #[test]
    fn data_dir_refuses_uncreatable_roots() {
        let base = tempfile::tempdir().expect("tempdir");
        let blocked = base.path().join("file");
        std::fs::write(&blocked, b"x").expect("file");
        assert!(
            app_data_dir_in(&blocked).is_err(),
            "a file in place of the base must fail loud, not silently pass"
        );
    }

    /// T022 s1 — the host-declared root: wins over the env, same-path
    /// re-set is idempotent (hot restart), a conflicting re-set is loud,
    /// and NOTHING leaks past the test (the static is process-wide; the
    /// parallel suite shares it).
    #[test]
    fn host_declared_root_wins_and_set_once_is_loud_on_conflicts() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // Save whatever the static holds; restore at the end.
        let saved = DATA_ROOT_OVERRIDE.lock().unwrap().clone();
        assert!(
            saved.is_none(),
            "no other test may leave the override installed"
        );

        let base = tempfile::tempdir().unwrap();
        let served = set_app_data_root(base.path()).unwrap();
        assert_eq!(served, base.path().join("backblaze-gui"));
        assert!(served.is_dir());

        // wins over the env derivation regardless of what the env carries
        assert_eq!(app_data_dir().unwrap(), served);
        // same path again: idempotent (hot restart)
        assert_eq!(set_app_data_root(base.path()).unwrap(), served);
        // a different base: loud, override unchanged
        let other = tempfile::tempdir().unwrap();
        let err = set_app_data_root(other.path()).unwrap_err().to_string();
        assert!(
            err.contains("data root already set to"),
            "conflict must name the standing root: {err}"
        );
        assert_eq!(app_data_dir().unwrap(), served);

        *DATA_ROOT_OVERRIDE.lock().unwrap() = None;
    }
}
