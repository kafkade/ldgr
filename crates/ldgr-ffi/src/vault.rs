//! The vault on this device, in kafkade-core's shared vault format (ADR-016, spec 003).
//!
//! Every key, key-header, recovery-code and key-check operation is `kafkade-crypt`'s, and every database create and
//! open is `kafkade-store`'s (FR-001, FR-004). This module adds only what the format leaves to the app: the files in
//! the vault directory, ldgr's passphrase policy, two-step creation, the lock files and the remembered revision.
//!
//! # Files (data-model "Library")
//!
//! | File | What it is |
//! | --- | --- |
//! | `library.khdr` | The Protected key header, complete form. Written last when creating; replaced by a rename |
//! | `library.khdr.pending` | A changed header before it replaces `library.khdr`; discarded if found at open |
//! | `library.khdr.tmp-<32 hex>` | The header's temporary file while it is published |
//! | `library.db` (+ `-journal`, `-wal`, `-shm`) | The `SQLCipher` library, created and opened only by `kafkade-store` |
//! | `library.db.kchk` | Its key check, written by `kafkade-store` |
//! | `library.db.creating-<16 hex>`, `library.db.kchk.tmp-<16 hex>` | `kafkade-store`'s leftovers, never a library |
//! | `.create.lock`, `.create.pending`, `.open.lock` | ldgr's coordination files (kafkade-store has no lease, S2) |
//! | `vault.ldgr`, `vault.db*`, `vault.db.plaintext.bak*`, … | Vault v1 from earlier builds: detected by name only, never opened or changed, removed only by reset |
//!
//! # Creating (research R3)
//!
//! [`LdgrVault::begin_vault_creation`] checks ldgr's policy, then `NewPassword::new`, then
//! `kafkade_crypt::create_vault` at `HashingSettings::DEFAULT`, and keeps the new vault in memory: nothing is
//! written. Confirming reads the typed code with `RecoveryCode::read_typed`, then, under `.create.lock`, asks
//! `kafkade_store::inspect` whether any of the library's files is there (refused if so), writes `.create.pending`,
//! creates `library.db` with `kafkade_store::create` and the `ldgr` migration set (the library appears only once
//! migrated), writes the name and the remembered revision, and writes `library.khdr` last (temporary file and
//! link). A library without `library.khdr` was never finished; `.create.pending` proves which files the next
//! creation may remove. Cleanup and reset remove files by exact name only: the library's files and leftovers as
//! `kafkade_store::LibraryPaths` names them, and ldgr's own above (spec 004).
//!
//! # Unlocking (research R4, R5, R7)
//!
//! A password or a recovery code unlocks the header (`KeyHeader::unlock_with_password` / `unlock_with_code`); a
//! vault key from the device-only biometric item is taken as it is. The database key is
//! `VaultKey::database_key`, and `kafkade_store::open` opens the library, refusing unsafe database code and never
//! creating anything. Then the remembered revision: the higher of the database copy (`key_header_state`) and the
//! Keychain copy Swift passes in, checked with `KeyHeader::check_not_older`. A password or code unlock raises the
//! database copy to the header and returns it for the Keychain; a biometric unlock never raises it, because
//! `kafkade-crypt` can't authenticate a header with a vault key alone (S1).
//!
//! # Changing the password or the code (research R6)
//!
//! A change builds the new header with `KeyHeader::with_new_password` / `with_new_code`, checks it builds on the
//! header on disk (`check_builds_on`), writes it as `library.khdr.pending`, renames it over `library.khdr` (the
//! moment it counts), raises `key_header_state` and returns the new remembered revision.

use std::path::{Path, PathBuf};
use std::time::Duration;

use kafkade_crypt::{
    AppId, CodeError, CryptError, DatabaseKey, HashingSettings, KeyHeader, LibraryId, NewPassword,
    NewVault, Password, RecoveryCode, Remembered, VaultKey,
};
use kafkade_store::{
    CreateError, KeyCheckState, LibraryPaths, OpenError, Opened, Progress, Provider, Repair,
};
use ldgr_core::crypto::passphrase::{self, PassphraseError};
use ldgr_core::storage::error::StorageError;
use ldgr_core::storage::schema;
use rusqlite::{Connection, OptionalExtension};
use zeroize::Zeroizing;

use super::{
    FfiPendingCode, FfiPendingVault, FfiRemembered, FfiStoreState, FfiUnlocked,
    FfiUnsupportedReason, LdgrError, LdgrVault, Phase, Session, catch_ldgr_panic,
};

/// The app id every key derivation includes.
pub(crate) const APP_ID: &str = "ldgr";

/// The crypto provider ldgr builds `SQLCipher` with: `CommonCrypto` on Apple, `OpenSSL` elsewhere. The
/// `sqlcipher-openssl` feature (dormant and development builds only) names OpenSSL on Apple too, for builds that
/// share a vendored-`OpenSSL` `SQLCipher` with the CLI.
#[cfg(all(target_vendor = "apple", not(feature = "sqlcipher-openssl")))]
pub(crate) const PROVIDER: Provider = Provider::CommonCrypto;
#[cfg(any(not(target_vendor = "apple"), feature = "sqlcipher-openssl"))]
pub(crate) const PROVIDER: Provider = Provider::OpenSsl;

/// Password hashing for new and changed headers: kafkade-core's default (plan refinement 1).
pub(crate) const HASHING: HashingSettings = HashingSettings::DEFAULT;

pub(crate) const HEADER: &str = "library.khdr";
pub(crate) const PENDING_HEADER: &str = "library.khdr.pending";
pub(crate) const DATABASE: &str = "library.db";
pub(crate) const CREATE_MARKER: &str = ".create.pending";
pub(crate) const CREATE_LOCK: &str = ".create.lock";
pub(crate) const OPEN_LOCK: &str = ".open.lock";

