//! The shared checks C1–C4 (kafkade-testkit's README and contract, spec 003 T048), run on ldgr's own journeys as
//! kafkade-testkit's `example_app` runs them on a made-up app. Everything here is made up: the passwords, the vault
//! name and the ledger content, which carries [`MARKER`] in every piece.
//!
//! - C1 and C2: after creating, unlocking, adding ledger content, changing the password and the recovery code and
//!   locking, nothing in the vault folder holds the marker, a password, a recovery code, the vault key or the
//!   database key; and no error text holds a secret.
//! - C3 and C4: creating, unlocking and a save, each stopped at every named point and at seeded ticks from SQLite's
//!   progress handler, leave a vault that opens (or needs repair) with the state from before or after, or no vault
//!   before creation publishes its header, and nothing readable.
//!
//! The recovery code and the keys come from `kafkade_crypt::create_vault`, which makes them at random, and an
//! interruption's secrets are fixed when it is built, in the test and in every child. So the interruption runs give
//! the made-up password as their secret, and each check scans the run's folder again for the vault key and the
//! database key it reads from the header, before it reopens anything. The recovery code is never written; C1 scans
//! for it.

use std::path::{Path, PathBuf};

use kafkade_crypt::{KeyHeader, Password, Zeroizing};
use kafkade_testkit::interrupt::{Interruption, Stop};
use kafkade_testkit::scan::Scan;
use kafkade_testkit::{secrecy, this_test};

use super::*;
use crate::{FfiNewPosting, FfiTag, FfiTransactionNotes};

/// The marker typed into every piece of content the journeys write.
const MARKER: &str = "LDGRCHECKMARK7Q2X";
/// The vault's name, which the library stores.
const MARKED_NAME: &str = "Shared check LDGRCHECKMARK7Q2X";

/// The vault folder inside an interruption run's folder (the run's folder also holds its `tmp`).
fn vault_dir(run: &Path) -> PathBuf {
    run.join("vault")
}

fn add_marked_accounts(vault: &LdgrVault) -> (String, String) {
    let cash = vault
        .add_account(
            format!("Assets:{MARKER}"),
            "asset".into(),
            Some("USD".into()),
        )
        .unwrap();
    let food = vault
        .add_account(
            format!("Expenses:{MARKER}"),
            "expense".into(),
            Some("USD".into()),
        )
        .unwrap();
    (cash, food)
}

/// One transaction whose description, note and tag hold the marker.
fn add_marked_transaction(vault: &LdgrVault, cash: &str, food: &str) -> Result<String, LdgrError> {
    let posting = |account: &str, amount: &str| FfiNewPosting {
        id: None,
        account_id: account.into(),
        amount: Some(amount.into()),
        commodity: Some("USD".into()),
    };
    vault.add_transaction(
        "2026-12-01".into(),
        format!("Coffee with {MARKER}"),
        "cleared".into(),
        vec![posting(cash, "-4.50"), posting(food, "4.50")],
        FfiTransactionNotes {
            note: Some(format!("Paid for {MARKER}")),
            tags: vec![FfiTag {
                key: "trip".into(),
                value: MARKER.into(),
            }],
        },
    )
}

fn account_ids(vault: &LdgrVault) -> (String, String) {
    let accounts = vault.list_accounts(false).unwrap();
    let id = |root: &str| {
        accounts
            .iter()
            .find(|a| a.name.starts_with(root))
            .map(|a| a.id.clone())
            .unwrap()
    };
    (id("Assets:"), id("Expenses:"))
}

/// A vault with marked content, made once in the test process and copied into each run's folder by the setup. Only
/// the setup uses it, so the children never make one.
fn marked_template() -> &'static tempfile::TempDir {
    static T: OnceLock<tempfile::TempDir> = OnceLock::new();
    T.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let vault = handle(dir.path());
        create(&vault, MARKED_NAME);
        let (cash, food) = add_marked_accounts(&vault);
        add_marked_transaction(&vault, &cash, &food).unwrap();
        vault.close();
        dir
    })
}

fn copy_marked_template(run: &Path) {
    std::fs::create_dir_all(vault_dir(run)).unwrap();
    copy_library(marked_template().path(), &vault_dir(run));
}

/// The vault key and the database key, read from the header on disk with the made-up password.
fn keys_from_header(dir: &Path) -> Option<(VaultKey, kafkade_crypt::DatabaseKey)> {
    let bytes = std::fs::read(dir.join(HEADER)).ok()?;
    let header = KeyHeader::read(&bytes, &app()).ok()?;
    let password = Password::new(PASSWORD).ok()?;
    let key = header.unlock_with_password(&app(), &password).ok()?;
    let db_key = key.database_key(&app(), &header.library_id());
    Some((key, db_key))
}

/// C4 for the keys each run makes (spec 007, S15): the vault and database keys of the run's header, added to the
/// interruption's own scan of the run's folder. None before a header exists.
fn run_keys(run: &Path) -> Vec<Vec<u8>> {
    keys_from_header(&vault_dir(run)).map_or_else(Vec::new, |(key, db_key)| {
        vec![key.expose().to_vec(), db_key.expose().to_vec()]
    })
}

