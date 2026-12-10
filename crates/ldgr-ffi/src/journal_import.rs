//! hledger journal import across the FFI (release-alpha R-09, N-03, N-12).
//!
//! [`LdgrVault::preview_journal`] reads the picked file's bytes and returns
//! what the import would do, or the line-numbered issues that stop it, plus a
//! fingerprint. [`LdgrVault::commit_journal`] takes the same bytes and the
//! fingerprint, re-plans inside its write transaction and commits only if the
//! plan is unchanged and was made in this session; otherwise `Conflict` (preview
//! again). Everything is written in one SQL transaction.
//!
//! Messages that cross the FFI are fixed text: no amounts, names or source
//! lines. A failed assertion's expected and actual amounts travel only as
//! preview data.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use ldgr_core::accounting::parser::parse_journal;
use ldgr_core::accounting::types::Journal;
use ldgr_core::import::decode_text;
use ldgr_core::storage::accounts::AccountType;
use ldgr_core::storage::journal_import::{self, JournalImportError, JournalIssue, JournalPlan};

use super::bank_import::{FfiRowError, MAX_STATEMENT_BYTES};
use super::{FfiImportSummary, LdgrError, LdgrVault, Session};

/// The most issues listed in one error or preview.
const MAX_ISSUES: usize = 200;

const CHANGED: &str = "the ledger or the file changed since the preview; review the import again";
const WRITE_FAILED: &str = "couldn't write the import; nothing was imported";
const READ_FAILED: &str = "couldn't read the vault to check the import";

pub struct FfiAssertionFailure {
    pub line: u32,
    pub account: String,
    pub commodity: String,
    pub expected: String,
    pub actual: String,
}

pub struct FfiJournalAccount {
    pub name: String,
    pub account_type: String,
    pub line: u32,
    /// Other spellings the journal uses for it.
    pub spellings: Vec<String>,
}

pub struct FfiJournalCommodity {
    pub symbol: String,
    pub precision: u32,
    /// Already defined: the vault's definition is kept.
    pub kept: bool,
}

pub struct FfiJournalPreview {
    /// What stops the import; empty when it can go ahead.
    pub issues: Vec<FfiRowError>,
    pub assertion_failures: Vec<FfiAssertionFailure>,
    pub new_accounts: Vec<FfiJournalAccount>,
    /// Existing accounts the journal names with a different spelling.
    pub matched_accounts: Vec<FfiJournalAccount>,
    pub commodities: Vec<FfiJournalCommodity>,
    pub prices_added: u32,
    pub prices_existing: u32,
    pub transactions: u32,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    pub assertions_checked: u32,
    pub likely_duplicates: u32,
    pub importable: bool,
    pub fingerprint: String,
}