/// The start of the header's temporary file while it is published (`publish_new_file`), followed by 32 lowercase
/// hexadecimal digits.
const HEADER_TEMP_PREFIX: &str = "library.khdr.tmp-";

/// ldgr's own leftovers beside the library, by exact name (spec 004, research R5): a changed header that never
/// replaced `library.khdr`, and the header's temporary file.
fn is_ldgr_leftover(name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    name == PENDING_HEADER
        || name.strip_prefix(HEADER_TEMP_PREFIX).is_some_and(|id| {
            id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Vault v1 (earlier builds), including leftovers of its creation and plaintext migration. Recognised by name only.
pub(crate) const V1_FILES: &[&str] = &[
    "vault.ldgr",
    "vault.db",
    "vault.db-wal",
    "vault.db-shm",
    "vault.db-journal",
    "vault.db.creating",
    "vault.db.creating-wal",
    "vault.db.creating-shm",
    "vault.db.creating-journal",
    "vault.db.migrating",
    "vault.db.migrating-wal",
    "vault.db.migrating-shm",
    "vault.db.migrating-journal",
    "vault.db.plaintext.bak",
    "vault.db.plaintext.bak-wal",
    "vault.db.plaintext.bak-shm",
    "vault.db.plaintext.bak-journal",
];

pub(crate) fn app() -> AppId {
    AppId::new(APP_ID).expect("ldgr is a valid app id")
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

// ── Session and pending attempts ───────────────────────────────────────────────

/// How the open session was unlocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnlockedBy {
    Password,
    RecoveryCode,
    VaultKey,
}

/// The keys and header facts of an open session (data-model "Session"). The vault key is wiped on drop.
pub(crate) struct SessionKeys {
    pub(crate) vault_key: VaultKey,
    pub(crate) library_id: LibraryId,
    /// The header's revision and commit, as opened or last changed.
    pub(crate) header: Remembered,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) unlocked_by: UnlockedBy,
    /// True after a recovery-code unlock until a new password is set: ledger calls return `VaultLocked`.
    pub(crate) must_set_password: bool,
}

/// A vault being created: keys made in memory, nothing written until the code is confirmed (R-01).
pub(crate) struct PendingCreation {
    pub(crate) attempt: u64,
    pub(crate) generation: u64,
    pub(crate) vault: NewVault,
    pub(crate) name: String,
}

/// A new recovery code waiting to be typed back. Nothing written yet.
pub(crate) struct PendingCodeChange {
    pub(crate) attempt: u64,
    pub(crate) generation: u64,
    pub(crate) header: KeyHeader,
    pub(crate) code: RecoveryCode,
}

/// What unlocks the header.
pub(crate) enum Credential {
    Password(Zeroizing<String>),
    RecoveryCode(Zeroizing<String>),
    VaultKey(Zeroizing<Vec<u8>>),
}

// ── Fault injection (tests) ────────────────────────────────────────────────────

/// Every write in creation and in a change, for the interruption tests (SC-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    CreateMarker,
    CreateDatabase,
    CreateSchema,
    CreateHeaderTemp,
    CreateHeader,
    ChangePending,
    ChangeRenamed,
}

impl Step {
    /// The step's interruption point (kafkade-testkit), reached right after it.
    #[cfg_attr(not(test), allow(dead_code))]
    const fn point(self) -> &'static str {
        match self {
            Step::CreateMarker => "create marker written",
            Step::CreateDatabase => "create database made",
            Step::CreateSchema => "create schema written",
            Step::CreateHeaderTemp => "create header temporary file written",
            Step::CreateHeader => "create header published",
            Step::ChangePending => "change pending header written",
            Step::ChangeRenamed => "change header renamed",
        }
    }
}

/// A point the shared interruption checks (kafkade-testkit, T047) can stop the process at, in this crate's own
/// unit tests only. Does nothing in any other build.
#[cfg(test)]
pub(crate) fn test_point(name: &'static str) {
    kafkade_testkit::interrupt::point(name);
}