/// Opens as the app does, asking to repair a journal only after a "needs repair", and returns the open handle.
fn reopen(dir: &Path, key: &VaultKey) -> Result<LdgrVault, &'static str> {
    let vault = handle(dir);
    match by_key(&vault, key.expose(), false) {
        Ok(_) => {}
        Err(LdgrError::StoreNeedsRepair) => {
            by_key(&vault, key.expose(), true).map_err(|_| "didnt-open-after-repair")?;
        }
        Err(_) => return Err("didnt-open"),
    }
    Ok(vault)
}

/// After a stop: the keys aren't readable, the vault opens, and it holds the template's content plus `added` more
/// transactions, for some `added` in `allowed`.
fn check_marked_vault(run: &Path, allowed: &[usize]) -> Result<(), &'static str> {
    let dir = vault_dir(run);
    let (key, _) = keys_from_header(&dir).ok_or("header-doesnt-unlock")?;
    let vault = reopen(&dir, &key)?;
    if vault.vault_name().map_err(|_| "no-name")? != MARKED_NAME {
        return Err("wrong-name");
    }
    let count = vault.list_transactions().map_err(|_| "cant-list")?.len();
    if allowed.contains(&count) {
        Ok(())
    } else {
        Err("part-of-a-save")
    }
}

// ── C1 and C2 ─────────────────────────────────────────────────────────────────

/// C1 and C2: after every vault journey, the vault folder holds no marker, password, recovery code or key.
#[test]
fn c1_c2_nothing_readable_and_no_secret_at_rest() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("vault");
    let vault = handle(&dir);

    let (first_code, _) = create(&vault, MARKED_NAME);
    let key = Zeroizing::new(vault.export_vault_key().unwrap());
    let library_id: [u8; 16] = vault.library_id().unwrap().as_slice().try_into().unwrap();
    vault.close();
    by_password(&vault, PASSWORD).unwrap();

    let (cash, food) = add_marked_accounts(&vault);
    add_marked_transaction(&vault, &cash, &food).unwrap();
    vault
        .change_password(PASSWORD.into(), NEW_PASSWORD.into())
        .unwrap();
    let pending = vault
        .begin_new_recovery_code(NEW_PASSWORD.into(), vault.lock_generation())
        .unwrap();
    vault
        .confirm_new_recovery_code(
            pending.attempt,
            pending.recovery_code.clone(),
            vault.lock_generation(),
        )
        .unwrap();
    vault.close();
    by_password(&vault, NEW_PASSWORD).unwrap();
    assert_eq!(vault.list_transactions().unwrap().len(), 1);
    vault.close();

    let key_array: [u8; 32] = key.as_slice().try_into().unwrap();
    let db_key = VaultKey::from_bytes(&key_array)
        .database_key(&app(), &kafkade_crypt::LibraryId::from_bytes(library_id));
    let compact = |code: &str| code.chars().filter(|c| *c != '-').collect::<String>();
    let second_code = pending.recovery_code;
    let report = Scan::new()
        .marker(MARKER)
        .secret(PASSWORD.as_bytes())
        .secret(NEW_PASSWORD.as_bytes())
        .secret(first_code.as_bytes())
        .secret(compact(&first_code).as_bytes())
        .secret(second_code.as_bytes())
        .secret(compact(&second_code).as_bytes())
        .secret(&key)
        .secret(db_key.expose())
        .root(&dir)
        .root(root.path())
        .run()
        .unwrap();
    report.assert_passed();
}

/// C2: no error the vault returns, and no record that crosses the FFI after an unlock, holds a password, a recovery
/// code or a key, in any form the scanner searches for.
#[test]
fn c2_no_secret_in_error_text() {
    let (texts, mut secrets) = error_texts();
    secrets.push(template_db_key().expose().to_vec());
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let secrets: Vec<&[u8]> = secrets.iter().map(Vec::as_slice).collect();
    assert_eq!(secrecy::check(&texts, &secrets), Ok(()));
}

// ── C3 and C4 ─────────────────────────────────────────────────────────────────

/// Points creating reaches before `library.khdr` is in place: stopped there, there is no vault yet.
const BEFORE_PUBLICATION: [&str; 5] = [
    "create before marker#1",
    "create marker written#1",
    "create first rows written#1",
    "create database made#1",
    "create header temporary file written#1",
];

