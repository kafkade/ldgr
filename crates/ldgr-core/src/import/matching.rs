//! Duplicate detection for statement imports (release-alpha R-07).
//!
//! Each statement row is compared with the transactions already posted to the
//! same account in the same commodity (the caller scopes `existing`). Matching
//! is one-to-one: an existing posting accounts for at most one row, so two
//! identical coffees on one day import twice and re-import as two duplicates.
//!
//! 1. **Duplicate by id**: the row's bank id equals an existing code.
//! 2. **Duplicate by fields**: same date, amount and description (ignoring
//!    case and spacing), unless both have bank ids that differ.
//! 3. **Uncertain**: same amount within [`UNCERTAIN_DAYS`] days, unless both
//!    have bank ids that differ. The user decides.
//! 4. Otherwise **new**.

use rust_decimal::Decimal;

use super::profile::StatementRow;

/// How many days apart an equal amount still counts as a possible duplicate.
pub const UNCERTAIN_DAYS: i64 = 3;

/// A posting already in the vault, for matching.
#[derive(Clone, PartialEq, Eq)]
pub struct ExistingPosting {
    pub transaction_id: String,
    pub date: String,
    pub description: String,
    /// The posting's amount (inferred if it was left out).
    pub amount: Decimal,
    pub code: Option<String>,
}

impl std::fmt::Debug for ExistingPosting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExistingPosting")
            .field("transaction_id", &self.transaction_id)
            .finish_non_exhaustive()
    }
}

/// What a statement row is, relative to the vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchStatus {
    New,
    /// Already imported: `existing` is the index of the matching posting.
    Duplicate {
        existing: usize,
    },
    /// Possibly already imported: the user decides.
    Uncertain {
        existing: usize,
    },
}

/// Classify every row against `existing`, in row order.
pub fn match_rows(rows: &[StatementRow], existing: &[ExistingPosting]) -> Vec<MatchStatus> {
    let mut used = vec![false; existing.len()];
    let mut status = vec![MatchStatus::New; rows.len()];

    for (i, row) in rows.iter().enumerate() {
        let Some(code) = &row.code else { continue };
        if let Some(e) =
            (0..existing.len()).find(|&e| !used[e] && existing[e].code.as_ref() == Some(code))
        {
            used[e] = true;
            status[i] = MatchStatus::Duplicate { existing: e };
        }
    }

    for (i, row) in rows.iter().enumerate() {
        if status[i] != MatchStatus::New {
            continue;
        }
        let description = normalize(&row.description);
        if let Some(e) = (0..existing.len()).find(|&e| {
            let ex = &existing[e];
            !used[e]
                && compatible_codes(row, ex)
                && ex.date == row.date
                && ex.amount == row.amount
                && normalize(&ex.description) == description
        }) {
            used[e] = true;
            status[i] = MatchStatus::Duplicate { existing: e };
        }
    }

    for (i, row) in rows.iter().enumerate() {
        if status[i] != MatchStatus::New {
            continue;
        }
        let description = normalize(&row.description);
        let best = (0..existing.len())
            .filter(|&e| {
                let ex = &existing[e];
                !used[e] && compatible_codes(row, ex) && ex.amount == row.amount
            })
            .filter_map(|e| days_apart(&row.date, &existing[e].date).map(|d| (e, d)))
            .filter(|(_, d)| *d <= UNCERTAIN_DAYS)
            .min_by_key(|(e, d)| (*d, normalize(&existing[*e].description) != description, *e));
        if let Some((e, _)) = best {
            status[i] = MatchStatus::Uncertain { existing: e };
        }
    }
    status
}