#[derive(Debug)]
pub struct FfiJournalResult {
    pub accounts_created: u32,
    pub transactions_imported: u32,
    pub commodities_defined: u32,
    pub prices_added: u32,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn type_name(t: AccountType) -> String {
    match t {
        AccountType::Asset => "asset",
        AccountType::Liability => "liability",
        AccountType::Income => "income",
        AccountType::Expense => "expense",
        AccountType::Equity => "equity",
    }
    .to_string()
}

/// Decode and parse; parse problems become issues.
fn read(data: &[u8]) -> Result<Result<Journal, Vec<JournalIssue>>, LdgrError> {
    if data.len() > MAX_STATEMENT_BYTES {
        return Err(LdgrError::InvalidInput(format!(
            "the file is larger than {} MB",
            MAX_STATEMENT_BYTES / (1024 * 1024)
        )));
    }
    Ok(parse_journal(&decode_text(data)).map_err(|e| journal_import::parse_issues(&e)))
}

/// Binds a plan to the file's bytes and the session it was made in.
fn fingerprint(session: &Session<'_>, data: &[u8], plan: &JournalPlan) -> String {
    let mut h = Sha256::new();
    h.update(b"ldgr-journal-import-v1\0");
    h.update(session.nonce);
    h.update(Sha256::digest(data));
    h.update(plan.digest());
    h.finalize()
        .iter()
        .fold(String::with_capacity(64), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// Issues as one value-free `InvalidInput`.
fn issues_error(issues: &[JournalIssue]) -> LdgrError {
    let mut msg = format!(
        "the journal can't be imported ({} problem(s)):",
        issues.len()
    );
    for i in issues.iter().take(MAX_ISSUES) {
        let _ = write!(msg, "\n  {i}");
    }
    LdgrError::InvalidInput(msg)
}

fn apply_error(e: JournalImportError) -> LdgrError {
    match e {
        JournalImportError::Issues(issues) => issues_error(&issues),
        JournalImportError::Storage(_) => LdgrError::StorageError(WRITE_FAILED.into()),
    }
}

/// Only fixed-text errors cross the FFI: lock and session outcomes, our own
/// issue lists and conflicts; anything else (SQLite begin/commit included)
/// becomes a fixed storage error.
fn redact(e: LdgrError) -> LdgrError {
    match e {
        LdgrError::Cancelled
        | LdgrError::VaultLocked
        | LdgrError::Internal
        | LdgrError::InvalidInput(_)
        | LdgrError::Conflict(_) => e,
        _ => LdgrError::StorageError(WRITE_FAILED.into()),
    }
}

fn preview_of(plan: &JournalPlan, fingerprint: String) -> FfiJournalPreview {
    let account = |a: &journal_import::PlannedAccount| FfiJournalAccount {
        name: a.name.clone(),
        account_type: type_name(a.account_type),
        line: count(a.line),
        spellings: a.spellings.clone(),
    };
    FfiJournalPreview {
        issues: plan
            .issues
            .iter()
            .take(MAX_ISSUES)
            .map(|i| FfiRowError {
                line: count(i.line),
                message: i.message.clone(),
            })
            .collect(),
        assertion_failures: plan
            .assertion_failures
            .iter()
            .take(MAX_ISSUES)
            .map(|f| FfiAssertionFailure {
                line: count(f.line),
                account: f.account.clone(),
                commodity: f.commodity.clone(),
                expected: f.expected.to_string(),
                actual: f.actual.to_string(),
            })
            .collect(),
        new_accounts: plan.new_accounts().map(account).collect(),
        matched_accounts: plan
            .accounts
            .iter()
            .filter(|a| a.existing_id.is_some() && !a.spellings.is_empty())
            .map(account)
            .collect(),
        commodities: plan
            .commodities
            .iter()
            .map(|c| FfiJournalCommodity {
                symbol: c.symbol.clone(),
                precision: c.precision,
                kept: c.kept,
            })
            .collect(),
        prices_added: count(plan.prices.iter().filter(|p| !p.existing).count()),
        prices_existing: count(plan.prices.iter().filter(|p| p.existing).count()),
        transactions: count(plan.transaction_count()),
        first_date: plan.first_date.clone(),
        last_date: plan.last_date.clone(),
        assertions_checked: plan.assertions_checked,
        likely_duplicates: plan.likely_duplicates,
        importable: plan.is_importable(),
        fingerprint,
    }
}

impl LdgrVault {
    /// What importing this hledger journal would do, or the line-numbered
    /// issues that stop it. Writes nothing.
    pub fn preview_journal(&self, data: Vec<u8>) -> Result<FfiJournalPreview, LdgrError> {
        self.guarded(|| {
            let parsed = read(&data)?;
            self.with_store(|s| {
                let plan = match &parsed {
                    Ok(journal) => journal_import::plan(s.conn, journal)
                        .map_err(|_| LdgrError::StorageError(READ_FAILED.into()))?,
                    Err(issues) => JournalPlan::from_issues(issues.clone()),
                };
                let preview = preview_of(&plan, fingerprint(s, &data, &plan));
                s.check()?;
                Ok(preview)
            })
        })
    }

    /// Import a previewed journal: the same bytes and the preview's
    /// fingerprint. All or nothing. `Conflict` if the file, the ledger or the
    /// session changed since the preview.
    pub fn commit_journal(
        &self,
        data: Vec<u8>,
        fingerprint: String,
    ) -> Result<FfiJournalResult, LdgrError> {
        self.guarded(|| {
            let journal = read(&data)?.map_err(|_| LdgrError::Conflict(CHANGED.into()))?;
            self.write(|tx, s| {
                let plan = journal_import::plan(tx, &journal)
                    .map_err(|_| LdgrError::StorageError(READ_FAILED.into()))?;
                if self::fingerprint(s, &data, &plan) != fingerprint {
                    return Err(LdgrError::Conflict(CHANGED.into()));
                }
                if !plan.issues.is_empty() {
                    return Err(issues_error(&plan.issues));
                }
                if !plan.is_importable() {
                    return Err(LdgrError::InvalidInput(
                        "the journal has nothing to import".into(),
                    ));
                }
                let summary = journal_import::apply_in(tx, &plan).map_err(apply_error)?;
                Ok(FfiJournalResult {
                    accounts_created: summary.accounts_created,
                    transactions_imported: summary.transactions_imported,
                    commodities_defined: summary.commodities_defined,
                    prices_added: summary.prices_added,
                })
            })
            .map_err(redact)
        })
    }

    /// Import an hledger journal without a preview (fixtures, tests). Same
    /// rules and all-or-nothing write as [`Self::commit_journal`]; issues are
    /// a value-free `InvalidInput` listing their lines.
    pub fn import_journal(&self, source: String) -> Result<FfiImportSummary, LdgrError> {
        self.guarded(|| {
            let journal = read(source.as_bytes())?.map_err(|issues| issues_error(&issues))?;
            self.write(|tx, _| {
                let summary =
                    journal_import::import_journal_in(tx, &journal).map_err(apply_error)?;
                Ok(FfiImportSummary {
                    accounts_created: summary.accounts_created,
                    transactions_imported: summary.transactions_imported,
                })
            })
            .map_err(redact)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    use super::*;

    const WAIT: Duration = Duration::from_secs(60);

    const GOOD: &str = "commodity USD\n\
        P 2024-01-01 EUR 1.10 USD\n\
        \n\
        2024-01-01 Opening\n    assets:checking  100.00 USD\n    Equity:Opening\n\
        \n\
        2024-01-02 Groceries\n    Expenses:Food  42.50 USD\n    Assets:Checking  = 57.50 USD\n";

    fn vault(dir: &std::path::Path) -> Arc<LdgrVault> {
        let vault = Arc::new(LdgrVault::new(dir.to_string_lossy().into()).unwrap());
        vault
            .create_vault_now("pw".into(), "Ledger".into())
            .unwrap();
        vault
    }

    fn data(s: &str) -> Vec<u8> {
        s.as_bytes().to_vec()
    }

    #[test]
    fn preview_then_commit_imports_everything_once() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let preview = vault.preview_journal(data(GOOD)).unwrap();
        assert!(preview.importable);
        assert_eq!(preview.issues.len(), 0);
        assert_eq!(preview.transactions, 2);
        assert_eq!(preview.new_accounts.len(), 3);
        let checking = preview
            .new_accounts
            .iter()
            .find(|a| a.name == "Assets:checking" || a.name == "Assets:Checking")
            .unwrap();
        assert_eq!(checking.account_type, "asset");
        assert_eq!(preview.assertions_checked, 1);
        assert_eq!(preview.prices_added, 1);
        assert_eq!(preview.commodities[0].symbol, "USD");
        assert_eq!(preview.commodities[0].precision, 2);
        assert_eq!(
            (preview.first_date.as_deref(), preview.last_date.as_deref()),
            (Some("2024-01-01"), Some("2024-01-02"))
        );
        // Nothing was written by the preview.
        assert_eq!(vault.list_transactions().unwrap().len(), 0);

        let result = vault
            .commit_journal(data(GOOD), preview.fingerprint.clone())
            .unwrap();
        assert_eq!(result.transactions_imported, 2);
        assert_eq!(result.accounts_created, 3);
        assert_eq!(result.prices_added, 1);
        assert_eq!(vault.list_transactions().unwrap().len(), 2);
        // The same fingerprint can't be replayed: the ledger changed.
        assert!(matches!(
            vault.commit_journal(data(GOOD), preview.fingerprint),
            Err(LdgrError::Conflict(_))
        ));
        // Importing again is allowed but warned about.
        let again = vault.preview_journal(data(GOOD)).unwrap();
        assert_eq!(again.likely_duplicates, 2);
        assert_eq!(again.new_accounts.len(), 0);
    }

    #[test]
    fn issues_come_back_as_data_and_block_the_commit() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let bad = "2024-01-01 Secret Payee 9876\n    Assets:Cash  -9876.54 USD = 1234.56 USD\n    Expenses:Food\n\
            \n2024-01-02 Lot\n    Assets:Brokerage  1 AAPL @ 150 USD\n    Assets:Cash\n";
        let preview = vault.preview_journal(data(bad)).unwrap();
        assert!(!preview.importable);
        assert!(preview.issues.iter().any(|i| i.line == 6));
        assert!(matches!(
            vault.commit_journal(data(bad), preview.fingerprint),
            Err(LdgrError::Conflict(_))
        ));

        let failing = "2024-01-01 Secret Payee\n    Assets:Cash  -9876.54 USD = 1234.56 USD\n    Expenses:Food\n";
        let preview = vault.preview_journal(data(failing)).unwrap();
        assert!(!preview.importable);
        let f = &preview.assertion_failures[0];
        assert_eq!((f.line, f.account.as_str()), (2, "Assets:Cash"));
        assert_eq!(
            (f.expected.as_str(), f.actual.as_str()),
            ("1234.56", "-9876.54")
        );
        let err = vault
            .commit_journal(data(failing), preview.fingerprint)
            .unwrap_err();
        let LdgrError::InvalidInput(msg) = &err else {
            panic!("{err:?}");
        };
        assert!(msg.contains("line 2"));
        for secret in ["Secret", "9876", "1234", "Assets:Cash"] {
            assert!(!msg.contains(secret), "{msg}");
            let legacy = vault.import_journal(failing.into()).unwrap_err();
            assert!(!legacy.to_string().contains(secret), "{legacy}");
        }
        assert_eq!(vault.list_transactions().unwrap().len(), 0);
        assert_eq!(vault.list_accounts(true).unwrap().len(), 0);
    }

    #[test]
    fn changed_bytes_ledger_or_session_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let preview = vault.preview_journal(data(GOOD)).unwrap();

        // Different bytes, even with the same meaning.
        let reformatted = GOOD.replace("Groceries", "Groceries ");
        assert!(matches!(
            vault.commit_journal(data(&reformatted), preview.fingerprint.clone()),
            Err(LdgrError::Conflict(_))
        ));
        // The vault changed: an account the journal creates now exists.
        let id = vault
            .add_account("Expenses:Food".into(), "expense".into(), None)
            .unwrap();
        assert!(matches!(
            vault.commit_journal(data(GOOD), preview.fingerprint.clone()),
            Err(LdgrError::Conflict(_))
        ));
        // ...or was archived after the preview.
        let preview = vault.preview_journal(data(GOOD)).unwrap();
        vault.archive_account(id).unwrap();
        assert!(matches!(
            vault.commit_journal(data(GOOD), preview.fingerprint),
            Err(LdgrError::Conflict(_))
        ));
        // A price was added after the preview.
        let fresh = tempfile::tempdir().unwrap();
        let vault = self::vault(fresh.path());
        let preview = vault.preview_journal(data(GOOD)).unwrap();
        vault
            .add_price(
                "EUR".into(),
                "USD".into(),
                "1.10".into(),
                "2024-01-01".into(),
            )
            .unwrap();
        assert!(matches!(
            vault.commit_journal(data(GOOD), preview.fingerprint),
            Err(LdgrError::Conflict(_))
        ));

        // A fingerprint from an earlier session, or another handle, is refused.
        let fresh = tempfile::tempdir().unwrap();
        let vault = self::vault(fresh.path());
        let preview = vault.preview_journal(data(GOOD)).unwrap();
        vault.close();
        vault.open_now("pw".into()).unwrap();
        assert!(matches!(
            vault.commit_journal(data(GOOD), preview.fingerprint.clone()),
            Err(LdgrError::Conflict(_))
        ));
        let other = LdgrVault::new(fresh.path().to_string_lossy().into()).unwrap();
        other.open_now("pw".into()).unwrap();
        assert!(matches!(
            other.commit_journal(data(GOOD), preview.fingerprint),
            Err(LdgrError::Conflict(_))
        ));
        assert_eq!(vault.list_transactions().unwrap().len(), 0);
    }

    #[test]
    fn a_lock_before_commit_cancels_the_whole_import() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let preview = vault.preview_journal(data(GOOD)).unwrap();
        let (reached_tx, reached) = mpsc::channel();
        let (resume, resume_rx) = mpsc::channel::<()>();
        let resume_rx = Mutex::new(resume_rx);
        vault.set_hook("before_commit", move || {
            let _ = reached_tx.send(());
            let _ = resume_rx.lock().unwrap().recv_timeout(WAIT);
        });
        let v = Arc::clone(&vault);
        let fp = preview.fingerprint;
        let import = std::thread::spawn(move || v.commit_journal(data(GOOD), fp).err());
        reached.recv_timeout(WAIT).unwrap();
        let ticket = vault.request_lock();
        resume.send(()).unwrap();
        assert!(matches!(import.join().unwrap(), Some(LdgrError::Cancelled)));
        vault.finish_lock(ticket);
        vault.set_hook("before_commit", || {});
        vault.open_now("pw".into()).unwrap();
        assert_eq!(vault.list_transactions().unwrap().len(), 0);
        assert_eq!(vault.list_accounts(true).unwrap().len(), 0);
        assert_eq!(vault.list_prices(None).unwrap().len(), 0);
    }

    #[test]
    fn locked_and_oversized_inputs_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let vault = vault(dir.path());
        let big = vec![b' '; MAX_STATEMENT_BYTES + 1];
        assert!(matches!(
            vault.preview_journal(big),
            Err(LdgrError::InvalidInput(_))
        ));
        vault.close();
        assert!(matches!(
            vault.preview_journal(data(GOOD)),
            Err(LdgrError::VaultLocked)
        ));
    }

    #[test]
    fn redaction_keeps_only_fixed_text() {
        let raw = LdgrError::StorageError("UNIQUE failed: Assets:Secret 9876".into());
        let LdgrError::StorageError(msg) = redact(raw) else {
            panic!();
        };
        assert_eq!(msg, WRITE_FAILED);
        assert!(matches!(
            redact(LdgrError::Conflict(CHANGED.into())),
            LdgrError::Conflict(_)
        ));
    }
}
