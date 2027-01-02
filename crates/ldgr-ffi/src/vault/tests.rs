//! Tests of the vault lifecycle in the shared format (spec 003): creation, the three unlocks, the remembered
//! revision, every refusal row that reaches the app (FR-022), interruptions (SC-003), changes and reset. Passwords,
//! codes and keys here are made up and live only in memory: nothing writes them to a file or a log.
//!
//! Every refusal test hashes every file in the vault directory before and after (FR-020); the lock files are
//! ldgr's coordination files and are left out.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use kafkade_crypt::{HashingSettings, Remembered, VaultKey};
use kafkade_store::{LibraryPaths, OpenError, Provider, Repair, UnsafeEngine};
use sha2::{Digest, Sha256};

use super::*;
use crate::VaultState;

const PASSWORD: &str = "correct horse battery staple wobbly";
const NEW_PASSWORD: &str = "lantern orbit quiet marmalade fjord";
const NAME: &str = "Test Vault";

// Byte ranges of the complete key header with app id "ldgr", from the format's layout (test data only).
const HEADER_LEN: usize = 336;
const PASSWORD_SLOT: std::ops::Range<usize> = 75..228;
const SETTINGS: std::ops::Range<usize> = 112..124;
const SALT_BYTE: usize = 130;
const RECOVERY_SLOT: std::ops::Range<usize> = 228..304;

// ── Harness ───────────────────────────────────────────────────────────────────

fn handle(dir: &Path) -> LdgrVault {
    LdgrVault::new(dir.to_string_lossy().into()).unwrap()
}

/// A vault made once and copied into each test's directory, to keep password hashing to a minimum.
struct Template {
    dir: tempfile::TempDir,
    key: Vec<u8>,
    code: String,
    library_id: Vec<u8>,
}

fn create(vault: &LdgrVault, name: &str) -> (String, FfiUnlocked) {
    let g = vault.lock_generation();
    let pending = vault
        .begin_vault_creation(PASSWORD.into(), name.into(), g)
        .unwrap();
    let unlocked = vault
        .confirm_vault_creation(pending.attempt, pending.recovery_code.clone(), g)
        .unwrap();
    (pending.recovery_code, unlocked)
}

fn make_template(name: &str) -> Template {
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    let (code, _) = create(&vault, name);
    let key = vault.export_vault_key().unwrap();
    let library_id = vault.library_id().unwrap();
    vault.close();
    Template {
        dir,
        key,
        code,
        library_id,
    }
}

fn template() -> &'static Template {
    static T: OnceLock<Template> = OnceLock::new();
    T.get_or_init(|| make_template(NAME))
}

/// A second, unrelated library (same password, another vault key).
fn other_template() -> &'static Template {
    static T: OnceLock<Template> = OnceLock::new();
    T.get_or_init(|| make_template("Other Vault"))
}

fn copy_library(from: &Path, to: &Path) {
    for name in ["library.db", "library.db.kchk", HEADER] {
        if from.join(name).exists() {
            std::fs::copy(from.join(name), to.join(name)).unwrap();
        }
    }
}

/// A fresh directory holding a copy of the template library, and a locked handle on it.
fn library() -> (tempfile::TempDir, LdgrVault) {
    let dir = tempfile::tempdir().unwrap();
    copy_library(template().dir.path(), dir.path());
    let vault = handle(dir.path());
    (dir, vault)
}

fn by_password(vault: &LdgrVault, password: &str) -> Result<FfiUnlocked, LdgrError> {
    vault.unlock_with_password(password.into(), None, false, vault.lock_generation())
}

fn by_code(vault: &LdgrVault, code: &str) -> Result<FfiUnlocked, LdgrError> {
    vault.unlock_with_recovery_code(code.into(), None, false, vault.lock_generation())
}

fn by_key(vault: &LdgrVault, key: &[u8], allow_repair: bool) -> Result<FfiUnlocked, LdgrError> {
    vault.unlock_with_vault_key(key.to_vec(), None, allow_repair, vault.lock_generation())
}

/// The lease's file name, as kafkade-store names it (spec 007).
fn lease_name() -> String {
    LibraryPaths::new(Path::new(DATABASE))
        .unwrap()
        .lease()
        .to_string_lossy()
        .into_owned()
}

