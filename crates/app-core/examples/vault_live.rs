//! T013 remaining-impl / T012 deferral debt, LIVE (2026-12-08): the
//! degraded-vault proof in a keyring-less environment. The dev desktop
//! always HAS a (currently unlocked-able) keyring, so the proof runs keyring
//! touches from FRESH processes born with a dead session-bus address — the
//! dbus connection is process-cached, so a mid-process env break never
//! works. Modes (dispatch on argv[1]; bare = orchestrator):
//!
//! - classify     — one `available()` touch, print PRESENT/ABSENT
//! - degraded-file — broken bus at birth: open_vault(Some(passphrase)) →
//!   D4 loud note + encrypted-file store→fetch→delete round trip, secret
//!   never plaintext in the file
//! - null-case     — broken bus at birth: open_vault(None) → NullVault,
//!   store refuses loud ("unavailable")
//! - clean         — healthy bus: open_vault → NOT degraded (probe sanity
//!   so the other legs aren't vacuous); restore proof on an unlocked box
//!
//! Throwaway dir under the repo (var/run, never /tmp), swept by exact
//! path when done. B2 creds NOT needed. `env_loader.sh` need NOT be sourced.

use std::path::{Path, PathBuf};
use std::process::Command;

const MAGIC_ARG: &str = "--vault-live-mode";
const CONN_ID: &str = "t013-live-conn";
const SECRET: &str = "b2_app_key_value_never_prints";
const DBUS_BROKEN: &str = "unix:path=/nonexistent-b2ui-bus";

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some(MAGIC_ARG) => run_mode(
            &args.next().expect("mode name after the magic arg"),
            std::env::var("B2UI_VAULT_LIVE_DIR")
                .map(PathBuf::from)
                .expect("B2UI_VAULT_LIVE_DIR"),
        ),
        _ => orchestrate(),
    }
}

fn orchestrate() {
    let dir = std::env::var("B2UI_VAULT_LIVE_DIR")
        .map(PathBuf::from)
        .expect("vault_live needs B2UI_VAULT_LIVE_DIR (throwaway dir under var/run)");
    std::fs::create_dir_all(&dir).expect("vault dir");

    // ---- env classification BEFORE any other keyring touch ----
    let present = classify_healthy(&dir);
    println!("CLASSIFY ok — keyring available in a fresh healthy process: {present}");

    // ---- leg 1: broken bus at birth → loud file fallback round trip ----
    let out = spawn_mode("degraded-file", &dir, false);
    assert!(out.lines().all(|l| !l.contains("PANIC")), "leg1: {out}");
    assert!(
        out.contains("LEG1 PASS"),
        "degraded-file leg did not pass:\n{out}"
    );
    println!("LEG1 ok — loud degraded note + encrypted-file store/fetch/delete");

    // ---- leg 2: broken bus at birth → NullVault refuses loud ----
    let out = spawn_mode("null-case", &dir, false);
    assert!(out.contains("LEG2 PASS"), "null leg did not pass:\n{out}");
    println!("LEG2 ok — connections stay loud-and-loose with no fallback");

    // ---- leg 3: healthy process → clean non-degraded boot ----
    let out = spawn_mode("clean", &dir, true);
    assert!(out.contains("LEG3 PASS"), "clean leg did not pass:\n{out}");
    println!("LEG3 ok — with a live bus, open_vault boots non-degraded");

    std::fs::remove_dir_all(dir).ok();
    println!("vault_live: DEGRADED PROOF COMPLETE");
}

fn spawn_mode(mode: &str, dir: &Path, healthy: bool) -> String {
    let bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
    let mut cmd = Command::new(std::env::current_exe().expect("self exe"));
    cmd.arg(MAGIC_ARG).arg(mode).env("B2UI_VAULT_LIVE_DIR", dir);
    cmd.env(
        "DBUS_SESSION_BUS_ADDRESS",
        if healthy { bus.as_str() } else { DBUS_BROKEN },
    );
    let out = cmd.output().expect("spawn mode");
    format!(
        "STDOUT:{}\nSTDERR:{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn classify_healthy(dir: &Path) -> bool {
    let out = spawn_mode("classify", dir, true);
    assert!(out.contains("CLASSIFY "), "classify: {out}");
    out.contains("PRESENT")
}

fn run_mode(mode: &str, dir: PathBuf) {
    let file = dir.join("credentials.enc");
    let _ = std::fs::remove_file(&file);
    match mode {
        "classify" => {
            let present = app_core::vault::KeyringVault::available();
            println!("CLASSIFY PRESENT={present}");
        }
        "degraded-file" => {
            let open = open_loud(file.clone(), Some("vault-live-passphrase-2026".into()));
            let note = open.degraded.as_ref().expect("degraded must be LOUD");
            assert!(
                note.contains("keyring unavailable") && note.contains("encrypted file"),
                "degraded note must carry the file-fallback law, got: {note}"
            );
            let vault = &open.vault;
            vault.store(CONN_ID, SECRET).expect("file fallback stores");
            let fetched = vault
                .fetch(CONN_ID)
                .expect("file fallback fetches")
                .expect("the secret round-trips");
            assert_eq!(fetched, SECRET);
            let raw = std::fs::read(&file).expect("fallback file exists");
            assert!(
                !raw.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()),
                "the secret must NOT be plaintext in the fallback file"
            );
            vault.delete(CONN_ID).expect("file fallback deletes");
            assert!(
                vault.fetch(CONN_ID).expect("post-delete").is_none(),
                "deleted secret fetches empty"
            );
            println!("LEG1 PASS");
        }
        "null-case" => {
            let open = open_loud(file.join("null-case.enc"), None);
            let note = open.degraded.as_ref().expect("degraded must be LOUD");
            assert!(
                note.contains("no fallback configured"),
                "null note must carry the loose law, got: {note}"
            );
            let err = open
                .vault
                .store(CONN_ID, "x")
                .expect_err("null vault saves are loud errors");
            assert!(
                err.to_string().contains("loose connection"),
                "null save must refuse with the loose-connection law, got: {err}"
            );
            println!("LEG2 PASS");
        }
        "clean" => {
            let open = open_loud(file.clone(), None);
            assert!(
                open.degraded.is_none(),
                "healthy bus → open_vault NOT degraded: {:?}",
                open.degraded
            );
            println!("LEG3 PASS");
        }
        other => panic!("unknown mode: {other}"),
    }
}

fn open_loud(path: PathBuf, passphrase: Option<String>) -> app_core::vault::VaultOpen {
    app_core::vault::open_vault(path, passphrase)
}