/// C3 and C4: creating a vault (writing the library, running the migration set, publishing the header, and the
/// unlock after it), stopped anywhere, leaves no vault before the header is published and one that opens after.
#[test]
fn c3_c4_an_interrupted_creation() {
    Interruption::new()
        .operation(|run| {
            let vault = handle(&vault_dir(run));
            let g = vault.lock_generation();
            let pending = vault
                .begin_vault_creation(PASSWORD.into(), MARKED_NAME.into(), g)
                .unwrap();
            vault
                .confirm_vault_creation(pending.attempt, pending.recovery_code, g)
                .unwrap();
        })
        .check(|run, stop| {
            let before = matches!(stop, Stop::Point(p) if BEFORE_PUBLICATION.contains(&p.as_str()));
            let dir = vault_dir(run);
            if !dir.join(HEADER).exists() {
                if matches!(stop, Stop::Point(_) | Stop::Finished) && !before {
                    return Err("no-vault-after-publication");
                }
                let vault = handle(&dir);
                if vault.store_state().map_err(|_| "no-state")? != FfiStoreState::Empty {
                    return Err("not-empty-before-publication");
                }
                return match by_password(&vault, PASSWORD) {
                    Err(LdgrError::NotFound(_)) => Ok(()),
                    _ => Err("not-not-found-before-publication"),
                };
            }
            if before {
                return Err("a-vault-before-publication");
            }
            let (key, _) = keys_from_header(&dir).ok_or("header-doesnt-unlock")?;
            let vault = reopen(&dir, &key)?;
            if vault.vault_name().map_err(|_| "no-name")? != MARKED_NAME {
                return Err("wrong-name");
            }
            Ok(())
        })
        .marker(MARKER)
        .secret(PASSWORD.as_bytes())
        .secrets_from(run_keys)
        .may_be_empty()
        .expect_points(&[
            "create before marker",
            "create marker written",
            "create first rows written",
            "create database made",
            "create header temporary file written",
            "create header published",
            "opened",
            "key check checked",
            "migrations checked",
        ])
        .expect_ticks()
        .run(&this_test!());
}

/// C3 and C4 (spec 009, FR-005): a reset stopped after ldgr's own files are gone, or anywhere in kafkade-store's
/// removal, leaves nothing that opens and refuses a new vault over what's left; resetting again leaves nothing of the
/// vault.
#[test]
fn c3_c4_an_interrupted_reset() {
    Interruption::new()
        .setup(copy_marked_template)
        .operation(|run| {
            let vault = handle(&vault_dir(run));
            vault.reset_vault().unwrap();
        })
        .check(|run, stop| {
            let dir = vault_dir(run);
            let vault = handle(&dir);
            if matches!(stop, Stop::Point(_)) {
                if dir.join(HEADER).exists() {
                    return Err("header-left-after-own-files");
                }
                if vault.store_state().map_err(|_| "no-state")? != FfiStoreState::OrphanStore {
                    return Err("not-an-orphan-after-own-files");
                }
                if by_password(&vault, PASSWORD).is_ok() {
                    return Err("opened-after-own-files");
                }
                vault.close();
                // Creation is refused, at its first step or when it would write.
                let g = vault.lock_generation();
                if let Ok(pending) =
                    vault.begin_vault_creation(PASSWORD.into(), MARKED_NAME.into(), g)
                    && vault
                        .confirm_vault_creation(pending.attempt, pending.recovery_code, g)
                        .is_ok()
                {
                    return Err("created-over-what-was-left");
                }
            }
            if vault.reset_vault().map_err(|_| "second-reset-failed")? != FfiStoreState::Empty {
                return Err("not-empty-after-second-reset");
            }
            if dir.exists() {
                return Err("folder-left-after-second-reset");
            }
            Ok(())
        })
        .marker(MARKER)
        .secret(PASSWORD.as_bytes())
        .may_be_empty()
        .expect_points(&["reset own files removed"])
        .run(&this_test!());
}

/// C3 and C4: unlocking with the password (opening, the remembered revision, the key check and the migration set),
/// stopped anywhere, leaves the vault as it was.
#[test]
fn c3_c4_an_interrupted_unlock() {
    Interruption::new()
        .setup(copy_marked_template)
        .operation(|run| {
            let vault = handle(&vault_dir(run));
            by_password(&vault, PASSWORD).unwrap();
        })
        .check(|run, _| check_marked_vault(run, &[1]))
        .marker(MARKER)
        .secret(PASSWORD.as_bytes())
        .secrets_from(run_keys)
        .witness("vault/library.db")
        .expect_points(&[
            "unlock before open",
            "opened",
            "remembered before commit",
            "remembered committed",
            "key check checked",
            "migrations checked",
            "unlocked",
        ])
        .expect_ticks()
        .run(&this_test!());
}

/// C3 and C4: saving a transaction, stopped anywhere, leaves the ledger from before or after the save.
#[test]
fn c3_c4_an_interrupted_save() {
    Interruption::new()
        .setup(copy_marked_template)
        .operation(|run| {
            let vault = handle(&vault_dir(run));
            by_password(&vault, PASSWORD).unwrap();
            let (cash, food) = account_ids(&vault);
            add_marked_transaction(&vault, &cash, &food).unwrap();
        })
        .check(|run, _| check_marked_vault(run, &[1, 2]))
        .marker(MARKER)
        .secret(PASSWORD.as_bytes())
        .secrets_from(run_keys)
        .witness("vault/library.db")
        .expect_points(&["save before commit", "save committed"])
        .expect_ticks()
        .run(&this_test!());
}