/// Every file's name and SHA-256, without the lease's file, which the store creates empty on first use.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let lease = lease_name();
    std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(Result::ok)
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| *n != lease)
                .map(|n| {
                    let digest = Sha256::digest(std::fs::read(dir.join(&n)).unwrap()).to_vec();
                    (n, digest)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn names(dir: &Path) -> Vec<String> {
    snapshot(dir).into_keys().collect()
}

/// Runs `f`, which must be refused with `expected`, and checks no file changed (FR-020).
#[track_caller]
fn refused_unchanged<T: std::fmt::Debug>(
    dir: &Path,
    expected: &LdgrError,
    f: impl FnOnce() -> Result<T, LdgrError>,
) {
    let before = snapshot(dir);
    let err = f().expect_err("must be refused");
    assert_eq!(
        std::mem::discriminant(&err),
        std::mem::discriminant(expected),
        "{err:?}"
    );
    assert_eq!(snapshot(dir), before, "files changed");
}

fn edit_header(dir: &Path, f: impl FnOnce(&mut Vec<u8>)) {
    let path = dir.join(HEADER);
    let mut bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len(), HEADER_LEN);
    f(&mut bytes);
    std::fs::write(&path, bytes).unwrap();
}

fn db_remembered(vault: &LdgrVault) -> Option<Remembered> {
    let state = vault.lock_state();
    let VaultState::Unlocked { conn, .. } = &*state else {
        panic!("locked")
    };
    read_remembered(conn).unwrap()
}

fn set_db_remembered(vault: &LdgrVault, r: Remembered) {
    let state = vault.lock_state();
    let VaultState::Unlocked { conn, .. } = &*state else {
        panic!("locked")
    };
    write_remembered(conn, r).unwrap();
}

fn clear_db_remembered(vault: &LdgrVault) {
    let state = vault.lock_state();
    let VaultState::Unlocked { conn, .. } = &*state else {
        panic!("locked")
    };
    conn.execute("DELETE FROM key_header_state", []).unwrap();
}

/// `code` with two neighbouring characters that differ swapped (C1), within a group so the dashes stay put. Codes
/// are random, so a fixed pair is sometimes the same character twice, and swapping it changes nothing. The first
/// character is left alone: it carries the code's version, so changing it reads as a newer code (C3), not a typo.
fn swap_neighbours(code: &str) -> String {
    let mut chars: Vec<char> = code.chars().collect();
    let i = (1..chars.len() - 1)
        .find(|&i| {
            chars[i].is_ascii_alphanumeric()
                && chars[i + 1].is_ascii_alphanumeric()
                && chars[i] != chars[i + 1]
        })
        .expect("a code has two different neighbours");
    chars.swap(i, i + 1);
    let swapped: String = chars.into_iter().collect();
    assert_ne!(swapped, code);
    swapped
}

fn remembered(u: &FfiUnlocked) -> Remembered {
    remembered_from_ffi(&u.remembered).unwrap()
}

/// The key for the template's database, made the way the format says, to build test files with.
fn template_db_key() -> kafkade_crypt::DatabaseKey {
    let t = template();
    let key: [u8; 32] = t.key.as_slice().try_into().unwrap();
    let id: [u8; 16] = t.library_id.as_slice().try_into().unwrap();
    VaultKey::from_bytes(&key).database_key(&app(), &kafkade_crypt::LibraryId::from_bytes(id))
}

/// Stop creation or a change after `step`, as a crash would.
fn crash_after<T>(step: Step, f: impl FnOnce() -> T) -> T {
    FAIL_AFTER.set(Some(step));
    let out = f();
    reset_crash();
    out
}

/// Whether `text` contains any secret, in its usual written forms.
fn leaks(text: &str, secrets: &[&[u8]]) -> bool {
    secrets.iter().any(|s| {
        let hex = s.iter().fold(String::new(), |mut out, b| {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
            out
        });
        let raw = String::from_utf8_lossy(s);
        (s.len() >= 4 && text.contains(raw.as_ref())) || (s.len() >= 8 && text.contains(&hex))
    })
}

// ── Store state (T006) ────────────────────────────────────────────────────────

#[test]
fn store_state_classifies_files() {
    let state = |setup: &dyn Fn(&Path)| {
        let dir = tempfile::tempdir().unwrap();
        setup(dir.path());
        let v = handle(dir.path());
        (v.store_state().unwrap(), v.unsupported_reason())
    };
    let library = |d: &Path| copy_library(template().dir.path(), d);
    assert_eq!(state(&|_| {}), (FfiStoreState::Empty, None));
    assert_eq!(state(&library), (FfiStoreState::Vault, None));
    assert_eq!(
        state(&|d| {
            library(d);
            std::fs::remove_file(d.join("library.db")).unwrap();
        }),
        (FfiStoreState::MissingStore, None)
    );
    assert_eq!(
        state(&|d| {
            library(d);
            std::fs::write(d.join("library.db"), b"").unwrap();
        }),
        (FfiStoreState::MissingStore, None)
    );
    assert_eq!(
        state(&|d| {
            library(d);
            std::fs::remove_file(d.join(HEADER)).unwrap();
        }),
        (FfiStoreState::OrphanStore, None)
    );
    assert_eq!(
        state(&|d| std::fs::write(d.join("library.db.kchk"), b"x").unwrap()),
        (FfiStoreState::OrphanStore, None)
    );
    assert_eq!(
        state(&|d| {
            library(d);
            std::fs::remove_file(d.join(HEADER)).unwrap();
            std::fs::write(d.join(CREATE_MARKER), b"1").unwrap();
        }),
        (FfiStoreState::Empty, None),
        "an interrupted creation"
    );
    for v1 in ["vault.ldgr", "vault.db", "vault.db.plaintext.bak-wal"] {
        assert_eq!(
            state(&|d| std::fs::write(d.join(v1), b"x").unwrap()),
            (
                FfiStoreState::Unsupported,
                Some(FfiUnsupportedReason::EarlierBuild)
            ),
            "{v1}"
        );
    }
    assert_eq!(
        state(&|d| {
            library(d);
            std::fs::write(d.join("vault.db.plaintext.bak"), b"x").unwrap();
        }),
        (
            FfiStoreState::Unsupported,
            Some(FfiUnsupportedReason::EarlierBuild)
        )
    );
    assert_eq!(
        state(&|d| {
            library(d);
            edit_header(d, |h| h[4] = 1);
        }),
        (
            FfiStoreState::Unsupported,
            Some(FfiUnsupportedReason::TooNew)
        )
    );
    // A damaged header reads as a vault: unlocking says it can't be read.
    assert_eq!(
        state(&|d| {
            library(d);
            edit_header(d, |h| h[0] = b'X');
        }),
        (FfiStoreState::Vault, None)
    );
}

// ── Remembered revision (T007) ────────────────────────────────────────────────

#[test]
fn remembered_revision_refuses_older() {
    let r = |revision, c| Remembered {
        revision,
        commit: [c; 16],
    };
    assert_eq!(higher(None, None).unwrap(), None);
    assert_eq!(higher(Some(r(1, 1)), None).unwrap(), Some(r(1, 1)));
    assert_eq!(higher(Some(r(1, 1)), Some(r(2, 2))).unwrap(), Some(r(2, 2)));
    assert_eq!(higher(Some(r(3, 3)), Some(r(2, 2))).unwrap(), Some(r(3, 3)));
    assert!(matches!(
        higher(Some(r(2, 1)), Some(r(2, 2))),
        Err(LdgrError::RolledBack)
    ));

    let (dir, vault) = library();
    let old_header = std::fs::read(dir.path().join(HEADER)).unwrap();
    let first = by_key(&vault, &template().key, false).unwrap();
    assert_eq!(first.remembered.revision, 1);
    vault
        .change_password(PASSWORD.into(), NEW_PASSWORD.into())
        .unwrap();
    vault.close();
    // K5: the older header comes back, with the password it had.
    std::fs::write(dir.path().join(HEADER), &old_header).unwrap();
    refused_unchanged(dir.path(), &LdgrError::RolledBack, || {
        by_password(&vault, PASSWORD)
    });
    refused_unchanged(dir.path(), &LdgrError::RolledBack, || {
        by_code(&vault, &template().code)
    });
    assert!(!vault.is_unlocked());
}

#[test]
fn refusal_k5_rolled_back() {
    // The same revision with another commit, from the Keychain copy.
    let (dir, vault) = library();
    let mut other = remembered(&by_key(&vault, &template().key, false).unwrap());
    vault.close();
    other.commit[0] ^= 1;
    refused_unchanged(dir.path(), &LdgrError::RolledBack, || {
        vault.unlock_with_vault_key(
            template().key.clone(),
            Some(remembered_to_ffi(other)),
            false,
            vault.lock_generation(),
        )
    });
    // A Keychain copy ahead of the header.
    let ahead = Remembered {
        revision: 9,
        commit: [1; 16],
    };
    refused_unchanged(dir.path(), &LdgrError::RolledBack, || {
        vault.unlock_with_vault_key(
            template().key.clone(),
            Some(remembered_to_ffi(ahead)),
            false,
            vault.lock_generation(),
        )
    });
}

#[test]
fn remembered_copies_are_repaired() {
    let (_dir, vault) = library();
    let r1 = remembered(&by_key(&vault, &template().key, false).unwrap());
    vault
        .change_password(PASSWORD.into(), NEW_PASSWORD.into())
        .unwrap();
    let r2 = db_remembered(&vault).unwrap();
    assert_eq!(r2.revision, 2);

    // A lower database copy is repaired from the Keychain's, even on the biometric path.
    set_db_remembered(&vault, r1);
    vault.close();
    let u = vault
        .unlock_with_vault_key(
            template().key.clone(),
            Some(remembered_to_ffi(r2)),
            false,
            vault.lock_generation(),
        )
        .unwrap();
    assert_eq!(remembered(&u), r2);
    assert_eq!(db_remembered(&vault), Some(r2));

    // A lower Keychain copy gets the database's back to save.
    vault.close();
    let u = vault
        .unlock_with_vault_key(
            template().key.clone(),
            Some(remembered_to_ffi(r1)),
            false,
            vault.lock_generation(),
        )
        .unwrap();
    assert_eq!(remembered(&u), r2);
}

// ── Creation and unlock (T013) ────────────────────────────────────────────────

#[test]
fn vault_creation_checks_policy_first() {
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    let g = vault.lock_generation();
    let started = Instant::now();
    for weak in [
        "password1234".to_string(),
        "x7#Lq!vB2@z".to_string(),
        "Zq9!".repeat(256) + "Z",
    ] {
        let err = vault
            .begin_vault_creation(weak, NAME.into(), g)
            .unwrap_err();
        assert!(matches!(err, LdgrError::InvalidInput(_)), "{err:?}");
    }
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "no key was made"
    );
    assert!(vault.pending_slot().is_none());
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn vault_uses_default_hashing_settings() {
    let bytes = std::fs::read(template().dir.path().join(HEADER)).unwrap();
    let header = KeyHeader::read(&bytes, &app()).unwrap();
    // Read through kafkade-crypt (spec 007, S4); trusted here because the template's password unlocks it.
    let s = header.password_settings().unwrap().settings;
    let d = HashingSettings::DEFAULT;
    assert_eq!((s.m_kib(), s.t(), s.p()), (d.m_kib(), d.t(), d.p()));
    assert_eq!((d.m_kib(), d.t(), d.p()), (131_072, 3, 1));
}

#[test]
fn confirm_with_a_typo_saves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    let g = vault.lock_generation();
    let pending = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    let code = pending.recovery_code.clone();
    assert_eq!(code.len(), 35);
    assert_eq!(code.split('-').count(), 6);
    assert_eq!(
        names(dir.path()),
        Vec::<String>::new(),
        "nothing written yet"
    );
    assert_eq!(vault.store_state().unwrap(), FfiStoreState::Empty);

    // C1: two neighbours swapped.
    assert!(matches!(
        vault.confirm_vault_creation(pending.attempt, swap_neighbours(&code), g),
        Err(LdgrError::RecoveryCodeTypo)
    ));
    // C2: too short.
    assert!(matches!(
        vault.confirm_vault_creation(pending.attempt, code[..20].into(), g),
        Err(LdgrError::RecoveryCodeCheck)
    ));
    // A valid code that isn't this one.
    assert!(matches!(
        vault.confirm_vault_creation(pending.attempt, template().code.clone(), g),
        Err(LdgrError::RecoveryCodeDoesntOpen)
    ));
    assert_eq!(
        names(dir.path()),
        Vec::<String>::new(),
        "still nothing written"
    );
    assert!(matches!(
        vault.confirm_vault_creation(pending.attempt + 1, code.clone(), g),
        Err(LdgrError::Cancelled)
    ));
    // Typed loosely but right: accepted.
    let sloppy = code.to_lowercase().replace('-', " ");
    let unlocked = vault
        .confirm_vault_creation(pending.attempt, sloppy, g)
        .unwrap();
    assert!(vault.is_unlocked());
    assert!(!unlocked.must_set_password);
    assert_eq!(vault.store_state().unwrap(), FfiStoreState::Vault);
    assert_eq!(names(dir.path()), ["library.db", "library.db.kchk", HEADER]);
    // The attempt is used up.
    assert!(matches!(
        vault.confirm_vault_creation(pending.attempt, code, g),
        Err(LdgrError::Cancelled)
    ));
}

#[test]
fn a_lock_or_cancel_discards_a_vault_being_created() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(handle(dir.path()));
    let g = vault.lock_generation();
    let p = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    vault.close();
    assert!(matches!(
        vault.confirm_vault_creation(p.attempt, p.recovery_code.clone(), g),
        Err(LdgrError::Cancelled)
    ));
    let g = vault.lock_generation();
    assert!(matches!(
        vault.confirm_vault_creation(p.attempt, p.recovery_code, g),
        Err(LdgrError::Cancelled)
    ));
    let p = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    vault.cancel_vault_creation();
    assert!(matches!(
        vault.confirm_vault_creation(p.attempt, p.recovery_code, g),
        Err(LdgrError::Cancelled)
    ));
    // A lock while the keys are made cancels the attempt too.
    let (reached_tx, reached) = std::sync::mpsc::channel();
    let (resume, resume_rx) = std::sync::mpsc::channel::<()>();
    let resume_rx = std::sync::Mutex::new(resume_rx);
    vault.set_hook("begin_after_kdf", move || {
        let _ = reached_tx.send(());
        let _ = resume_rx
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(60));
    });
    let v = Arc::clone(&vault);
    let g = vault.lock_generation();
    let begin = std::thread::spawn(move || v.begin_vault_creation(PASSWORD.into(), NAME.into(), g));
    reached.recv_timeout(Duration::from_secs(60)).unwrap();
    vault.close();
    resume.send(()).unwrap();
    assert!(matches!(begin.join().unwrap(), Err(LdgrError::Cancelled)));
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn vault_lifecycle_create_lock_unlock() {
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    let (_, created) = create(&vault, NAME);
    assert_eq!(created.remembered.revision, 1);
    assert_eq!(created.remembered.commit.len(), 16);
    assert!(!created.must_set_password && !created.key_check_repaired);
    assert_eq!(vault.vault_name().unwrap(), NAME);
    let library_id = vault.library_id().unwrap();
    assert_eq!(library_id.len(), 16);
    let account = vault
        .add_account("Assets:Checking".into(), "asset".into(), Some("USD".into()))
        .unwrap();
    vault.close();
    assert!(matches!(vault.vault_name(), Err(LdgrError::VaultLocked)));
    // The app finds its Keychain items by the library id before unlocking.
    assert_eq!(
        vault.library_id().unwrap(),
        library_id,
        "readable while locked"
    );
    assert!(matches!(
        handle(tempfile::tempdir().unwrap().path()).library_id(),
        Err(LdgrError::NotFound(_))
    ));

    let unlocked = vault
        .unlock_with_password(
            PASSWORD.into(),
            Some(created.remembered.clone()),
            false,
            vault.lock_generation(),
        )
        .unwrap();
    assert_eq!(unlocked, created, "nothing moved");
    assert_eq!(vault.vault_name().unwrap(), NAME);
    assert_eq!(vault.list_accounts(true).unwrap()[0].id, account);
    {
        let state = vault.lock_state();
        let VaultState::Unlocked { keys, .. } = &*state else {
            panic!("locked")
        };
        assert_eq!(keys.unlocked_by, UnlockedBy::Password);
    }
    let provider = vault.storage_cipher_provider().unwrap();
    assert_eq!(
        provider,
        match PROVIDER {
            Provider::CommonCrypto => "commoncrypto",
            _ => "openssl",
        }
    );
}

