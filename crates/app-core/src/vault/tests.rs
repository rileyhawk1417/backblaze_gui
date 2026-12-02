//! Vault tests. The file fallback is proven offline; the keyring tests run
//! against the LIVE default store (gnome-keyring on the dev desktop) and
//! skip themselves when no keyring service answers.

use std::fs;

use tempfile::TempDir;

use super::file::FileVault;
use super::{KeyringVault, NullVault, RestoreError, SecretVault, VaultError};
use crate::db::{ConnectionRow, Database};

const APP_KEY_A: &str = "test-app-key-aaaa-bbbb";
const APP_KEY_B: &str = "test-app-key-cccc-dddd";

fn vault_dir() -> (TempDir, FileVault) {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("credentials.enc");
    (dir, FileVault::open(&path, "master-passphrase".to_string()))
}

fn connection_row(id: &str, key_id: &str) -> ConnectionRow {
    ConnectionRow {
        id: id.to_string(),
        display_name: format!("conn {id}"),
        key_id: key_id.to_string(),
        api_url: "https://api.example.test".to_string(),
        download_url: "https://dl.example.test".to_string(),
        bucket_id: "0_bucket".to_string(),
        bucket_name: "bucket".to_string(),
        last_authorized: String::new(),
    }
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

#[test]
fn file_fallback_roundtrip_overwrite_and_delete() {
    let (_guard, vault) = vault_dir();
    assert_eq!(vault.fetch("conn-a").unwrap(), None);

    vault.store("conn-a", APP_KEY_A).unwrap();
    assert_eq!(vault.fetch("conn-a").unwrap().as_deref(), Some(APP_KEY_A));

    // Overwrite semantics: last write wins, per connection.
    vault.store("conn-a", APP_KEY_B).unwrap();
    assert_eq!(vault.fetch("conn-a").unwrap().as_deref(), Some(APP_KEY_B));

    // Independent entries do not shadow each other.
    vault.store("conn-b", APP_KEY_A).unwrap();
    vault.delete("conn-a").unwrap();
    assert_eq!(vault.fetch("conn-a").unwrap(), None);
    assert_eq!(vault.fetch("conn-b").unwrap().as_deref(), Some(APP_KEY_A));
}

#[test]
fn file_fallback_reads_a_missing_file_as_empty() {
    let dir = TempDir::new().expect("tempdir");
    let vault = FileVault::open(&dir.path().join("never-created.enc"), "x".to_string());

    assert_eq!(vault.fetch("conn-a").unwrap(), None);
    // Deleting from an empty vault (no file at all) is still success.
    vault.delete("conn-a").unwrap();
    assert_eq!(vault.fetch("conn-a").unwrap(), None);
}

#[test]
fn wrong_passphrase_fails_loud_and_keeps_the_vault_readable() {
    let (_guard, vault) = vault_dir();
    vault.store("conn-a", APP_KEY_A).unwrap();

    let path = _guard.path().join("credentials.enc");
    // A wrong master passphrase must never hand back garbled secrets.
    let wrong = FileVault::open(&path, "typo-passphrase".to_string());
    match wrong.fetch("conn-a") {
        Err(VaultError::Crypto(_)) => {}
        other => panic!("wrong passphrase must be a loud Crypto error, got {other:?}"),
    }

    // The original (correct) vault still reads its own data.
    assert_eq!(vault.fetch("conn-a").unwrap().as_deref(), Some(APP_KEY_A));
}

#[test]
fn file_vault_writes_no_plaintext_bytes() {
    let (_guard, vault) = vault_dir();
    vault.store("conn-a", APP_KEY_A).unwrap();
    vault.store("conn-b", APP_KEY_B).unwrap();

    let bytes = fs::read(_guard.path().join("credentials.enc")).expect("vault file");
    assert!(
        !contains(&bytes, APP_KEY_A),
        "plaintext app key in vault file"
    );
    assert!(
        !contains(&bytes, APP_KEY_B),
        "plaintext app key in vault file"
    );
    assert!(!contains(&bytes, "conn-a"), "plaintext id in vault file");
    // And the header marks the format so a foreign file is never accepted.
    assert!(bytes.starts_with(b"B2GVAULT1"));
}

#[test]
fn stored_secret_never_reaches_the_db_file() {
    let dir = TempDir::new().expect("tempdir");
    let db_path = dir.path().join("app.db");
    let db = Database::open(&db_path).expect("db opens");
    db.upsert_connection(&connection_row("conn-a", "test-key-id"))
        .expect("row upserts");
    db.upsert_connection(&connection_row("conn-b", "other-key-id"))
        .expect("row upserts");

    let vault = FileVault::open(
        &dir.path().join("credentials.enc"),
        "master-passphrase".to_string(),
    );
    vault.store("conn-a", APP_KEY_A).expect("secret stores");
    vault.store("conn-b", APP_KEY_B).expect("secret stores");

    // The DB (and its sidecar files) must hold references only.
    for name in ["app.db", "app.db-wal", "app.db-shm"] {
        let path = dir.path().join(name);
        if let Ok(bytes) = fs::read(&path) {
            assert!(!contains(&bytes, APP_KEY_A), "plaintext secret in {name}");
            assert!(!contains(&bytes, APP_KEY_B), "plaintext secret in {name}");
        }
    }
    // Sanity: the DB file is NOT empty — the row truly lives there.
    assert!(!fs::read(&db_path).expect("db file").is_empty());
}

#[test]
fn null_vault_is_loud_not_silent() {
    let vault = NullVault;
    assert_eq!(vault.fetch("conn-a").unwrap(), None);
    vault.delete("conn-a").unwrap();
    match vault.store("conn-a", APP_KEY_A) {
        Err(VaultError::Unavailable) => {}
        other => panic!("saving with no storage must fail loud, got {other:?}"),
    }
}

#[test]
fn saved_credential_pairs_the_db_row_with_the_vault_secret() {
    let dir = TempDir::new().expect("tempdir");
    let db = Database::open_in_memory().expect("db opens");
    db.upsert_connection(&connection_row("conn-a", "test-key-id"))
        .expect("row upserts");

    let vault = FileVault::open(
        &dir.path().join("credentials.enc"),
        "master-passphrase".to_string(),
    );

    // Loose: row present, no secret saved.
    assert!(
        matches!(
            super::saved_credential(&db, &vault, "conn-a"),
            Err(RestoreError::NotSaved)
        ),
        "loose connection must report NotSaved"
    );

    // Saved: row + secret pair up.
    vault.store("conn-a", APP_KEY_A).unwrap();
    let (row, app_key) = super::saved_credential(&db, &vault, "conn-a")
        .unwrap()
        .expect("saved credential exists");
    assert_eq!(row.key_id, "test-key-id");
    assert_eq!(app_key, APP_KEY_A);

    // Unknown id: not saved either (no row).
    assert!(matches!(
        super::saved_credential(&db, &vault, "no-such-conn"),
        Err(RestoreError::NotSaved)
    ));
}

/// Runs against the real default credential store (Secret Service on this
/// desktop). The selftest namespace is delete-on-exit; nothing real is
/// touched. Skipped (loudly) when the keyring probe says unavailable.
/// Bounded retries absorb transient Secret Service contention when the
/// whole binary runs parallel — the final attempt still fails loud.
#[test]
fn keyring_roundtrip_against_the_default_store() {
    if !KeyringVault::available() {
        eprintln!("live keyring unavailable — skipping roundtrip proof");
        return;
    }
    let mut last_error: Option<VaultError> = None;
    for attempt in 0..3 {
        match keyring_roundtrip_once() {
            Ok(()) => return,
            Err(e) => {
                eprintln!("keyring roundtrip attempt {attempt} hit: {e}");
                last_error = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        }
    }
    panic!(
        "live keyring roundtrip failed 3 times: {:?}",
        last_error.expect("loop ran at least once")
    );
}

fn keyring_roundtrip_once() -> Result<(), VaultError> {
    let vault = KeyringVault;
    let id = "selftest-conn";

    vault.delete(id).ok(); // clean slate from earlier runs
    if vault.fetch(id)?.is_some() {
        panic!("selftest entry survived deletion");
    }

    vault.store(id, APP_KEY_A)?;
    if vault.fetch(id)?.as_deref() != Some(APP_KEY_A) {
        panic!("stored secret did not read back");
    }

    vault.store(id, APP_KEY_B)?;
    if vault.fetch(id)?.as_deref() != Some(APP_KEY_B) {
        panic!("overwrite did not stick");
    }

    vault.delete(id)?;
    if vault.fetch(id)?.is_some() {
        panic!("selftest entry survived final deletion");
    }
    Ok(())
}