/// Two different bank ids mean two different transactions.
fn compatible_codes(row: &StatementRow, existing: &ExistingPosting) -> bool {
    match (&row.code, &existing.code) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

fn normalize(description: &str) -> String {
    description
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn days_apart(a: &str, b: &str) -> Option<i64> {
    let a = chrono::NaiveDate::parse_from_str(a, "%Y-%m-%d").ok()?;
    let b = chrono::NaiveDate::parse_from_str(b, "%Y-%m-%d").ok()?;
    Some((a - b).num_days().abs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use MatchStatus::{Duplicate, New, Uncertain};

    fn row(date: &str, description: &str, amount: &str, code: Option<&str>) -> StatementRow {
        StatementRow {
            line: 1,
            date: date.into(),
            description: description.into(),
            amount: amount.parse().unwrap(),
            code: code.map(String::from),
        }
    }

    fn existing(
        date: &str,
        description: &str,
        amount: &str,
        code: Option<&str>,
    ) -> ExistingPosting {
        ExistingPosting {
            transaction_id: format!("t-{date}-{description}"),
            date: date.into(),
            description: description.into(),
            amount: amount.parse().unwrap(),
            code: code.map(String::from),
        }
    }

    #[test]
    fn a_bank_id_matches_whatever_else_changed() {
        let ex = [existing(
            "2024-01-10",
            "Groceries (edited)",
            "-42.50",
            Some("F1"),
        )];
        let rows = [row("2024-01-15", "WHOLE FOODS", "-42.50", Some("F1"))];
        assert_eq!(match_rows(&rows, &ex), vec![Duplicate { existing: 0 }]);
    }

    #[test]
    fn equal_fields_match_ignoring_case_spacing_and_amount_scale() {
        let ex = [existing("2024-01-15", "whole foods", "-42.5", None)];
        let rows = [row("2024-01-15", "WHOLE  FOODS", "-42.50", None)];
        assert_eq!(match_rows(&rows, &ex), vec![Duplicate { existing: 0 }]);
    }

    #[test]
    fn matching_is_one_to_one() {
        let ex = [existing("2024-01-15", "COFFEE", "-4.50", None)];
        let rows = [
            row("2024-01-15", "COFFEE", "-4.50", None),
            row("2024-01-15", "COFFEE", "-4.50", None),
        ];
        assert_eq!(match_rows(&rows, &ex), vec![Duplicate { existing: 0 }, New]);
    }

    #[test]
    fn reimporting_the_same_rows_finds_every_one() {
        let ex = [
            existing("2024-01-15", "COFFEE", "-4.50", None),
            existing("2024-01-15", "COFFEE", "-4.50", None),
        ];
        let rows = [
            row("2024-01-15", "COFFEE", "-4.50", None),
            row("2024-01-15", "COFFEE", "-4.50", None),
        ];
        assert_eq!(
            match_rows(&rows, &ex),
            vec![Duplicate { existing: 0 }, Duplicate { existing: 1 }]
        );
    }

    #[test]
    fn same_amount_nearby_is_uncertain_and_the_closest_wins() {
        let ex = [
            existing("2024-01-12", "STORE", "-42.50", None),
            existing("2024-01-14", "SHOP", "-42.50", None),
        ];
        let rows = [row("2024-01-15", "STORE", "-42.50", None)];
        assert_eq!(match_rows(&rows, &ex), vec![Uncertain { existing: 1 }]);
        let far = [row("2024-01-20", "STORE", "-42.50", None)];
        assert_eq!(match_rows(&far, &ex), vec![New]);
    }

    #[test]
    fn different_bank_ids_never_match() {
        let ex = [existing("2024-01-15", "COFFEE", "-4.50", Some("F1"))];
        let rows = [row("2024-01-15", "COFFEE", "-4.50", Some("F2"))];
        assert_eq!(match_rows(&rows, &ex), vec![New]);
    }

    #[test]
    fn a_used_posting_isnt_offered_as_uncertain() {
        let ex = [existing("2024-01-15", "COFFEE", "-4.50", None)];
        let rows = [
            row("2024-01-15", "COFFEE", "-4.50", None),
            row("2024-01-16", "COFFEE", "-4.50", None),
        ];
        assert_eq!(match_rows(&rows, &ex), vec![Duplicate { existing: 0 }, New]);
    }
}