#[test]
fn biometric_unlock_verifies_and_raises_remembered() {
    // Spec 007 (S1, FR-005): a stored vault key now proves the header with `KeyHeader::verify`, so it raises the
    // remembered revision like a password unlock.
    let (dir, vault) = library();
    let r1 = remembered(&by_key(&vault, &template().key, false).unwrap());
    vault
        .change_password(PASSWORD.into(), NEW_PASSWORD.into())
        .unwrap();
    // The header is at revision 2; both copies are made to say 1 (as after a crash before the raise).
    set_db_remembered(&vault, r1);
    vault.close();
    let u = vault
        .unlock_with_vault_key(
            template().key.clone(),
            Some(remembered_to_ffi(r1)),
            false,
            vault.lock_generation(),
        )
        .unwrap();
    assert_eq!(u.remembered.revision, 2, "raised to the verified header");
    assert_eq!(db_remembered(&vault).unwrap().revision, 2);
    assert!(!u.must_set_password);
    // A stale key (another library's) is InvalidPassword, and changes nothing: the app forgets it and asks for the
    // password, which checks everything.
    vault.close();
    refused_unchanged(dir.path(), &LdgrError::InvalidPassword, || {
        by_key(&vault, &other_template().key, false)
    });
    refused_unchanged(dir.path(), &LdgrError::InvalidPassword, || {
        by_key(&vault, &other_template().key, true)
    });
    refused_unchanged(dir.path(), &LdgrError::InvalidInput(String::new()), || {
        by_key(&vault, &[0u8; 16], false)
    });
}

#[test]
fn biometric_unlock_refuses_a_changed_or_foreign_header() {
    // Spec 007 (FR-005, SC-003): checked before the library is opened, so nothing changes.
    let (dir, vault) = library();
    edit_header(dir.path(), |h| h[SALT_BYTE] ^= 1);
    refused_unchanged(dir.path(), &LdgrError::InvalidPassword, || {
        by_key(&vault, &template().key, false)
    });
    let (dir, vault) = library();
    std::fs::copy(
        other_template().dir.path().join(HEADER),
        dir.path().join(HEADER),
    )
    .unwrap();
    refused_unchanged(dir.path(), &LdgrError::InvalidPassword, || {
        by_key(&vault, &template().key, false)
    });
}

#[test]
fn biometric_unlock_with_nothing_remembered_pins_the_header() {
    // Spec 007 (plan PD1): with no copy remembered anywhere, a verified header is pinned, as a password unlock pins
    // it; device unlock no longer asks for the password once first.
    let (_dir, vault) = library();
    let before = remembered(&by_key(&vault, &template().key, false).unwrap());
    clear_db_remembered(&vault);
    vault.close();
    let u = vault
        .unlock_with_vault_key(template().key.clone(), None, false, vault.lock_generation())
        .unwrap();
    assert_eq!(remembered(&u), before);
    assert_eq!(db_remembered(&vault), Some(before));
}

#[test]
fn remembered_revision_never_goes_down() {
    let (_dir, vault) = library();
    let r1 = remembered(&by_key(&vault, &template().key, false).unwrap());
    let r2 = Remembered {
        revision: r1.revision + 1,
        commit: [7; 16],
    };
    let state = vault.lock_state();
    let VaultState::Unlocked { conn, .. } = &*state else {
        panic!("locked")
    };
    assert_eq!(raise_remembered(conn, r2).unwrap(), r2, "raised");
    // An older unlock finishing late can't lower it, and gets the higher copy back for the Keychain.
    assert_eq!(raise_remembered(conn, r1).unwrap(), r2);
    assert_eq!(read_remembered(conn).unwrap(), Some(r2));
    // The same revision with another commit is a rollback (K5), and changes nothing.
    let other = Remembered {
        revision: r2.revision,
        commit: [8; 16],
    };
    assert!(matches!(
        raise_remembered(conn, other),
        Err(LdgrError::RolledBack)
    ));
    assert_eq!(read_remembered(conn).unwrap(), Some(r2));
}

#[test]
fn a_pin_raised_during_an_unlock_refuses_the_older_header() {
    // Another handle raises the database copy after this unlock's first check and before its raise: the unlock
    // must check again and refuse its header (K5), not install it.
    let (dir, vault) = library();
    let other = Arc::new(handle(dir.path()));
    let r = remembered(&by_key(&other, &template().key, false).unwrap());
    let higher = Remembered {
        revision: r.revision + 5,
        commit: [9; 16],
    };
    vault.set_hook("before_raise", {
        let other = Arc::clone(&other);
        move || set_db_remembered(&other, higher)
    });
    let err = by_password(&vault, PASSWORD).unwrap_err();
    assert!(matches!(err, LdgrError::RolledBack), "{err:?}");
    assert!(!vault.is_unlocked(), "nothing installed");
}

#[test]
fn working_store_is_encrypted_at_rest() {
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    vault
        .add_account(
            "Assets:SecretBank".into(),
            "asset".into(),
            Some("USD".into()),
        )
        .unwrap();
    vault.close();
    let db = std::fs::read(dir.path().join("library.db")).unwrap();
    assert_ne!(
        &db[..16],
        b"SQLite format 3\0",
        "library.db must be encrypted"
    );
    for name in names(dir.path()) {
        let bytes = std::fs::read(dir.path().join(&name)).unwrap();
        for needle in [&b"Assets:SecretBank"[..], b"sqlite_master", NAME.as_bytes()] {
            assert!(
                !bytes.windows(needle.len()).any(|w| w == needle),
                "{name} shows plaintext"
            );
        }
    }
}

/// K2–K4 reach the person as one error with one message (FR-010).
#[track_caller]
fn one_message(err: &LdgrError) {
    assert!(matches!(err, LdgrError::InvalidPassword), "{err:?}");
    assert_eq!(err.to_string(), LdgrError::InvalidPassword.to_string());
}

#[test]
fn refusal_k2_wrong_password() {
    let (dir, vault) = library();
    let before = snapshot(dir.path());
    one_message(&by_password(&vault, "a wrong made-up password").unwrap_err());
    assert_eq!(snapshot(dir.path()), before);
    assert!(!vault.is_unlocked());
}

#[test]
fn refusal_k3_changed_slot() {
    // Slot contents that don't match their hash.
    let (dir, vault) = library();
    edit_header(dir.path(), |h| h[SALT_BYTE] ^= 1);
    let before = snapshot(dir.path());
    one_message(&by_password(&vault, PASSWORD).unwrap_err());
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn refusal_k4_slot_from_other_library() {
    let (dir, vault) = library();
    let other = std::fs::read(other_template().dir.path().join(HEADER)).unwrap();
    edit_header(dir.path(), |h| {
        h[PASSWORD_SLOT].copy_from_slice(&other[PASSWORD_SLOT]);
    });
    let before = snapshot(dir.path());
    one_message(&by_password(&vault, PASSWORD).unwrap_err());
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn refusal_k1_settings_out_of_limits() {
    let (dir, vault) = library();
    edit_header(dir.path(), |h| {
        h[SETTINGS.start..SETTINGS.start + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    });
    let started = Instant::now();
    refused_unchanged(dir.path(), &LdgrError::InvalidPassword, || {
        by_password(&vault, PASSWORD)
    });
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "refused before any hashing"
    );
}

#[test]
fn refusal_k10_newer_header() {
    let (dir, vault) = library();
    edit_header(dir.path(), |h| h[4] = 1);
    refused_unchanged(dir.path(), &LdgrError::StoreTooNew, || {
        by_password(&vault, PASSWORD)
    });
    refused_unchanged(dir.path(), &LdgrError::StoreTooNew, || {
        by_key(&vault, &template().key, false)
    });
    // Damage rather than a newer version reads as unreadable.
    edit_header(dir.path(), |h| {
        h[4] = 0;
        h[0] = b'X';
    });
    refused_unchanged(dir.path(), &LdgrError::StoreUnreadable, || {
        by_key(&vault, &template().key, false)
    });
}

// ── Interrupted creation (T014) ───────────────────────────────────────────────

#[test]
fn interrupted_creation_after_every_step() {
    for step in [
        Step::CreateMarker,
        Step::CreateFirstRows,
        Step::CreateDatabase,
        Step::CreateHeaderTemp,
        Step::CreateHeader,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let first = handle(dir.path());
        let g = first.lock_generation();
        let pending = first
            .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
            .unwrap();
        let result = crash_after(step, || {
            first.confirm_vault_creation(pending.attempt, pending.recovery_code.clone(), g)
        });
        assert!(result.is_err(), "{step:?}");
        drop(first);

        // After a restart.
        let vault = handle(dir.path());
        if step == Step::CreateHeader {
            assert_eq!(
                vault.store_state().unwrap(),
                FfiStoreState::Vault,
                "{step:?}"
            );
            by_password(&vault, PASSWORD).unwrap();
            assert_eq!(vault.vault_name().unwrap(), NAME);
            vault.close();
            by_code(&vault, &pending.recovery_code).unwrap();
            continue;
        }
        assert_eq!(
            vault.store_state().unwrap(),
            FfiStoreState::Empty,
            "{step:?}"
        );
        assert!(!dir.path().join(HEADER).exists(), "{step:?}");
        // The next creation removes the leftovers and succeeds.
        let (code, _) = create(&vault, NAME);
        assert!(!dir.path().join(CREATE_MARKER).exists(), "{step:?}");
        assert_eq!(
            names(dir.path()),
            ["library.db", "library.db.kchk", HEADER],
            "{step:?}"
        );
        vault.close();
        by_code(&vault, &code).unwrap();
    }
}

/// kafkade-core v0.4.2 (spec 010, FR-024): once the library is at its path, it has the vault's name and the
/// remembered revision. A stop right after it appears, before the key header, finds both.
#[test]
fn new_library_always_has_first_rows() {
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    let g = vault.lock_generation();
    let pending = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    let db_key = {
        let slot = vault.pending_slot();
        let new = &slot.as_ref().unwrap().vault;
        new.vault_key.database_key(&app(), &new.library_id)
    };
    let result = crash_after(Step::CreateDatabase, || {
        vault.confirm_vault_creation(pending.attempt, pending.recovery_code.clone(), g)
    });
    assert!(result.is_err());
    assert!(!dir.path().join(HEADER).exists());
    let opened = kafkade_store::open(
        &dir.path().join("library.db"),
        &db_key,
        &app(),
        PROVIDER,
        Repair::Refuse,
    )
    .unwrap();
    let name: String = opened
        .library
        .query_row("SELECT name FROM vault_metadata WHERE id = 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(name, NAME);
    let remembered = read_remembered(&opened.library).unwrap().unwrap();
    assert_eq!(remembered.revision, 1);
}

/// kafkade-core v0.4.2 (spec 010, FR-025): a failure while the first rows are written leaves none of the library's
/// files, and the next creation succeeds.
#[test]
fn first_rows_failure_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    let g = vault.lock_generation();
    let pending = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    let result = crash_after(Step::CreateFirstRows, || {
        vault.confirm_vault_creation(pending.attempt, pending.recovery_code.clone(), g)
    });
    assert!(matches!(result, Err(LdgrError::Internal)), "{result:?}");
    assert!(
        names(dir.path())
            .iter()
            .all(|n| !n.starts_with("library.db")),
        "{:?}",
        names(dir.path())
    );
    let (code, _) = create(&vault, NAME);
    vault.close();
    by_code(&vault, &code).unwrap();
}

#[test]
fn lock_before_the_header_cancels_creation_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(handle(dir.path()));
    let g = vault.lock_generation();
    let pending = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    // A lock requested at the last point before anything is written.
    let weak = Arc::downgrade(&vault);
    vault.set_hook("create_after_kdf", move || {
        weak.upgrade().unwrap().request_lock();
    });
    assert!(matches!(
        vault.confirm_vault_creation(pending.attempt, pending.recovery_code, g),
        Err(LdgrError::Cancelled)
    ));
    assert_eq!(
        names(dir.path()),
        Vec::<String>::new(),
        "{:?}",
        names(dir.path())
    );
}

#[test]
fn a_foreign_store_appearing_before_creation_survives() {
    // L16 through kafkade-store: the database appears after ldgr's own check.
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    let db = dir.path().join("library.db");
    vault.set_hook("before_store_create", {
        let db = db.clone();
        move || std::fs::write(&db, b"someone else's data").unwrap()
    });
    let g = vault.lock_generation();
    let pending = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    let err = vault
        .confirm_vault_creation(pending.attempt, pending.recovery_code, g)
        .unwrap_err();
    assert!(matches!(err, LdgrError::Conflict(_)), "{err:?}");
    assert_eq!(std::fs::read(&db).unwrap(), b"someone else's data");
    assert_eq!(names(dir.path()), ["library.db"]);
}

#[test]
fn a_store_without_a_header_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("library.db"), b"someone else's data").unwrap();
    let vault = handle(dir.path());
    let g = vault.lock_generation();
    refused_unchanged(dir.path(), &LdgrError::Conflict(String::new()), || {
        vault.begin_vault_creation(PASSWORD.into(), NAME.into(), g)
    });
}

