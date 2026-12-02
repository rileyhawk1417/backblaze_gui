//! App data locations. Both the DB ([`crate::db`]) and the vault fallback
//! file ([`crate::vault`]) live under one XDG data root so uninstalling =
//! deleting one directory. Nothing else in app-core touches the environment.

use std::io;
use std::path::Path;
use std::path::PathBuf;

/// The data root for a given base (`$XDG_DATA_HOME` or `~/.local/share`).
/// Creates the `backblaze-gui` directory on first use.
pub fn app_data_dir_in(base: &Path) -> io::Result<PathBuf> {
    let dir = base.join("backblaze-gui");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// `$XDG_DATA_HOME` when set and non-empty, else `$HOME/.local/share`.
/// Loud error when neither exists — headless environments must pass the
/// base explicitly if they want persistence.
pub fn app_data_dir() -> io::Result<PathBuf> {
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
}