#[cfg(not(test))]
#[inline]
pub(crate) fn test_point(_name: &'static str) {}

/// Ticks for the shared interruption checks from SQLite's progress handler on a connection ldgr holds, in this
/// crate's own unit tests only. Does nothing in any other build.
#[cfg(test)]
pub(crate) fn tick_on(conn: &mut Connection) -> Result<(), LdgrError> {
    conn.progress_handler(
        1,
        Some(|| {
            kafkade_testkit::interrupt::tick();
            false
        }),
    )?;
    Ok(())
}

#[cfg(not(test))]
#[inline]
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn tick_on(_conn: &mut Connection) -> Result<(), LdgrError> {
    Ok(())
}

#[cfg(test)]
thread_local! {
    pub(crate) static FAIL_AFTER: std::cell::Cell<Option<Step>> = const { std::cell::Cell::new(None) };
    static CRASHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// In tests, stops the call after `step` as a crash would: an error, and no cleanup afterwards.
#[cfg(test)]
pub(crate) fn fail_after(step: Step) -> Result<(), LdgrError> {
    test_point(step.point());
    if FAIL_AFTER.get() == Some(step) {
        CRASHED.set(true);
        return Err(LdgrError::Internal);
    }
    Ok(())
}

#[cfg(not(test))]
#[inline]
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn fail_after(_step: Step) -> Result<(), LdgrError> {
    Ok(())
}

#[cfg(test)]
fn crashed() -> bool {
    CRASHED.get()
}

#[cfg(test)]
pub(crate) fn reset_crash() {
    FAIL_AFTER.set(None);
    CRASHED.set(false);
}

#[cfg(not(test))]
#[inline]
fn crashed() -> bool {
    false
}

// ── Error mapping (research R7) ────────────────────────────────────────────────

pub(crate) fn code_error(e: CodeError) -> LdgrError {
    match e {
        CodeError::TypingError => LdgrError::RecoveryCodeTypo,
        CodeError::NewerAppNeeded => LdgrError::RecoveryCodeNewerApp,
        CodeError::CheckTheCode | CodeError::NotARecoveryCode => LdgrError::RecoveryCodeCheck,
    }
}

/// Reading `library.khdr`: a newer format is K10; anything else that can't be read is damage.
pub(crate) fn header_read_error(e: CryptError) -> LdgrError {
    match e {
        CryptError::Unsupported => LdgrError::StoreTooNew,
        _ => LdgrError::StoreUnreadable,
    }
}

/// Other key-header and key errors. Messages are kafkade-crypt's fixed texts, which carry no data.
pub(crate) fn crypt_error(e: CryptError) -> LdgrError {
    match e {
        // K1–K4 reach the person as one message.
        CryptError::UnlockFailed
        | CryptError::SettingsOutOfLimits
        | CryptError::PasswordTooLong
        | CryptError::PasswordTooShort => LdgrError::InvalidPassword,
        CryptError::CodeDoesntOpen => LdgrError::RecoveryCodeDoesntOpen,
        CryptError::RolledBack => LdgrError::RolledBack,
        CryptError::Unsupported => LdgrError::StoreTooNew,
        CryptError::Unreadable | CryptError::NotThisApp | CryptError::NeedsCompleteHeader => {
            LdgrError::StoreUnreadable
        }
        CryptError::NotCurrent => {
            LdgrError::Conflict("the vault's key header changed; unlock it again".into())
        }
        other => LdgrError::CryptoError(other.to_string()),
    }
}

pub(crate) fn passphrase_error(e: PassphraseError) -> LdgrError {
    LdgrError::InvalidInput(e.to_string())
}

/// `kafkade-store`'s opening results. `ProbablyWrongKey` after a header the password or code proved means the
/// database isn't this header's (`StoreMismatch`); after a stored vault key it means the key is stale, which
/// `InvalidPassword` tells the app (turn biometric unlock off, ask for the password).
pub(crate) fn open_error(e: OpenError, by: UnlockedBy) -> LdgrError {
    match e {
        OpenError::UnsafeEngine(_) => LdgrError::StoreUnsafe,
        OpenError::ProbablyWrongKey if by == UnlockedBy::VaultKey => LdgrError::InvalidPassword,
        OpenError::ProbablyWrongKey => LdgrError::StoreMismatch,
        OpenError::ProbablyDamaged => LdgrError::StoreDamaged,
        OpenError::NeedsRepair => LdgrError::StoreNeedsRepair,
        OpenError::Busy => LdgrError::StoreBusy,
        OpenError::KeyCheckNewer => LdgrError::StoreTooNew,
        OpenError::AlreadyExists => LdgrError::Conflict(
            "a working store exists without a vault header; not overwriting it".into(),
        ),
        // A file couldn't be read or written: often passing (disk full, file in use), so the app offers to try
        // again rather than routing to reset.
        OpenError::File(_) | OpenError::CantWrite => {
            LdgrError::IoError("the vault's files couldn't be read or written; try again".into())
        }
        _ => LdgrError::StoreUnreadable,
    }
}

/// `kafkade-store`'s creation results (spec 004, data model "Error mapping"): the opening error it carries, or a
/// migration failure mapped as running the migration set maps it.
pub(crate) fn create_error(e: CreateError) -> LdgrError {
    match e {
        CreateError::NotCreated(e)
        | CreateError::PublishedWithoutKeyCheck(e)
        | CreateError::Published(e) => open_error(e, UnlockedBy::Password),
        CreateError::Migration(e) => StorageError::Migration(e).into(),
        _ => LdgrError::StoreUnreadable,
    }
}

// ── Remembered revision (research R5) ──────────────────────────────────────────

pub(crate) fn remembered_to_ffi(r: Remembered) -> FfiRemembered {
    FfiRemembered {
        revision: r.revision,
        commit: r.commit.to_vec(),
    }
}

pub(crate) fn remembered_from_ffi(r: &FfiRemembered) -> Result<Remembered, LdgrError> {
    let commit: [u8; 16] =
        r.commit.as_slice().try_into().map_err(|_| {
            LdgrError::InvalidInput("the remembered commit must be 16 bytes".into())
        })?;
    Ok(Remembered {
        revision: r.revision,
        commit,
    })
}

fn header_remembered(header: &KeyHeader) -> Remembered {
    Remembered {
        revision: header.revision(),
        commit: header.commit(),
    }
}

/// The database copy, if any.
pub(crate) fn read_remembered(conn: &Connection) -> Result<Option<Remembered>, LdgrError> {
    let row: Option<(u32, Vec<u8>)> = conn
        .query_row(
            "SELECT revision, \"commit\" FROM key_header_state WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(revision, commit)| {
        Ok(Remembered {
            revision,
            commit: commit
                .as_slice()
                .try_into()
                .map_err(|_| LdgrError::StoreUnreadable)?,
        })
    })
    .transpose()
}

pub(crate) fn write_remembered(conn: &Connection, r: Remembered) -> Result<(), LdgrError> {
    conn.execute(
        "INSERT INTO key_header_state (id, revision, \"commit\") VALUES (1, ?1, ?2)
         ON CONFLICT (id) DO UPDATE SET revision = excluded.revision, \"commit\" = excluded.\"commit\"",
        rusqlite::params![r.revision, r.commit.to_vec()],
    )?;
    Ok(())
}

/// Raise the database copy to `candidate` in one immediate transaction and return the copy now stored, which is
/// never lower than before: a concurrent unlock or change can't lower it (research R5). The same revision with
/// another commit is a rollback (K5).
pub(crate) fn raise_remembered(
    conn: &Connection,
    candidate: Remembered,
) -> Result<Remembered, LdgrError> {
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    let stored = read_remembered(&tx)?;
    let highest = higher(stored, Some(candidate))?.unwrap_or(candidate);
    if stored != Some(highest) {
        write_remembered(&tx, highest)?;
    }
    test_point("remembered before commit");
    tx.commit()?;
    test_point("remembered committed");
    Ok(highest)
}

/// The higher of two copies by revision; the same revision with different commits is a rollback (K5).
pub(crate) fn higher(
    a: Option<Remembered>,
    b: Option<Remembered>,
) -> Result<Option<Remembered>, LdgrError> {
    Ok(match (a, b) {
        (Some(a), Some(b)) if a.revision == b.revision && a.commit != b.commit => {
            return Err(LdgrError::RolledBack);
        }
        (Some(a), Some(b)) => Some(if b.revision > a.revision { b } else { a }),
        (a, b) => a.or(b),
    })
}

fn read_vault_name(conn: &Connection) -> Result<String, LdgrError> {
    conn.query_row("SELECT name FROM vault_metadata WHERE id = 1", [], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or(LdgrError::StoreUnreadable)
}

// ── Lock files (R-03; kafkade-store has none, S2) ──────────────────────────────

/// A lease on the vault directory (`.open.lock`): shared while a library is open; exclusive (taken without waiting)
/// for reset, which deletes files. Released on drop.
pub(crate) struct OpenLease(std::fs::File);

impl OpenLease {
    fn file(dir: &Path) -> Result<std::fs::File, LdgrError> {
        Ok(std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(OPEN_LOCK))?)
    }

    pub(crate) fn shared(dir: &Path) -> Result<Self, LdgrError> {
        let file = Self::file(dir)?;
        file.lock_shared()?;
        Ok(Self(file))
    }

    fn exclusive_now(dir: &Path) -> Result<Self, LdgrError> {
        let file = Self::file(dir)?;
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(std::fs::TryLockError::WouldBlock) => Err(LdgrError::Conflict(
                "the vault is open elsewhere; lock it everywhere first".to_string(),
            )),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
}

impl Drop for OpenLease {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Exclusive, cross-process lock on writing the library's files (creation, header changes, reset).
pub(crate) struct CreationLock(std::fs::File);

impl CreationLock {
    pub(crate) fn acquire(dir: &Path) -> Result<Self, LdgrError> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(CREATE_LOCK))?;
        file.lock()?;
        Ok(Self(file))
    }
}

impl Drop for CreationLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Write `data` to `path` without replacing an existing file: a synced temporary file (`<name>.tmp-<id>`), linked
/// into place, then the temporary name removed. Readers see no file or the complete one.
fn publish_new_file(
    path: &Path,
    data: &[u8],
    before_link: impl FnOnce() -> Result<(), LdgrError>,
) -> Result<(), LdgrError> {
    use std::io::Write;
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".tmp-{}", uuid::Uuid::now_v7().simple()));
    let tmp = path.with_file_name(name);
    let result = (|| -> Result<(), LdgrError> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        before_link()?;
        match std::fs::hard_link(&tmp, path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(LdgrError::Conflict(
                "vault already exists at this path".to_string(),
            )),
            Err(e) => Err(e.into()),
        }
    })();
    if !crashed() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn sync_dir(dir: &Path) {
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
}