#[test]
fn a_panic_after_the_header_still_returns_a_working_recovery_code() {
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    vault.set_hook("after_header", || panic!("post-publication failure"));
    let (code, unlocked) = create(&vault, NAME);
    assert_eq!(unlocked.remembered.revision, 1);
    assert!(!vault.is_unlocked(), "the best-effort unlock was abandoned");
    vault.set_hook("after_header", || {});
    by_code(&vault, &code).unwrap();
}

// ── Recovery (T024) ───────────────────────────────────────────────────────────

#[test]
fn vault_recovery_code_unlocks_and_requires_new_password() {
    let (_dir, vault) = library();
    let u = by_code(&vault, &template().code).unwrap();
    assert!(u.must_set_password);
    assert_eq!(u.remembered.revision, 1);
    assert!(vault.is_unlocked());
    // Only the name, the library id and a new password until then.
    assert_eq!(vault.vault_name().unwrap(), NAME);
    assert_eq!(vault.library_id().unwrap(), template().library_id);
    assert!(matches!(
        vault.list_accounts(true),
        Err(LdgrError::VaultLocked)
    ));
    assert!(matches!(
        vault.export_vault_key(),
        Err(LdgrError::VaultLocked)
    ));
    assert!(matches!(
        vault.change_password(PASSWORD.into(), NEW_PASSWORD.into()),
        Err(LdgrError::VaultLocked)
    ));
    assert!(matches!(
        vault.set_password_after_recovery("password1234".into()),
        Err(LdgrError::InvalidInput(_))
    ));
    let r = vault
        .set_password_after_recovery(NEW_PASSWORD.into())
        .unwrap();
    assert_eq!(r.revision, 2);
    assert!(vault.list_accounts(true).unwrap().is_empty());
    assert!(matches!(
        vault.set_password_after_recovery(NEW_PASSWORD.into()),
        Err(LdgrError::Conflict(_))
    ));

    vault.close();
    assert!(matches!(
        by_password(&vault, PASSWORD),
        Err(LdgrError::InvalidPassword)
    ));
    by_password(&vault, NEW_PASSWORD).unwrap();
    vault.close();
    assert!(by_code(&vault, &template().code).unwrap().must_set_password);
    vault.close();
    let u = by_key(&vault, &template().key, false).unwrap();
    assert_eq!(u.remembered.revision, 2);
}

#[test]
fn refusal_c1_typo() {
    let (dir, vault) = library();
    let mut chars: Vec<char> = template().code.chars().collect();
    // Past the first character, which carries the code's version.
    let i = (6..chars.len() - 1)
        .find(|&i| chars[i] != '-' && chars[i + 1] != '-' && chars[i] != chars[i + 1])
        .unwrap();
    chars.swap(i, i + 1);
    let swapped: String = chars.into_iter().collect();
    refused_unchanged(dir.path(), &LdgrError::RecoveryCodeTypo, || {
        by_code(&vault, &swapped)
    });
}

#[test]
fn refusal_c2_check_the_code() {
    let (dir, vault) = library();
    let code = &template().code;
    for bad in [
        code[..34].to_string(),
        format!("{code}0"),
        code.replacen(|c: char| c.is_ascii_alphanumeric(), "U", 1),
    ] {
        refused_unchanged(dir.path(), &LdgrError::RecoveryCodeCheck, || {
            by_code(&vault, &bad)
        });
    }
}

#[test]
fn refusal_c3_newer_app() {
    let (dir, vault) = library();
    // The first character carries the code's version in its top two bits.
    let newer = format!("Z{}", &template().code[1..]);
    refused_unchanged(dir.path(), &LdgrError::RecoveryCodeNewerApp, || {
        by_code(&vault, &newer)
    });
}

#[test]
fn refusal_c4_code_from_other_library() {
    let (dir, vault) = library();
    refused_unchanged(dir.path(), &LdgrError::RecoveryCodeDoesntOpen, || {
        by_code(&vault, &other_template().code)
    });
}

// ── Never replaced (T030) ─────────────────────────────────────────────────────

#[test]
fn refusal_l1_unsafe_engine() {
    // Not SQLCipher, or built without key support: can't be built into this crate, which links SQLCipher;
    // kafkade-store's own tests cover the engine rows. Here: the mapping.
    for e in [UnsafeEngine::NotSqlcipher, UnsafeEngine::KeySupportNotBuilt] {
        assert!(matches!(
            open_error(OpenError::UnsafeEngine(e), UnlockedBy::Password),
            LdgrError::StoreUnsafe
        ));
    }
}

#[test]
fn refusal_l2_sqlcipher_too_old() {
    assert!(matches!(
        open_error(
            OpenError::UnsafeEngine(UnsafeEngine::TooOld),
            UnlockedBy::VaultKey
        ),
        LdgrError::StoreUnsafe
    ));
}

#[test]
fn refusal_l19_l20_temporary_files() {
    // kafkade-store keeps SQLite's temporary storage in memory (SQLCipher doesn't encrypt it) and refuses database
    // code that can't (L19, L20). The shipped SQLCipher passes; here: ldgr reports the refusal as unsafe database
    // code, with no reset.
    for by in [
        UnlockedBy::Password,
        UnlockedBy::RecoveryCode,
        UnlockedBy::VaultKey,
    ] {
        assert!(matches!(
            open_error(OpenError::UnsafeEngine(UnsafeEngine::TemporaryFiles), by),
            LdgrError::StoreUnsafe
        ));
    }
}

#[test]
fn refusal_l3_wrong_provider() {
    let (dir, _vault) = library();
    let other = match PROVIDER {
        Provider::CommonCrypto => Provider::OpenSsl,
        _ => Provider::CommonCrypto,
    };
    let before = snapshot(dir.path());
    let err = kafkade_store::open(
        &dir.path().join("library.db"),
        &template_db_key(),
        &app(),
        other,
        Repair::Refuse,
    )
    .unwrap_err();
    assert_eq!(err, OpenError::UnsafeEngine(UnsafeEngine::WrongProvider));
    assert!(matches!(
        open_error(err, UnlockedBy::Password),
        LdgrError::StoreUnsafe
    ));
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn refusal_l4_no_database() {
    let (dir, vault) = library();
    std::fs::remove_file(dir.path().join("library.db")).unwrap();
    std::fs::write(dir.path().join("library.db-journal"), b"made-up journal").unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreUnreadable, || {
        by_key(&vault, &template().key, false)
    });
}

#[test]
fn refusal_l5_empty_file() {
    let (dir, vault) = library();
    std::fs::write(dir.path().join("library.db"), b"").unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreUnreadable, || {
        by_key(&vault, &template().key, false)
    });
}

#[test]
fn refusal_l6_unencrypted_database() {
    let (dir, vault) = library();
    std::fs::remove_file(dir.path().join("library.db")).unwrap();
    rusqlite::Connection::open(dir.path().join("library.db"))
        .unwrap()
        .execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (1);")
        .unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreUnreadable, || {
        by_key(&vault, &template().key, false)
    });
}

#[test]
fn refusal_l7_wrong_key() {
    // Another library's database and key check beside this header: the password proves the header, so the
    // database isn't this vault's.
    let (dir, vault) = library();
    for name in ["library.db", "library.db.kchk"] {
        std::fs::copy(
            other_template().dir.path().join(name),
            dir.path().join(name),
        )
        .unwrap();
    }
    refused_unchanged(dir.path(), &LdgrError::StoreMismatch, || {
        by_password(&vault, PASSWORD)
    });
    // A stale stored key: turn biometric unlock off.
    let (dir, vault) = library();
    refused_unchanged(dir.path(), &LdgrError::InvalidPassword, || {
        by_key(&vault, &other_template().key, false)
    });
}

#[test]
fn refusal_l8_damaged() {
    let (dir, vault) = library();
    let path = dir.path().join("library.db");
    let mut db = std::fs::read(&path).unwrap();
    db[1000] ^= 1;
    std::fs::write(&path, db).unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreDamaged, || {
        by_key(&vault, &template().key, false)
    });
}

#[test]
fn refusal_l9_wrong_key_or_damage() {
    // The header is this vault's, so a stored key passes `KeyHeader::verify` (spec 007); the database is another
    // vault's, so without a key check the store can't tell a wrong key from damage.
    let (dir, vault) = library();
    std::fs::copy(
        other_template().dir.path().join(DATABASE),
        dir.path().join(DATABASE),
    )
    .unwrap();
    std::fs::remove_file(dir.path().join("library.db.kchk")).unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreUnreadable, || {
        by_key(&vault, &template().key, false)
    });
    std::fs::write(dir.path().join("library.db.kchk"), b"not a key check").unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreUnreadable, || {
        by_key(&vault, &template().key, false)
    });
}

