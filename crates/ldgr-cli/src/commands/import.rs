//! `ldgr import` — import transactions from CSV files.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use ldgr_core::import::profile::{AmountColumns, CsvMapping, read_csv_statement};
use ldgr_core::import::rules::{ImportRule, find_rule};
use ldgr_core::import::{DecimalSeparator, decode_text};
use ldgr_core::storage::accounts::get_account_by_name;
use ldgr_core::storage::transactions::{
    NewPosting, NewTransaction, TransactionStatus, create_transaction_with_sync,
};
use serde::{Deserialize, Serialize};

use crate::db;
use crate::session;
use crate::sync::bridge::cli_sync_context;

/// Run the `import` command.
pub fn run(vault_path: &Path, csv_path: &str, profile_name: Option<&str>) -> Result<()> {
    let conn = db::require_unlocked_db(vault_path)?;

    // Read CSV file
    let bytes = fs::read(csv_path).with_context(|| format!("failed to read '{csv_path}'"))?;
    let csv_text = decode_text(&bytes);

    // Load or create profile
    let vault_dir = session::resolve_vault_dir(Some(vault_path));
    let profile = load_profile(&vault_dir, profile_name, csv_path)?;

    let statement =
        read_csv_statement(&csv_text, &profile.mapping()).map_err(|e| anyhow::anyhow!(e))?;
    for err in &statement.errors {
        eprintln!("Warning: line {}: {}", err.line, err.message);
    }
    if statement.rows.is_empty() {
        bail!("No valid rows found in CSV");
    }

    let rules = load_rules(&vault_dir);
    let targets: Vec<Option<String>> = statement
        .rows
        .iter()
        .map(|r| find_rule(&r.description, &rules).map(|rule| rule.account_id.clone()))
        .collect();
    if !rules.is_empty() {
        let matched = targets.iter().filter(|t| t.is_some()).count();
        eprintln!(
            "Rules matched {matched}/{} transactions",
            statement.rows.len()
        );
    }

    // Verify source account exists
    if get_account_by_name(&conn, &profile.default_account)?.is_none() {
        bail!(
            "Source account '{}' not found. Create it with `ldgr accounts add {}`.",
            profile.default_account,
            profile.default_account
        );
    }

    // Import candidates
    let mut imported = 0;
    let mut skipped = 0;

    for (candidate, target) in statement.rows.iter().zip(&targets) {
        let Some(target) = target else {
            eprintln!(
                "  Skipped: {} {} {} (no matching rule)",
                candidate.date, candidate.description, candidate.amount
            );
            skipped += 1;
            continue;
        };
        let target = target.clone();

        // Ensure target account exists
        if get_account_by_name(&conn, &target)?.is_none() {
            eprintln!(
                "  Skipped: {} {} (target account '{}' not found)",
                candidate.date, candidate.description, target
            );
            skipped += 1;
            continue;
        }

        let amount = candidate.amount.to_string();
        let neg_amount = (-candidate.amount).to_string();

        create_transaction_with_sync(
            &conn,
            &NewTransaction {
                date: candidate.date.clone(),
                status: TransactionStatus::Cleared,
                code: candidate.code.clone(),
                description: candidate.description.clone(),
                comment: None,
                postings: vec![
                    NewPosting {
                        account_id: profile.default_account.clone(),
                        amount_quantity: Some(amount),
                        amount_commodity: None,
                        balance_assertion_quantity: None,
                        balance_assertion_commodity: None,
                    },
                    NewPosting {
                        account_id: target,
                        amount_quantity: Some(neg_amount),
                        amount_commodity: None,
                        balance_assertion_quantity: None,
                        balance_assertion_commodity: None,
                    },
                ],
                tags: Vec::new(),
            },
            &cli_sync_context(&conn)?,
        )?;
        imported += 1;
    }

    eprintln!("✓ Imported {imported} transactions ({skipped} skipped)");
    Ok(())
}

/// Load a profile by name from `~/.ldgr/profiles/`.
fn load_profile(vault_dir: &Path, name: Option<&str>, csv_path: &str) -> Result<CsvProfile> {
    if let Some(name) = name {
        let profile_path = vault_dir.join("profiles").join(format!("{name}.json"));
        if profile_path.exists() {
            let json = fs::read_to_string(&profile_path)
                .with_context(|| format!("failed to read profile '{name}'"))?;
            return serde_json::from_str(&json)
                .with_context(|| format!("invalid profile '{name}'"));
        }
        bail!(
            "Profile '{name}' not found at {}.\n\
             Create one with `ldgr import {csv_path} --create-profile`.",
            profile_path.display()
        );
    }

    // Default profile: guess from CSV structure
    eprintln!("No profile specified. Using default US bank format (date=0, desc=1, amount=2).");
    eprintln!("Create a reusable profile with `ldgr import {csv_path} --create-profile`.");
    Ok(CsvProfile {
        name: "default".into(),
        date_column: 0,
        date_format: "%m/%d/%Y".into(),
        description_column: 1,
        amount_column: 2,
        skip_header: true,
        default_account: "Assets:Checking".into(),
        delimiter: None,
        negate_amounts: false,
    })
}

/// Save a profile to `~/.ldgr/profiles/`.
#[allow(dead_code)] // Will be used by --create-profile flow
pub fn save_profile(vault_dir: &Path, profile: &CsvProfile) -> Result<()> {
    let profiles_dir = vault_dir.join("profiles");
    fs::create_dir_all(&profiles_dir)?;

    let path = profiles_dir.join(format!("{}.json", profile.name));
    let json = serde_json::to_string_pretty(profile)?;
    fs::write(&path, json)?;

    eprintln!("✓ Profile saved: {}", path.display());
    Ok(())
}

/// Load rules from `~/.ldgr/rules.json`.
fn load_rules(vault_dir: &Path) -> Vec<ImportRule> {
    let rules_path = vault_dir.join("rules.json");
    if !rules_path.exists() {
        return Vec::new();
    }

    match fs::read_to_string(&rules_path) {
        Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// A CSV profile as the CLI stores it in `profiles/<name>.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CsvProfile {
    pub name: String,
    pub date_column: u32,
    pub date_format: String,
    pub description_column: u32,
    pub amount_column: u32,
    pub skip_header: bool,
    pub default_account: String,
    pub delimiter: Option<char>,
    pub negate_amounts: bool,
}

impl CsvProfile {
    fn mapping(&self) -> CsvMapping {
        CsvMapping {
            delimiter: self.delimiter,
            header_rows: u32::from(self.skip_header),
            date_column: self.date_column,
            date_format: self.date_format.clone(),
            description_column: self.description_column,
            amount: AmountColumns::Single {
                column: self.amount_column,
            },
            decimal_separator: DecimalSeparator::Point,
            flip_sign: self.negate_amounts,
            id_column: None,
        }
    }
}