// ── The vault ──────────────────────────────────────────────────────────────────

impl LdgrVault {
    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.vault_dir.join(name)
    }

    fn has_v1_files(&self) -> bool {
        V1_FILES.iter().any(|n| self.path(n).exists())
    }

    /// The library's five files, named by kafkade-store.
    fn library_files(&self) -> Vec<PathBuf> {
        LibraryPaths::new(&self.path(DATABASE)).map_or_else(Vec::new, |p| {
            [
                p.database(),
                p.journal(),
                p.log(),
                p.log_index(),
                p.key_check(),
            ]
            .map(Path::to_path_buf)
            .to_vec()
        })
    }

    fn has_database_files(&self) -> bool {
        self.library_files().iter().any(|p| p.exists())
    }

    /// Whether `library.khdr` is a newer key-header format than this build reads (K10), read without a key.
    fn header_version_newer(&self) -> bool {
        std::fs::read(self.path(HEADER))
            .is_ok_and(|b| matches!(KeyHeader::read(&b, &app()), Err(CryptError::Unsupported)))
    }

    /// Classify the vault directory without a key (data-model "Store state"). Advisory: opening checks everything
    /// again, and only an explicit reset removes a library.
    pub(crate) fn classify(&self) -> Result<FfiStoreState, LdgrError> {
        if self.has_v1_files() {
            return Ok(FfiStoreState::Unsupported);
        }
        let db = self.path(DATABASE);
        if self.path(HEADER).exists() {
            if self.header_version_newer() {
                return Ok(FfiStoreState::Unsupported);
            }
            return Ok(match std::fs::metadata(&db) {
                Ok(m) if m.len() > 0 => FfiStoreState::Vault,
                Ok(_) => FfiStoreState::MissingStore,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => FfiStoreState::MissingStore,
                Err(e) => return Err(e.into()),
            });
        }
        if self.path(CREATE_MARKER).exists() {
            // An interrupted creation: the next creation removes its files.
            return Ok(FfiStoreState::Empty);
        }
        Ok(if self.has_database_files() {
            FfiStoreState::OrphanStore
        } else {
            FfiStoreState::Empty
        })
    }

    pub(crate) fn unsupported(&self) -> Option<FfiUnsupportedReason> {
        if self.has_v1_files() {
            Some(FfiUnsupportedReason::EarlierBuild)
        } else if self.header_version_newer() {
            Some(FfiUnsupportedReason::TooNew)
        } else {
            None
        }
    }

    fn read_header(&self) -> Result<KeyHeader, LdgrError> {
        let bytes = match std::fs::read(self.path(HEADER)) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(LdgrError::NotFound("there is no vault here".into()));
            }
            Err(e) => return Err(e.into()),
        };
        KeyHeader::read(&bytes, &app()).map_err(header_read_error)
    }

    /// The library id from `library.khdr`, without a key (it isn't secret).
    pub(crate) fn header_library_id(&self) -> Result<Vec<u8>, LdgrError> {
        Ok(self.read_header()?.library_id().as_bytes().to_vec())
    }

    // ── Creating ────────────────────────────────────────────────────────────

    /// Make the new vault in memory (research R3): nothing is written.
    pub(crate) fn begin_creation(
        &self,
        password: &NewPassword,
        name: &str,
        generation: u64,
    ) -> Result<FfiPendingVault, LdgrError> {
        let epoch = {
            let mut slot = self.pending_slot();
            *slot = None;
            self.creation_epoch
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                .wrapping_add(1)
        };
        if self.classify()? != FfiStoreState::Empty {
            return Err(LdgrError::Conflict(
                "the vault folder isn't empty; reset it first".to_string(),
            ));
        }
        let vault = kafkade_crypt::create_vault(&app(), password, HASHING, now_ms())
            .map_err(crypt_error)?;
        let recovery_code = String::clone(&vault.code.display());
        self.hook("begin_after_kdf");
        self.check_unlock(generation)?;
        let attempt = self
            .next_attempt
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut pending = self.pending_slot();
        // Checked again under the slot: a lock or cancel clears it after bumping the generation or the creation
        // epoch, so a stale attempt can't be stored afterwards.
        self.check_unlock(generation)?;
        if self
            .creation_epoch
            .load(std::sync::atomic::Ordering::SeqCst)
            != epoch
        {
            return Err(LdgrError::Cancelled);
        }
        *pending = Some(PendingCreation {
            attempt,
            generation,
            vault,
            name: name.to_string(),
        });
        Ok(FfiPendingVault {
            attempt,
            recovery_code,
        })
    }

    /// Check the typed code against the pending vault and write it (research R3).
    pub(crate) fn confirm_creation(
        &self,
        attempt: u64,
        typed: &str,
        generation: u64,
    ) -> Result<FfiUnlocked, LdgrError> {
        self.check_unlock(generation)?;
        let pending = {
            let mut slot = self.pending_slot();
            match slot.take() {
                Some(p) if p.attempt == attempt && p.generation == generation => {
                    let matches = RecoveryCode::read_typed(typed)
                        .map_err(code_error)
                        .and_then(|code| {
                            if *code.display() == *p.vault.code.display() {
                                Ok(())
                            } else {
                                Err(LdgrError::RecoveryCodeDoesntOpen)
                            }
                        });
                    if let Err(e) = matches {
                        *slot = Some(p);
                        return Err(e);
                    }
                    p
                }
                other => {
                    *slot = other;
                    return Err(LdgrError::Cancelled);
                }
            }
        };
        self.publish_new_vault(pending, generation)
    }

    /// Remove what an interrupted creation left (proved by `.create.pending`), by exact name only: the library's
    /// files, kafkade-store's leftovers and ldgr's own (spec 004, research R5). Never `library.khdr`.
    fn remove_creation_leftovers(&self) {
        for path in self.library_files() {
            let _ = std::fs::remove_file(path);
        }
        for path in self.named_leftovers() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The folder entries that are kafkade-store's or ldgr's leftovers, by exact name.
    fn named_leftovers(&self) -> Vec<PathBuf> {
        let Some(paths) = LibraryPaths::new(&self.path(DATABASE)) else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(&self.vault_dir) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .filter(|name| paths.leftover(name).is_some() || is_ldgr_leftover(name))
            .map(|name| self.vault_dir.join(name))
            .collect()
    }

    fn remove_database_files(&self) {
        for path in self.library_files() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Make the place for a new library empty, under the creation lock: an interrupted attempt's files go (proved by
    /// the marker), then kafkade-store decides (spec 004, research R4). Any of the library's files refuses; its
    /// leftovers don't count, and `create` removes them.
    fn ensure_empty_for_creation(
        &self,
        db_key: &DatabaseKey,
        app: &AppId,
    ) -> Result<(), LdgrError> {
        if self.path(CREATE_MARKER).exists() {
            // Without a header nothing can open these files (the vault key was never kept), so they are the
            // interrupted attempt's to discard.
            self.remove_creation_leftovers();
        }
        let inspection = kafkade_store::inspect(&self.path(DATABASE), db_key, app, PROVIDER)
            .map_err(|e| open_error(e, UnlockedBy::Password))?;
        if inspection.present.any_library_file() {
            return Err(LdgrError::Conflict(
                "a working store exists without a vault header; not overwriting it".to_string(),
            ));
        }
        Ok(())
    }

    fn publish_new_vault(
        &self,
        pending: PendingCreation,
        generation: u64,
    ) -> Result<FfiUnlocked, LdgrError> {
        std::fs::create_dir_all(&self.vault_dir)?;
        // Serialize creation across handles and processes; released on drop (also on error).
        let _lock = CreationLock::acquire(&self.vault_dir)?;
        if self.path(HEADER).exists() {
            return Err(LdgrError::Conflict(
                "vault already exists at this path".to_string(),
            ));
        }
        if self.has_v1_files() {
            return Err(LdgrError::Conflict(
                "the vault folder holds data from an earlier build; reset it first".to_string(),
            ));
        }
        let marker = self.path(CREATE_MARKER);
        let app = app();
        let vault = &pending.vault;
        let header = header_remembered(&vault.header);
        let db_key = vault.vault_key.database_key(&app, &vault.library_id);
        self.ensure_empty_for_creation(&db_key, &app)?;

        // Last point to cancel with nothing written.
        self.hook("create_after_kdf");
        self.check_unlock(generation)?;

        test_point("create before marker");
        std::fs::write(&marker, pending.attempt.to_string())?;
        let created = std::cell::Cell::new(false);
        // Undo only what this attempt created; a crash (in tests) leaves everything as it is.
        let abort = |e: LdgrError| {
            if !crashed() {
                if created.get() {
                    self.remove_database_files();
                }
                let _ = std::fs::remove_file(&marker);
            }
            e
        };
        fail_after(Step::CreateMarker).map_err(abort)?;

        self.hook("before_store_create");
        // The store builds and migrates the library before it appears at its path (spec 004, research R2), and says
        // what a failed call left (R3): only a library this call published is this attempt's to remove.
        let library = match kafkade_store::create(
            &self.path(DATABASE),
            &db_key,
            &app,
            PROVIDER,
            &schema::MIGRATIONS,
            schema::MIGRATIONS.last_step(),
        ) {
            Ok(library) => library,
            Err(e) => {
                created.set(e.published());
                return Err(abort(create_error(e)));
            }
        };
        created.set(true);
        fail_after(Step::CreateDatabase).map_err(abort)?;

        let mut conn = library.into_connection();
        (|| -> Result<(), LdgrError> {
            tick_on(&mut conn)?;
            conn.busy_timeout(Duration::from_secs(5))?;
            conn.execute(
                "INSERT INTO vault_metadata (id, name) VALUES (1, ?1)",
                [&pending.name],
            )?;
            write_remembered(&conn, header)?;
            fail_after(Step::CreateSchema)?;
            conn.close().map_err(|(_, e)| LdgrError::from(e))
        })()
        .map_err(abort)?;

        // The header last: once it exists the library is complete. A lock requested before the link cancels.
        publish_new_file(&self.path(HEADER), &vault.header.to_bytes(), || {
            fail_after(Step::CreateHeaderTemp)?;
            self.check_unlock(generation)
        })
        .map_err(abort)?;
        sync_dir(&self.vault_dir);
        fail_after(Step::CreateHeader)?;

        // The vault exists: from here on, always succeed. Cleanup and the best-effort unlock are contained
        // (including panics); if they fail the vault stays locked and opens normally.
        let mut unlocked = FfiUnlocked {
            remembered: remembered_to_ffi(header),
            must_set_password: false,
            key_check_repaired: false,
            journal_repaired: false,
        };
        let PendingCreation { vault, .. } = pending;
        let _ = catch_ldgr_panic(|| {
            let _ = std::fs::remove_file(&marker);
            self.hook("after_header");
            let lease = OpenLease::shared(&self.vault_dir).ok()?;
            let (opened, db_key) = self
                .open_store(&vault.header, &vault.vault_key, UnlockedBy::Password, false)
                .ok()?;
            let (conn, key_check, journal) = Self::finish_open(opened, &db_key).ok()?;
            let keys = SessionKeys {
                vault_key: vault.vault_key,
                library_id: vault.library_id,
                header,
                unlocked_by: UnlockedBy::Password,
                must_set_password: false,
            };
            self.install(generation, keys, conn, lease).ok()?;
            unlocked.key_check_repaired = key_check;
            unlocked.journal_repaired = journal;
            Some(())
        });
        Ok(unlocked)
    }

    // ── Unlocking ───────────────────────────────────────────────────────────

    /// Remove a changed header that never replaced `library.khdr` (it never counted).
    fn discard_pending_header(&self) -> Result<(), LdgrError> {
        let pending = self.path(PENDING_HEADER);
        if pending.exists() {
            let _lock = CreationLock::acquire(&self.vault_dir)?;
            match std::fs::remove_file(&pending) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    /// Open the library for a header whose vault key is known (research R7), changing nothing but a journal the
    /// person allowed to repair. [`Self::finish_open`] repairs the key check and runs migrations, after the
    /// rollback checks.
    fn open_store(
        &self,
        header: &KeyHeader,
        vault_key: &VaultKey,
        by: UnlockedBy,
        allow_repair: bool,
    ) -> Result<(Opened, DatabaseKey), LdgrError> {
        let app = app();
        let db_key = vault_key.database_key(&app, &header.library_id());
        let repair = if allow_repair {
            Repair::AllowIfKeyCheckMatches
        } else {
            Repair::Refuse
        };
        let mut opened = kafkade_store::open(&self.path(DATABASE), &db_key, &app, PROVIDER, repair)
            .map_err(|e| open_error(e, by))?;
        test_point("opened");
        tick_on(&mut opened.library)?;
        if matches!(schema::check_progress(&opened.library)?, Progress::Empty) {
            return Err(LdgrError::StoreUnreadable);
        }
        Ok((opened, db_key))
    }

    /// Finish an open: repair the key check, run migrations. Returns the connection and whether the key check and
    /// a journal were repaired.
    fn finish_open(
        opened: Opened,
        db_key: &DatabaseKey,
    ) -> Result<(Connection, bool, bool), LdgrError> {
        let app = app();
        // L10: a key check that is missing, unreadable or from another key is rewritten now the key has opened
        // the database. L11 (a newer key check) is left alone.
        let key_check_repaired = opened.key_check == KeyCheckState::NeedsRepair
            && opened.library.repair_key_check(db_key, &app).is_ok();
        test_point("key check checked");
        let journal_repaired = opened.repaired;
        let mut conn = opened.library.into_connection();
        conn.busy_timeout(Duration::from_secs(5))?;
        if let Progress::At { step, last } = schema::check_progress(&conn)?
            && step < last
        {
            schema::initialize(&mut conn)?;
        }
        test_point("migrations checked");
        Ok((conn, key_check_repaired, journal_repaired))
    }

    /// The three unlocks (research R4, R5, R7).
    pub(crate) fn unlock(
        &self,
        credential: Credential,
        keychain: Option<FfiRemembered>,
        allow_repair: bool,
        generation: u64,
    ) -> Result<FfiUnlocked, LdgrError> {
        self.check_unlock(generation)?;
        let keychain = keychain.as_ref().map(remembered_from_ffi).transpose()?;
        if let Credential::VaultKey(key) = &credential
            && key.len() != 32
        {
            return Err(LdgrError::InvalidInput(format!(
                "vault key must be 32 bytes, got {}",
                key.len()
            )));
        }
        if !self.path(HEADER).exists() {
            return Err(LdgrError::NotFound("there is no vault here".into()));
        }
        let lease = OpenLease::shared(&self.vault_dir)?;
        self.discard_pending_header()?;
        let header = self.read_header()?;
        let app = app();
        let (vault_key, by) = match credential {
            Credential::Password(text) => {
                let password = Password::new(&text).map_err(crypt_error)?;
                let key = header
                    .unlock_with_password(&app, &password)
                    .map_err(crypt_error)?;
                (key, UnlockedBy::Password)
            }
            Credential::RecoveryCode(text) => {
                let code = RecoveryCode::read_typed(&text).map_err(code_error)?;
                let key = header.unlock_with_code(&app, &code).map_err(crypt_error)?;
                (key, UnlockedBy::RecoveryCode)
            }
            Credential::VaultKey(bytes) => {
                let mut array = Zeroizing::new([0u8; 32]);
                array.copy_from_slice(&bytes);
                (VaultKey::from_bytes(&array), UnlockedBy::VaultKey)
            }
        };
        self.hook("after_kdf");
        self.check_unlock(generation)?;
        // K5 against the Keychain copy before the database is touched.
        if let Some(seen) = &keychain {
            header.check_not_older(seen).map_err(crypt_error)?;
        }
        test_point("unlock before open");
        let (opened, db_key) = self.open_store(&header, &vault_key, by, allow_repair)?;
        // K5 against the database copy before the key check is repaired or a migration runs.
        let current = header_remembered(&header);
        let stored = read_remembered(&opened.library)?;
        let effective = higher(stored, keychain)?;
        if let Some(seen) = &effective {
            header.check_not_older(seen).map_err(crypt_error)?;
        }
        // A stored vault key proves the database key, not the header's revision (S1): with nothing remembered there
        // is nothing proven to pin, so ask for the password once. The key itself is fine, so it isn't
        // `InvalidPassword` (which makes the app forget the key).
        let seen = match (by, effective) {
            (UnlockedBy::VaultKey, None) => {
                return Err(LdgrError::Conflict(
                    "unlock with your master password once to use device unlock again".into(),
                ));
            }
            // Never raised past what a password or code unlock proved; a lower database copy is repaired.
            (UnlockedBy::VaultKey, Some(seen)) => seen,
            _ => current,
        };
        // Raise, then check again against what is stored now: a concurrent unlock or change may have raised it since
        // the check above. All before the key check is repaired, a migration runs or the session is installed.
        self.hook("before_raise");
        let remembered = raise_remembered(&opened.library, seen)?;
        header.check_not_older(&remembered).map_err(crypt_error)?;
        let (conn, key_check_repaired, journal_repaired) = Self::finish_open(opened, &db_key)?;

        self.hook("before_install");
        let must_set_password = by == UnlockedBy::RecoveryCode;
        let keys = SessionKeys {
            vault_key,
            library_id: header.library_id(),
            header: current,
            unlocked_by: by,
            must_set_password,
        };
        self.install(generation, keys, conn, lease)?;
        test_point("unlocked");
        Ok(FfiUnlocked {
            remembered: remembered_to_ffi(remembered),
            must_set_password,
            key_check_repaired,
            journal_repaired,
        })
    }

    // ── Changing the password or the code (research R6) ─────────────────────

    /// Read the header on disk for a change in session `s`: the same library, and not older than the session's.
    fn current_header_for(&self, s: &Session<'_>) -> Result<KeyHeader, LdgrError> {
        let header = self.read_header()?;
        if header.library_id() != s.keys.library_id {
            return Err(LdgrError::Conflict(
                "the vault's key header changed; unlock it again".into(),
            ));
        }
        header
            .check_not_older(&s.keys.header)
            .map_err(crypt_error)?;
        Ok(header)
    }

    fn unlock_current(header: &KeyHeader, password: &str) -> Result<VaultKey, LdgrError> {
        let password = Password::new(password).map_err(crypt_error)?;
        header
            .unlock_with_password(&app(), &password)
            .map_err(crypt_error)
    }

    /// The shared change protocol: `library.khdr.pending`, an atomic rename over `library.khdr`, then the
    /// remembered revision raised in the database and returned for the Keychain.
    fn commit_header_change(
        &self,
        s: &mut Session<'_>,
        new_header: &KeyHeader,
    ) -> Result<FfiRemembered, LdgrError> {
        use std::io::Write;
        let _lock = CreationLock::acquire(&self.vault_dir)?;
        let current = self.read_header()?;
        new_header.check_builds_on(&current).map_err(crypt_error)?;
        // The header on disk must not be older than the database copy (K5) before anything is published; header
        // changes are serialized by the creation lock, so the raise after the rename can't conflict.
        if let Some(pin) = read_remembered(s.conn)? {
            current.check_not_older(&pin).map_err(crypt_error)?;
        }
        s.check()?;
        let pending = self.path(PENDING_HEADER);
        let written = (|| -> Result<(), LdgrError> {
            let mut file = std::fs::File::create(&pending)?;
            file.write_all(&new_header.to_bytes())?;
            file.sync_all()?;
            fail_after(Step::ChangePending)?;
            std::fs::rename(&pending, self.path(HEADER))?;
            Ok(())
        })();
        if let Err(e) = written {
            if !crashed() {
                let _ = std::fs::remove_file(&pending);
            }
            return Err(e);
        }
        sync_dir(&self.vault_dir);
        // The change counts from here: report success.
        fail_after(Step::ChangeRenamed)?;
        let remembered = header_remembered(new_header);
        let remembered = raise_remembered(s.conn, remembered).unwrap_or(remembered);
        s.keys.header = remembered;
        Ok(remembered_to_ffi(remembered))
    }

    pub(crate) fn change_password_in(
        &self,
        s: &mut Session<'_>,
        current: &str,
        new_password: &str,
    ) -> Result<FfiRemembered, LdgrError> {
        let name = read_vault_name(s.conn)?;
        let new_password =
            passphrase::new_password(new_password, &name).map_err(passphrase_error)?;
        let header = self.current_header_for(s)?;
        let key = Self::unlock_current(&header, current)?;
        let changed = header
            .with_new_password(&app(), &key, &new_password, HASHING, now_ms())
            .map_err(crypt_error)?;
        self.commit_header_change(s, &changed)
    }

    pub(crate) fn set_password_after_recovery_in(
        &self,
        s: &mut Session<'_>,
        new_password: &str,
    ) -> Result<FfiRemembered, LdgrError> {
        if !s.keys.must_set_password {
            return Err(LdgrError::Conflict(
                "the vault wasn't opened with the recovery code".into(),
            ));
        }
        let name = read_vault_name(s.conn)?;
        let new_password =
            passphrase::new_password(new_password, &name).map_err(passphrase_error)?;
        let header = self.current_header_for(s)?;
        let changed = header
            .with_new_password(&app(), &s.keys.vault_key, &new_password, HASHING, now_ms())
            .map_err(|e| match e {
                CryptError::UnlockFailed => {
                    LdgrError::Conflict("the vault's key header changed; unlock it again".into())
                }
                other => crypt_error(other),
            })?;
        let remembered = self.commit_header_change(s, &changed)?;
        s.keys.must_set_password = false;
        Ok(remembered)
    }

    pub(crate) fn begin_new_code_in(
        &self,
        s: &Session<'_>,
        current: &str,
        generation: u64,
    ) -> Result<FfiPendingCode, LdgrError> {
        if s.generation != generation {
            return Err(LdgrError::Cancelled);
        }
        self.discard_pending_code();
        let header = self.current_header_for(s)?;
        let key = Self::unlock_current(&header, current)?;
        let (changed, code) = header
            .with_new_code(&app(), &key, now_ms())
            .map_err(crypt_error)?;
        let recovery_code = String::clone(&code.display());
        let attempt = self
            .next_attempt
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut slot = self.pending_code_slot();
        // A lock bumps the generation before it clears the slot, so a stale change can't be stored afterwards.
        if !self.is_current(generation) {
            return Err(LdgrError::Cancelled);
        }
        *slot = Some(PendingCodeChange {
            attempt,
            generation,
            header: changed,
            code,
        });
        Ok(FfiPendingCode {
            attempt,
            recovery_code,
        })
    }

    pub(crate) fn confirm_new_code_in(
        &self,
        s: &mut Session<'_>,
        attempt: u64,
        typed: &str,
        generation: u64,
    ) -> Result<FfiRemembered, LdgrError> {
        if s.generation != generation {
            return Err(LdgrError::Cancelled);
        }
        let pending = {
            let mut slot = self.pending_code_slot();
            match slot.take() {
                Some(p) if p.attempt == attempt && p.generation == generation => {
                    let matches = RecoveryCode::read_typed(typed)
                        .map_err(code_error)
                        .and_then(|code| {
                            if *code.display() == *p.code.display() {
                                Ok(())
                            } else {
                                Err(LdgrError::RecoveryCodeDoesntOpen)
                            }
                        });
                    if let Err(e) = matches {
                        *slot = Some(p);
                        return Err(e);
                    }
                    p
                }
                other => {
                    *slot = other;
                    return Err(LdgrError::Cancelled);
                }
            }
        };
        self.commit_header_change(s, &pending.header)
    }

    pub(crate) fn vault_name_in(s: &Session<'_>) -> Result<String, LdgrError> {
        read_vault_name(s.conn)
    }

    pub(crate) fn pending_code_slot(&self) -> std::sync::MutexGuard<'_, Option<PendingCodeChange>> {
        self.pending_code
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn discard_pending_code(&self) {
        *self.pending_code_slot() = None;
    }

    // ── Reset ───────────────────────────────────────────────────────────────

    /// Delete the library and every vault v1 file (R-03's explicit reset). Refused while this or any other handle
    /// has the vault open.
    pub(crate) fn reset(&self) -> Result<FfiStoreState, LdgrError> {
        if self.life().phase != Phase::Locked {
            return Err(LdgrError::Conflict(
                "lock the vault before resetting it".to_string(),
            ));
        }
        self.discard_pending();
        self.discard_pending_code();
        if !self.vault_dir.exists() {
            return Ok(FfiStoreState::Empty);
        }
        let _create = CreationLock::acquire(&self.vault_dir)?;
        let _lease = OpenLease::exclusive_now(&self.vault_dir)?;
        self.hook("reset_locked");
        let mut names: Vec<PathBuf> = V1_FILES.iter().map(|n| self.path(n)).collect();
        names.push(self.path(CREATE_MARKER));
        names.push(self.path(HEADER));
        // By exact name only (spec 004, research R5): a file nobody named stays, and blocks nothing.
        names.extend(self.library_files());
        names.extend(self.named_leftovers());
        let mut failed = 0usize;
        for path in names {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => failed += 1,
            }
        }
        if failed > 0 {
            return Err(LdgrError::IoError(format!(
                "{failed} file(s) in the vault folder couldn't be deleted"
            )));
        }
        self.classify()
    }
}

#[cfg(test)]
mod tests;