#[test]
fn refusal_l10_key_check_repaired() {
    let (dir, vault) = library();
    let kchk = dir.path().join("library.db.kchk");
    let good = std::fs::read(&kchk).unwrap();
    std::fs::remove_file(&kchk).unwrap();
    let before = snapshot(dir.path());
    let u = by_key(&vault, &template().key, false).unwrap();
    assert!(u.key_check_repaired);
    vault.close();
    let mut after = snapshot(dir.path());
    assert!(after.remove("library.db.kchk").is_some(), "a new key check");
    assert_eq!(after, before, "only the key check changed");
    assert_ne!(std::fs::read(&kchk).unwrap(), good, "a new salt");
    // One from another library is repaired too.
    std::fs::copy(other_template().dir.path().join("library.db.kchk"), &kchk).unwrap();
    assert!(
        by_key(&vault, &template().key, false)
            .unwrap()
            .key_check_repaired
    );
}

#[test]
fn refusal_l11_newer_key_check() {
    let (dir, vault) = library();
    let mut newer = b"KCHK\x01".to_vec();
    newer.resize(53, 7);
    std::fs::write(dir.path().join("library.db.kchk"), &newer).unwrap();
    let u = by_key(&vault, &template().key, false).unwrap();
    assert!(!u.key_check_repaired);
    vault.close();
    assert_eq!(
        std::fs::read(dir.path().join("library.db.kchk")).unwrap(),
        newer,
        "left alone"
    );
}

/// A hot journal for the template's database, the way kafkade-store's own tests make one: a tiny cache sends
/// changed pages to the file in the middle of a transaction, and the database and journal are copied then.
fn hot_journal(dir: &Path) {
    let work = tempfile::tempdir().unwrap();
    copy_library(template().dir.path(), work.path());
    let opened = kafkade_store::open(
        &work.path().join("library.db"),
        &template_db_key(),
        &app(),
        PROVIDER,
        Repair::Refuse,
    )
    .unwrap();
    let conn = opened.library;
    conn.execute_batch("PRAGMA cache_size = 2; BEGIN;").unwrap();
    conn.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
         INSERT INTO sync_state (key, value) SELECT 'k' || i, printf('%.500c', 'x') FROM n;",
    )
    .unwrap();
    let journal = work.path().join("library.db-journal");
    assert!(std::fs::metadata(&journal).is_ok_and(|m| m.len() > 0));
    std::fs::copy(work.path().join("library.db"), dir.join("library.db")).unwrap();
    std::fs::copy(&journal, dir.join("library.db-journal")).unwrap();
    conn.execute_batch("ROLLBACK;").unwrap();
}

#[test]
fn refusal_l12_needs_repair() {
    let (dir, vault) = library();
    hot_journal(dir.path());
    refused_unchanged(dir.path(), &LdgrError::StoreNeedsRepair, || {
        by_key(&vault, &template().key, false)
    });
    refused_unchanged(dir.path(), &LdgrError::StoreNeedsRepair, || {
        by_password(&vault, PASSWORD)
    });
}

#[test]
fn refusal_l13_repaired_when_allowed() {
    let (dir, vault) = library();
    hot_journal(dir.path());
    let u = by_key(&vault, &template().key, true).unwrap();
    assert!(u.journal_repaired);
    assert!(vault.list_accounts(true).unwrap().is_empty());
    // The repair ran under the exclusive lease; the session holds the shared one (spec 007, research R2).
    assert!(another_process_finds(dir.path(), "lease-busy"));
    vault.close();
    assert!(!dir.path().join("library.db-journal").exists());
}

#[test]
fn refusal_l14_not_repaired_without_a_matching_key_check() {
    let (dir, vault) = library();
    hot_journal(dir.path());
    std::fs::remove_file(dir.path().join("library.db.kchk")).unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreNeedsRepair, || {
        by_key(&vault, &template().key, true)
    });
    std::fs::copy(
        other_template().dir.path().join("library.db.kchk"),
        dir.path().join("library.db.kchk"),
    )
    .unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreNeedsRepair, || {
        by_key(&vault, &template().key, true)
    });
}

#[test]
fn refusal_l15_busy() {
    let (dir, vault) = library();
    let holder = kafkade_store::open(
        &dir.path().join("library.db"),
        &template_db_key(),
        &app(),
        PROVIDER,
        Repair::Refuse,
    )
    .unwrap()
    .library;
    holder
        .execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE;")
        .unwrap();
    refused_unchanged(dir.path(), &LdgrError::StoreBusy, || {
        by_key(&vault, &template().key, false)
    });
    holder.execute_batch("ROLLBACK;").unwrap();
    drop(holder);
    by_key(&vault, &template().key, false).unwrap();
}

/// Spec 007 (FR-003, D3): the migration runner's busy is busy, and SQLite failures map by category to today's
/// errors, with no new messages.
#[test]
fn store_failures_map_by_category() {
    use kafkade_store::{SqliteFailure, StepId, StoreError};
    let step = StepId {
        set: "ldgr",
        step: 2,
        name: "accounts",
    };
    let migration = |e: StoreError| LdgrError::from(StorageError::Migration(e));
    assert!(matches!(
        migration(StoreError::Busy { at: None }),
        LdgrError::StoreBusy
    ));
    assert!(matches!(
        migration(StoreError::Busy { at: Some(step) }),
        LdgrError::StoreBusy
    ));
    // SQLITE_CORRUPT, SQLITE_FULL, SQLITE_ERROR.
    let failed = |code| StoreError::StepFailed {
        at: step,
        cause: SqliteFailure::from_code(code),
    };
    assert!(matches!(migration(failed(11)), LdgrError::StoreDamaged));
    assert!(matches!(migration(failed(13)), LdgrError::IoError(_)));
    assert!(matches!(migration(failed(1)), LdgrError::StorageError(_)));
    assert!(matches!(
        migration(StoreError::Database(SqliteFailure::from_code(11))),
        LdgrError::StoreDamaged
    ));
    let open = |code| {
        open_error(
            OpenError::Database(SqliteFailure::from_code(code)),
            UnlockedBy::Password,
        )
    };
    assert!(matches!(open(11), LdgrError::StoreDamaged));
    assert!(matches!(open(13), LdgrError::IoError(_)));
    assert!(matches!(open(1), LdgrError::StoreUnreadable));
}

#[test]
fn refusal_l16_creating_over_a_library() {
    for name in [
        "library.db",
        "library.db-journal",
        "library.db-wal",
        "library.db-shm",
        "library.db.kchk",
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(name), b"made-up").unwrap();
        let vault = handle(dir.path());
        let g = vault.lock_generation();
        refused_unchanged(dir.path(), &LdgrError::Conflict(String::new()), || {
            vault.begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        });
    }
    assert!(matches!(
        open_error(OpenError::AlreadyExists, UnlockedBy::Password),
        LdgrError::Conflict(_)
    ));
}

#[test]
fn refusal_l17_newer_key_check_is_never_repaired() {
    // ldgr repairs only a key check kafkade-store reports as needing it; a newer one is left (L11), and
    // repairing it would be refused.
    assert!(matches!(
        open_error(OpenError::KeyCheckNewer, UnlockedBy::Password),
        LdgrError::StoreTooNew
    ));
    let (dir, _vault) = library();
    let mut newer = b"KCHK\x01".to_vec();
    newer.resize(53, 7);
    std::fs::write(dir.path().join("library.db.kchk"), &newer).unwrap();
    let opened = kafkade_store::open(
        &dir.path().join("library.db"),
        &template_db_key(),
        &app(),
        PROVIDER,
        Repair::Refuse,
    )
    .unwrap();
    assert_eq!(
        opened.library.repair_key_check(&template_db_key(), &app()),
        Err(OpenError::KeyCheckNewer)
    );
}

#[test]
fn refusal_l18_repairing_a_matching_key_check() {
    let (dir, vault) = library();
    let kchk = std::fs::read(dir.path().join("library.db.kchk")).unwrap();
    let u = by_key(&vault, &template().key, false).unwrap();
    assert!(!u.key_check_repaired);
    vault.close();
    assert_eq!(
        std::fs::read(dir.path().join("library.db.kchk")).unwrap(),
        kchk
    );
}

#[test]
fn v1_vault_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("vault.ldgr"),
        b"LDGR\x01\x01made-up v1 header",
    )
    .unwrap();
    std::fs::write(dir.path().join("vault.db"), [7u8; 4096]).unwrap();
    std::fs::write(
        dir.path().join("vault.db.plaintext.bak"),
        b"made-up plaintext copy",
    )
    .unwrap();
    let vault = handle(dir.path());
    let before = snapshot(dir.path());
    assert_eq!(vault.store_state().unwrap(), FfiStoreState::Unsupported);
    assert_eq!(
        vault.unsupported_reason(),
        Some(FfiUnsupportedReason::EarlierBuild)
    );
    let g = vault.lock_generation();
    assert!(matches!(
        vault.begin_vault_creation(PASSWORD.into(), NAME.into(), g),
        Err(LdgrError::Conflict(_))
    ));
    assert!(matches!(
        by_password(&vault, PASSWORD),
        Err(LdgrError::NotFound(_))
    ));
    assert!(matches!(
        by_key(&vault, &template().key, false),
        Err(LdgrError::NotFound(_))
    ));
    assert_eq!(snapshot(dir.path()), before, "never opened or changed");
    assert_eq!(vault.reset_vault().unwrap(), FfiStoreState::Empty);
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn opening_never_creates_or_empties_a_store() {
    let (dir, vault) = library();
    let db = dir.path().join("library.db");
    std::fs::remove_file(&db).unwrap();
    assert!(matches!(
        by_key(&vault, &template().key, false),
        Err(LdgrError::StoreUnreadable)
    ));
    assert!(!db.exists(), "no empty store was created");
    std::fs::write(&db, b"").unwrap();
    assert!(matches!(
        by_key(&vault, &template().key, false),
        Err(LdgrError::StoreUnreadable)
    ));
    assert_eq!(std::fs::metadata(&db).unwrap().len(), 0, "left untouched");
    assert!(!vault.is_unlocked());
}

#[test]
fn only_confirmed_damage_routes_to_reset() {
    let reset = |e: &LdgrError| {
        matches!(
            e,
            LdgrError::StoreUnreadable | LdgrError::StoreDamaged | LdgrError::StoreMismatch
        )
    };
    for by in [UnlockedBy::Password, UnlockedBy::VaultKey] {
        for e in [
            OpenError::NotFound,
            OpenError::NotEncrypted,
            OpenError::ProbablyDamaged,
            OpenError::WrongKeyOrDamaged,
        ] {
            assert!(reset(&open_error(e, by)), "{e:?}");
        }
        for e in [
            OpenError::NeedsRepair,
            OpenError::Busy,
            OpenError::KeyCheckNewer,
            OpenError::UnsafeEngine(UnsafeEngine::WrongProvider),
        ] {
            assert!(!reset(&open_error(e, by)), "{e:?}");
        }
    }
    assert!(matches!(
        open_error(OpenError::ProbablyWrongKey, UnlockedBy::Password),
        LdgrError::StoreMismatch
    ));
    assert!(matches!(
        open_error(OpenError::ProbablyWrongKey, UnlockedBy::VaultKey),
        LdgrError::InvalidPassword
    ));
    // A store from a newer build or another program isn't damage either way.
    let migration = |e| LdgrError::from(ldgr_core::storage::error::StorageError::Migration(e));
    assert!(matches!(
        migration(kafkade_store::StoreError::Ahead { found: 2, known: 1 }),
        LdgrError::StoreTooNew
    ));
    assert!(matches!(
        migration(kafkade_store::StoreError::AnotherSet),
        LdgrError::StoreUnreadable
    ));
}

/// Spec 007 (S9, FR-006, SC-004, row L29): a library that is newer than this build once its journal is rolled back
/// is refused in the same open, with the rollback as the only change: no remembered revision raised, no key check
/// repaired, no migration.
#[test]
fn a_rolled_back_library_is_judged_before_anything_changes() {
    let (dir, vault) = library();
    let newer = schema::MIGRATIONS.last_step() + 1;
    let db = dir.path().join(DATABASE);
    {
        let conn = kafkade_store::open(&db, &template_db_key(), &app(), PROVIDER, Repair::Refuse)
            .unwrap()
            .library;
        // Nothing remembered: an unlock that went on past the rollback would write it.
        conn.execute_batch(&format!(
            "PRAGMA user_version = {newer}; DELETE FROM key_header_state;"
        ))
        .unwrap();
    }
    let contents = |db: &Path| {
        let conn = kafkade_store::open(db, &template_db_key(), &app(), PROVIDER, Repair::Refuse)
            .unwrap()
            .library;
        let step: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        let rows: u32 = conn
            .query_row("SELECT COUNT(*) FROM sync_state", [], |r| r.get(0))
            .unwrap();
        (step, rows, read_remembered(&conn).unwrap())
    };
    let committed = contents(&db);
    // A change in flight that would make it current again, left with its journal (as `hot_journal` does).
    let work = tempfile::tempdir().unwrap();
    copy_library(dir.path(), work.path());
    let conn = kafkade_store::open(
        &work.path().join(DATABASE),
        &template_db_key(),
        &app(),
        PROVIDER,
        Repair::Refuse,
    )
    .unwrap()
    .library;
    conn.execute_batch(&format!(
        "PRAGMA cache_size = 2; BEGIN; PRAGMA user_version = {};",
        newer - 1
    ))
    .unwrap();
    conn.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
         INSERT INTO sync_state (key, value) SELECT 'k' || i, printf('%.500c', 'x') FROM n;",
    )
    .unwrap();
    let journal = work.path().join("library.db-journal");
    assert!(std::fs::metadata(&journal).is_ok_and(|m| m.len() > 0));
    std::fs::copy(work.path().join(DATABASE), &db).unwrap();
    std::fs::copy(&journal, dir.path().join("library.db-journal")).unwrap();
    conn.execute_batch("ROLLBACK;").unwrap();
    let before = snapshot(dir.path());

    assert!(matches!(
        by_key(&vault, &template().key, true),
        Err(LdgrError::StoreTooNew)
    ));
    assert!(!vault.is_unlocked());
    // SQLCipher writes each page with a fresh IV, so the rolled-back file differs in bytes: compare its contents.
    let after = snapshot(dir.path());
    assert!(!after.contains_key("library.db-journal"));
    for name in [HEADER, "library.db.kchk"] {
        assert_eq!(after[name], before[name], "{name}");
    }
    assert_eq!(contents(&db), committed, "the rollback, and nothing else");
}

#[test]
fn a_store_from_a_newer_build_is_refused_without_changes() {
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    {
        let state = vault.lock_state();
        let VaultState::Unlocked { conn, .. } = &*state else {
            panic!("locked")
        };
        conn.execute_batch("PRAGMA user_version = 2;").unwrap();
    }
    vault.close();
    refused_unchanged(dir.path(), &LdgrError::StoreTooNew, || {
        by_key(&vault, &template().key, false)
    });
}

#[test]
fn reset_is_explicit_and_refused_while_the_vault_is_open() {
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    assert!(matches!(vault.reset_vault(), Err(LdgrError::Conflict(_))));
    // Another handle can't reset while this one has it open.
    let other = handle(dir.path());
    assert!(matches!(other.reset_vault(), Err(LdgrError::Conflict(_))));
    vault.close();
    assert_eq!(other.reset_vault().unwrap(), FfiStoreState::Empty);
    // Nothing of the vault is left, the lease's file included, and the folder went with it (spec 009, D2).
    assert!(!dir.path().exists(), "the empty vault folder is removed");
    assert_eq!(other.store_state().unwrap(), FfiStoreState::Empty);
    assert!(by_key(&vault, &template().key, false).is_err());
}

#[test]
fn reset_removes_library_and_v1_files() {
    let (dir, vault) = library();
    // Exact names only (spec 004, FR-005): ldgr's and kafkade-store's leftovers go; look-alikes stay.
    for name in [
        PENDING_HEADER,
        "library.khdr.tmp-0123456789abcdef0123456789abcdef",
        "library.db-journal",
        "library.db.creating-0123456789abcdef",
        "library.db.creating-0123456789abcdef-journal",
        "library.db.kchk.tmp-0123456789abcdef",
        CREATE_MARKER,
        "vault.ldgr",
        "vault.db",
        "vault.db.plaintext.bak",
        "vault.db.creating",
    ] {
        std::fs::write(dir.path().join(name), b"made-up").unwrap();
    }
    for name in LOOK_ALIKES {
        std::fs::write(dir.path().join(name), b"not the vault's").unwrap();
    }
    std::fs::write(dir.path().join("notes.txt"), b"not the vault's").unwrap();
    assert_eq!(vault.reset_vault().unwrap(), FfiStoreState::Empty);
    let mut kept: Vec<String> = LOOK_ALIKES.iter().map(|n| (*n).to_string()).collect();
    kept.push("notes.txt".into());
    kept.sort();
    assert_eq!(names(dir.path()), kept);
    // `names` leaves the lease's file out: it went too, and the folder stays for the other names (spec 009).
    assert!(!dir.path().join(lease_name()).exists());
}

/// Spec 009 (FR-005, FR-007): kafkade-store's removal stops at a name it can't remove (here a folder where the key
/// check would be). The error names no path or file, nothing opens, and once the obstacle is gone a reset finishes.
#[test]
fn reset_whose_removal_stops_reports_without_a_path() {
    let (dir, vault) = library();
    let kchk = dir.path().join("library.db.kchk");
    std::fs::remove_file(&kchk).unwrap();
    std::fs::create_dir(&kchk).unwrap();
    std::fs::write(kchk.join("in the way"), b"made-up").unwrap();
    let Err(LdgrError::IoError(message)) = vault.reset_vault() else {
        panic!("a stopped removal is an I/O error");
    };
    for text in [
        dir.path().to_string_lossy().as_ref(),
        "library",
        "kchk",
        "lease",
    ] {
        assert!(!message.contains(text), "{message}");
    }
    assert_ne!(vault.store_state().unwrap(), FfiStoreState::Vault);
    assert!(by_key(&vault, &template().key, false).is_err());
    std::fs::remove_dir_all(&kchk).unwrap();
    assert_eq!(vault.reset_vault().unwrap(), FfiStoreState::Empty);
    assert!(!dir.path().exists(), "nothing of the vault is left");
}

/// Names that only start like the library's files or leftovers: nothing removes them (spec 004, SC-003).
const LOOK_ALIKES: [&str; 5] = [
    "library.db.creating-xyz",
    "library.db.creating-0123456789abcdef0",
    "library.khdr.tmp-1",
    "library.khdr.tmp-0123456789abcdef0123456789abcdeg",
    "library.notes",
];

#[test]
fn creation_leftovers_are_removed_by_exact_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    // An interrupted creation: the marker, no header, the library's files and every kind of leftover.
    for name in [
        CREATE_MARKER,
        "library.db",
        "library.db-journal",
        "library.db-wal",
        "library.db-shm",
        "library.db.kchk",
        "library.db.creating-0123456789abcdef",
        "library.db.creating-0123456789abcdef-journal",
        "library.db.kchk.tmp-0123456789abcdef",
        PENDING_HEADER,
        "library.khdr.tmp-0123456789abcdef0123456789abcdef",
    ] {
        std::fs::write(path(name), b"made-up").unwrap();
    }
    // The old attempt's lease's file goes with its library (spec 009); the new attempt takes its own.
    std::fs::write(path(&lease_name()), b"").unwrap();
    for name in LOOK_ALIKES {
        std::fs::write(path(name), b"not the vault's").unwrap();
    }
    let vault = handle(dir.path());
    assert_eq!(vault.store_state().unwrap(), FfiStoreState::Empty);
    let (code, _) = create(&vault, NAME);
    for name in LOOK_ALIKES {
        assert_eq!(
            std::fs::read(path(name)).unwrap(),
            b"not the vault's",
            "{name}"
        );
    }
    let mut expected: Vec<String> = LOOK_ALIKES.iter().map(|n| (*n).to_string()).collect();
    expected.extend(["library.db", "library.db.kchk", HEADER].map(String::from));
    expected.sort();
    assert_eq!(names(dir.path()), expected);
    assert!(path(&lease_name()).exists(), "the new vault's lease");
    vault.close();
    by_code(&vault, &code).unwrap();
}

/// Spec 009 (FR-008): a creation that fails after publishing the library (a lock requested before the header)
/// removes that library through kafkade-store, the lease's file included, and its marker; the next one succeeds.
#[test]
fn a_failed_creation_removes_what_it_published() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(handle(dir.path()));
    let g = vault.lock_generation();
    let pending = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    let weak = Arc::downgrade(&vault);
    vault.set_hook("before_store_create", move || {
        weak.upgrade().unwrap().request_lock();
    });
    assert!(matches!(
        vault.confirm_vault_creation(pending.attempt, pending.recovery_code, g),
        Err(LdgrError::Cancelled)
    ));
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert!(left.is_empty(), "{} names left", left.len());

    let again = handle(dir.path());
    assert_eq!(again.store_state().unwrap(), FfiStoreState::Empty);
    let (code, _) = create(&again, NAME);
    again.close();
    by_code(&again, &code).unwrap();
}

#[test]
fn a_foreign_store_appearing_between_the_two_steps_survives() {
    // FR-006: kafkade-store's inspection refuses a library file that appeared after `begin_vault_creation`.
    let dir = tempfile::tempdir().unwrap();
    let vault = handle(dir.path());
    let g = vault.lock_generation();
    let pending = vault
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    std::fs::write(dir.path().join("library.db-wal"), b"someone else's log").unwrap();
    refused_unchanged(dir.path(), &LdgrError::Conflict(String::new()), || {
        vault.confirm_vault_creation(pending.attempt, pending.recovery_code.clone(), g)
    });
}

// ── Rows L27 and L28 (spec 004) ───────────────────────────────────────────────

/// A second process for these tests (`kafkade_testkit::child`, spec 007 S18). Its role is
/// `<what>:<vault key hex>:<library id hex>`; its folder is the vault's. `busy` and `opens` open the library with
/// kafkade-store and check the result before saying ready; `holds-vault` unlocks the vault through an `LdgrVault` and
/// keeps it open; `creating` holds the library's exclusive lease, as a creation in progress does; `lease-busy` checks
/// that it can't take that lease.
#[test]
fn child_process() {
    let Some((role, dir)) = kafkade_testkit::child::role() else {
        return;
    };
    let mut parts = role.split(':');
    let what = parts.next().unwrap().to_string();
    let key: [u8; 32] = from_hex(parts.next().unwrap());
    let id: [u8; 16] = from_hex(parts.next().unwrap());
    let db = dir.join(DATABASE);
    let mut held_vault = None;
    let mut held_lease = None;
    match what.as_str() {
        "busy" | "opens" => {
            let db_key = VaultKey::from_bytes(&key)
                .database_key(&app(), &kafkade_crypt::LibraryId::from_bytes(id));
            let result = kafkade_store::open(&db, &db_key, &app(), PROVIDER, Repair::Refuse);
            if what == "busy" {
                assert_eq!(result.err(), Some(OpenError::Busy));
            } else {
                assert!(result.is_ok(), "{:?}", result.err());
            }
        }
        "holds-vault" => {
            let vault = handle(&dir);
            by_key(&vault, &key, false).unwrap();
            held_vault = Some(vault);
        }
        "creating" => held_lease = Some(Lease::exclusive(&db, Duration::ZERO).unwrap()),
        "lease-busy" => assert!(matches!(
            Lease::exclusive(&db, Duration::ZERO),
            Err(LeaseError::Busy)
        )),
        other => panic!("unknown role {other}"),
    }
    kafkade_testkit::child::ready();
    kafkade_testkit::child::wait_until_done();
    if let Some(vault) = held_vault {
        vault.close();
    }
    drop(held_lease);
}

fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn from_hex<const N: usize>(text: &str) -> [u8; N] {
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

/// Starts [`child_process`] as `what` on the template's vault at `dir`; it holds its role until dropped.
fn second_process(dir: &Path, what: &str) -> kafkade_testkit::child::Child {
    let t = template();
    let role = format!("{what}:{}:{}", to_hex(&t.key), to_hex(&t.library_id));
    kafkade_testkit::child::Child::start("vault::tests::child_process", &role, dir)
}

/// Whether another process opening the template's library at `dir` finds what `expect` says ("busy" or "opens"):
/// the child checks before it says it's ready, so a wrong result fails here. SQLite shares locks between the
/// connections of one process, so only another process can see them dropped.
fn another_process_finds(dir: &Path, expect: &str) -> bool {
    drop(second_process(dir, expect));
    true
}

/// Spec 007 (FR-004, SC-002): the library's lease, held by another process. A vault open there can't be reset here;
/// creating over it keeps today's conflict; a creation in progress there makes one here busy. Nothing changes.
#[test]
fn another_process_holding_the_vault_keeps_it() {
    let (dir, vault) = library();
    let before = snapshot(dir.path());
    let holder = second_process(dir.path(), "holds-vault");
    assert!(matches!(vault.reset_vault(), Err(LdgrError::Conflict(_))));
    let g = vault.lock_generation();
    assert!(matches!(
        vault.begin_vault_creation(PASSWORD.into(), NAME.into(), g),
        Err(LdgrError::Conflict(_))
    ));
    // Opening beside it works: the lease is shared while a vault is open.
    by_key(&vault, &template().key, false).unwrap();
    vault.close();
    drop(holder);
    assert_eq!(snapshot(dir.path()), before);

    let empty = tempfile::tempdir().unwrap();
    let creating = second_process(empty.path(), "creating");
    let fresh = handle(empty.path());
    let g = fresh.lock_generation();
    let pending = fresh
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    let before = snapshot(empty.path());
    assert!(matches!(
        fresh.confirm_vault_creation(pending.attempt, pending.recovery_code.clone(), g),
        Err(LdgrError::StoreBusy)
    ));
    assert_eq!(snapshot(empty.path()), before);
    drop(creating);
    // A refused attempt is discarded (only a mistyped code keeps it); a new one goes through.
    let g = fresh.lock_generation();
    let pending = fresh
        .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
        .unwrap();
    fresh
        .confirm_vault_creation(pending.attempt, pending.recovery_code, g)
        .unwrap();
}

/// Spec 007 (US2): two handles in one process, as the Mac's windows are, both open the vault, and a password change
/// in one builds on the other's (research R3).
#[test]
fn two_handles_share_the_vault_and_its_changes() {
    let (dir, first) = library();
    let second = handle(dir.path());
    by_key(&first, &template().key, false).unwrap();
    by_key(&second, &template().key, false).unwrap();
    let changed = "a different passphrase for the second change, long enough";
    let third = "yet another passphrase, for the third change, also long";
    first
        .change_password(PASSWORD.into(), changed.into())
        .unwrap();
    second
        .change_password(changed.into(), third.into())
        .unwrap();
    first.close();
    second.close();
    by_password(&first, third).unwrap();
}

#[test]
fn refusal_l28_an_open_library_keeps_its_locks() {
    let (dir, _vault) = library();
    assert!(another_process_finds(dir.path(), "opens"));
    // A write in flight in this process, as a save holds it.
    let holder = kafkade_store::open(
        &dir.path().join(DATABASE),
        &template_db_key(),
        &app(),
        PROVIDER,
        Repair::Refuse,
    )
    .unwrap()
    .library
    .into_connection();
    holder
        .execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE;")
        .unwrap();
    assert!(another_process_finds(dir.path(), "busy"));
    // ldgr opens the library again in this process, through another handle, and is refused.
    let other = handle(dir.path());
    assert!(matches!(
        by_password(&other, PASSWORD),
        Err(LdgrError::StoreBusy)
    ));
    assert!(
        another_process_finds(dir.path(), "busy"),
        "opening released this process's locks"
    );
    holder.execute_batch("ROLLBACK;").unwrap();
    drop(holder);
    assert!(another_process_finds(dir.path(), "opens"));
}

#[test]
fn refusal_l27_wal_with_a_stray_journal() {
    let (dir, vault) = library();
    let db = dir.path().join(DATABASE);
    {
        let conn = kafkade_store::open(&db, &template_db_key(), &app(), PROVIDER, Repair::Refuse)
            .unwrap()
            .library
            .into_connection();
        let mode: String = conn
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }
    std::fs::write(dir.path().join("library.db-journal"), b"").unwrap();
    // A refusal leaves every file as it was, and its read-only check creates no log or index.
    refused_unchanged(dir.path(), &LdgrError::InvalidPassword, || {
        by_key(&vault, &[7u8; 32], false)
    });
    by_password(&vault, PASSWORD).unwrap();
    assert_eq!(vault.vault_name().unwrap(), NAME);
}

// ── Changes (T033) ────────────────────────────────────────────────────────────

#[test]
fn change_password_replaces_only_its_slot() {
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    let before = std::fs::read(dir.path().join(HEADER)).unwrap();
    let r = vault
        .change_password(PASSWORD.into(), NEW_PASSWORD.into())
        .unwrap();
    assert_eq!(r.revision, 2);
    assert_eq!(
        db_remembered(&vault),
        Some(remembered_from_ffi(&r).unwrap())
    );
    let after = std::fs::read(dir.path().join(HEADER)).unwrap();
    assert_eq!(after[RECOVERY_SLOT], before[RECOVERY_SLOT]);
    assert_ne!(after[PASSWORD_SLOT], before[PASSWORD_SLOT]);
    assert!(!dir.path().join(PENDING_HEADER).exists());
    vault.close();
    assert!(matches!(
        by_password(&vault, PASSWORD),
        Err(LdgrError::InvalidPassword)
    ));
    assert_eq!(by_password(&vault, NEW_PASSWORD).unwrap().remembered, r);
    vault.close();
    by_code(&vault, &template().code).unwrap();
    vault.close();
    by_key(&vault, &template().key, false).unwrap();
}

#[test]
fn new_code_replaces_only_its_slot() {
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    let before = std::fs::read(dir.path().join(HEADER)).unwrap();
    let g = vault.lock_generation();
    let pending = vault.begin_new_recovery_code(PASSWORD.into(), g).unwrap();
    assert_ne!(pending.recovery_code, template().code);
    assert_eq!(
        std::fs::read(dir.path().join(HEADER)).unwrap(),
        before,
        "nothing written yet"
    );
    assert!(matches!(
        vault.confirm_new_recovery_code(pending.attempt, template().code.clone(), g),
        Err(LdgrError::RecoveryCodeDoesntOpen)
    ));
    assert!(matches!(
        vault.confirm_new_recovery_code(pending.attempt, pending.recovery_code[..10].into(), g),
        Err(LdgrError::RecoveryCodeCheck)
    ));
    let r = vault
        .confirm_new_recovery_code(pending.attempt, pending.recovery_code.clone(), g)
        .unwrap();
    assert_eq!(r.revision, 2);
    let after = std::fs::read(dir.path().join(HEADER)).unwrap();
    assert_eq!(after[PASSWORD_SLOT], before[PASSWORD_SLOT]);
    assert_ne!(after[RECOVERY_SLOT], before[RECOVERY_SLOT]);
    vault.close();
    // C8: the old code, after a new one was made.
    refused_unchanged(dir.path(), &LdgrError::RecoveryCodeDoesntOpen, || {
        by_code(&vault, &template().code)
    });
    by_code(&vault, &pending.recovery_code).unwrap();
    vault.close();
    by_password(&vault, PASSWORD).unwrap();
}

/// C8 on its own: an old code after a new one.
#[test]
fn refusal_c8_old_code_after_new() {
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    let g = vault.lock_generation();
    let pending = vault.begin_new_recovery_code(PASSWORD.into(), g).unwrap();
    vault
        .confirm_new_recovery_code(pending.attempt, pending.recovery_code, g)
        .unwrap();
    vault.close();
    refused_unchanged(dir.path(), &LdgrError::RecoveryCodeDoesntOpen, || {
        by_code(&vault, &template().code)
    });
}

#[test]
fn changes_need_the_current_password() {
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    let before = snapshot(dir.path());
    assert!(matches!(
        vault.change_password("a wrong made-up password".into(), NEW_PASSWORD.into()),
        Err(LdgrError::InvalidPassword)
    ));
    assert!(matches!(
        vault.change_password(PASSWORD.into(), "password1234".into()),
        Err(LdgrError::InvalidInput(_))
    ));
    let g = vault.lock_generation();
    assert!(matches!(
        vault.begin_new_recovery_code("a wrong made-up password".into(), g),
        Err(LdgrError::InvalidPassword)
    ));
    assert!(matches!(
        vault.begin_new_recovery_code(PASSWORD.into(), g + 1),
        Err(LdgrError::Cancelled)
    ));
    assert!(vault.pending_code_slot().is_none());
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn lock_discards_pending_code_change() {
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    let g = vault.lock_generation();
    let pending = vault.begin_new_recovery_code(PASSWORD.into(), g).unwrap();
    vault.close();
    assert!(vault.pending_code_slot().is_none());
    let before = snapshot(dir.path());
    by_key(&vault, &template().key, false).unwrap();
    let g2 = vault.lock_generation();
    assert!(matches!(
        vault.confirm_new_recovery_code(pending.attempt, pending.recovery_code.clone(), g2),
        Err(LdgrError::Cancelled)
    ));
    assert!(matches!(
        vault.confirm_new_recovery_code(pending.attempt, pending.recovery_code.clone(), g),
        Err(LdgrError::Cancelled)
    ));
    // Cancel discards too.
    let p = vault.begin_new_recovery_code(PASSWORD.into(), g2).unwrap();
    vault.cancel_new_recovery_code();
    assert!(matches!(
        vault.confirm_new_recovery_code(p.attempt, p.recovery_code, g2),
        Err(LdgrError::Cancelled)
    ));
    vault.close();
    assert_eq!(snapshot(dir.path()), before);
    by_code(&vault, &template().code).unwrap();
}

#[test]
fn pending_header_is_discarded_at_open() {
    let (dir, vault) = library();
    let header = std::fs::read(dir.path().join(HEADER)).unwrap();
    std::fs::write(
        dir.path().join(PENDING_HEADER),
        b"a change that never counted",
    )
    .unwrap();
    assert_eq!(vault.store_state().unwrap(), FfiStoreState::Vault);
    by_key(&vault, &template().key, false).unwrap();
    assert!(!dir.path().join(PENDING_HEADER).exists());
    assert_eq!(std::fs::read(dir.path().join(HEADER)).unwrap(), header);
}

#[test]
fn interrupted_change_after_every_step() {
    for step in [Step::ChangePending, Step::ChangeRenamed] {
        let (dir, vault) = library();
        by_key(&vault, &template().key, false).unwrap();
        let result = crash_after(step, || {
            vault.change_password(PASSWORD.into(), NEW_PASSWORD.into())
        });
        assert!(result.is_err(), "{step:?}");
        drop(vault);
        let vault = handle(dir.path());
        if step == Step::ChangePending {
            // The old header stays; the pending one never counted and goes at open.
            assert!(dir.path().join(PENDING_HEADER).exists());
            by_password(&vault, PASSWORD).unwrap();
            assert!(!dir.path().join(PENDING_HEADER).exists());
        } else {
            // The new header counts; the next password unlock raises the database copy.
            assert!(matches!(
                by_password(&vault, PASSWORD),
                Err(LdgrError::InvalidPassword)
            ));
            let u = by_password(&vault, NEW_PASSWORD).unwrap();
            assert_eq!(u.remembered.revision, 2);
        }
        vault.close();
        by_code(&vault, &template().code).unwrap();
    }

    // A new code interrupted before the rename: the old code still opens.
    let (dir, vault) = library();
    by_key(&vault, &template().key, false).unwrap();
    let g = vault.lock_generation();
    let p = vault.begin_new_recovery_code(PASSWORD.into(), g).unwrap();
    let result = crash_after(Step::ChangePending, || {
        vault.confirm_new_recovery_code(p.attempt, p.recovery_code.clone(), g)
    });
    assert!(result.is_err());
    drop(vault);
    let vault = handle(dir.path());
    by_code(&vault, &template().code).unwrap();
    vault.close();
    assert!(matches!(
        by_code(&vault, &p.recovery_code),
        Err(LdgrError::RecoveryCodeDoesntOpen)
    ));
}

// ── Measurement (T038) ────────────────────────────────────────────────────────

/// Host baseline for kafkade-core's password hashing (FR-024): 10 creations and 10 unlocks at
/// `HashingSettings::DEFAULT` (1 lane) and at 4 lanes. Run with
/// `cargo test -p ldgr-ffi --release key_header_unlock_baseline -- --ignored --nocapture`.
#[test]
#[ignore = "performance measurement"]
fn key_header_unlock_baseline() {
    let app = app();
    let password = kafkade_crypt::NewPassword::new(PASSWORD).unwrap();
    let unlock = kafkade_crypt::Password::new(PASSWORD).unwrap();
    let stats = |mut ms: Vec<f64>| {
        ms.sort_by(f64::total_cmp);
        (ms[ms.len() / 2], ms[ms.len() - 1])
    };
    for (lanes, settings) in [
        (1, HashingSettings::DEFAULT),
        (4, HashingSettings::new(131_072, 3, 4).unwrap()),
    ] {
        let mut create_ms = Vec::new();
        let mut unlock_ms = Vec::new();
        let mut header = None;
        for _ in 0..10 {
            let t = Instant::now();
            let vault = kafkade_crypt::create_vault(&app, &password, settings, 0).unwrap();
            create_ms.push(t.elapsed().as_secs_f64() * 1000.0);
            header = Some(vault.header);
        }
        let header = header.unwrap();
        for _ in 0..10 {
            let t = Instant::now();
            header.unlock_with_password(&app, &unlock).unwrap();
            unlock_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let (median, max) = stats(create_ms);
        println!("VAULT create lanes={lanes} median={median:.0}ms max={max:.0}ms");
        let (median, max) = stats(unlock_ms);
        println!("VAULT unlock lanes={lanes} median={median:.0}ms max={max:.0}ms");
    }
}

/// Host baseline for writing a new vault (spec 004, SC-002): 10 confirmed creations, timing only the second step
/// (creating the library, its name, the header and the unlock after it), since password hashing is the first's.
/// `cargo test -p ldgr-ffi --release vault_creation_write_baseline -- --ignored --nocapture`.
#[test]
#[ignore = "performance measurement"]
fn vault_creation_write_baseline() {
    let mut ms = Vec::new();
    for _ in 0..10 {
        let dir = tempfile::tempdir().unwrap();
        let vault = handle(dir.path());
        let g = vault.lock_generation();
        let pending = vault
            .begin_vault_creation(PASSWORD.into(), NAME.into(), g)
            .unwrap();
        let t = Instant::now();
        vault
            .confirm_vault_creation(pending.attempt, pending.recovery_code, g)
            .unwrap();
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    ms.sort_by(f64::total_cmp);
    println!(
        "VAULT write median={:.1}ms max={:.1}ms",
        ms[ms.len() / 2],
        ms[ms.len() - 1]
    );
}

// ── Redaction (T041) ──────────────────────────────────────────────────────────

/// The Display and Debug text of every error the vault's refusals produce, and the record that crosses the FFI
/// after an unlock, with the made-up secrets none of them may hold. Shared with the C2 check in `shared_checks`.
fn error_texts() -> (Vec<String>, Vec<Vec<u8>>) {
    let t = template();
    let wrong = "my-secret-made-up-password-41";
    let (dir, vault) = library();
    let mut errors: Vec<LdgrError> = vec![
        by_password(&vault, wrong).unwrap_err(),
        by_code(&vault, &swap_neighbours(&t.code)).unwrap_err(),
        by_code(&vault, &other_template().code).unwrap_err(),
        by_key(&vault, &other_template().key, false).unwrap_err(),
    ];
    let g = vault.lock_generation();
    errors.push(
        vault
            .begin_vault_creation(wrong.into(), NAME.into(), g)
            .unwrap_err(),
    );
    by_key(&vault, &t.key, false).unwrap();
    errors.push(
        vault
            .change_password(wrong.into(), wrong.into())
            .unwrap_err(),
    );
    errors.push(
        vault
            .change_password(PASSWORD.into(), "password1234".into())
            .unwrap_err(),
    );
    errors.push(
        vault
            .begin_new_recovery_code(wrong.into(), g + 1)
            .unwrap_err(),
    );
    vault.close();
    edit_header(dir.path(), |h| h[SALT_BYTE] ^= 1);
    errors.push(by_password(&vault, PASSWORD).unwrap_err());
    // Every mapping, too.
    for e in [
        OpenError::UnsafeEngine(UnsafeEngine::NotSqlcipher),
        OpenError::NotFound,
        OpenError::NotEncrypted,
        OpenError::ProbablyWrongKey,
        OpenError::ProbablyDamaged,
        OpenError::WrongKeyOrDamaged,
        OpenError::NeedsRepair,
        OpenError::Busy,
        OpenError::AlreadyExists,
        OpenError::KeyCheckNewer,
        OpenError::CantWrite,
        OpenError::File(std::io::ErrorKind::Other),
        OpenError::Database(kafkade_store::SqliteFailure::from_code(26)),
    ] {
        errors.push(open_error(e, UnlockedBy::Password));
    }
    for e in [
        kafkade_crypt::CodeError::CheckTheCode,
        kafkade_crypt::CodeError::NewerAppNeeded,
        kafkade_crypt::CodeError::TypingError,
        kafkade_crypt::CodeError::NotARecoveryCode,
    ] {
        errors.push(code_error(e));
    }
    for e in [
        CryptError::UnlockFailed,
        CryptError::RandomUnavailable,
        CryptError::RolledBack,
        CryptError::NotCurrent,
        CryptError::LimitReached,
    ] {
        errors.push(crypt_error(e));
    }

    let compact: String = t.code.chars().filter(|c| *c != '-').collect();
    let secrets: Vec<Vec<u8>> = vec![
        PASSWORD.into(),
        wrong.into(),
        t.code.clone().into(),
        compact.into(),
        other_template().code.clone().into(),
        t.key.clone(),
        other_template().key.clone(),
    ];
    assert!(errors.len() > 30);
    let mut texts: Vec<String> = errors.iter().map(|e| format!("{e} {e:?}")).collect();
    // The records that cross the FFI with secrets are Swift's to redact; the others carry none. The header is put
    // back first: a stored key now checks it (spec 007).
    std::fs::copy(template().dir.path().join(HEADER), dir.path().join(HEADER)).unwrap();
    let unlocked = by_key(&vault, &t.key, false).unwrap();
    texts.push(format!("{unlocked:?}"));
    (texts, secrets)
}

#[test]
fn errors_carry_no_secrets() {
    let (texts, secrets) = error_texts();
    let secrets: Vec<&[u8]> = secrets.iter().map(Vec::as_slice).collect();
    for text in &texts {
        assert!(!leaks(text, &secrets), "{text}");
    }
}

// The shared checks C1–C4 (kafkade-testkit, T048).
#[path = "shared_checks.rs"]
mod shared_checks;
