//! Transaction balancing and amount inference (release-alpha R-05).
//!
//! A transaction balances when its postings sum to zero in every commodity.
//! One posting may leave its amount out; it is inferred as the negated sum of
//! the others, which must then be in a single commodity. A posting without a
//! commodity is in the empty commodity `""`. All sums are exact.
//!
//! New writes use [`check_balanced`]. Reads use [`resolve_lenient`], which
//! never fails: stored transactions (imported or synced before these rules)
//! may be unbalanced or have amounts that can't be inferred, and those must not
//! stop the rest of the ledger from loading. Errors and `Debug` output never
//! include amounts or commodities (release-alpha N-12).

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use super::quantity::checked_exact_add;

/// One posting's amount as stored: `quantity` is `None` when it was left out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PostingAmount<'a> {
    pub quantity: Option<Decimal>,
    /// `""` when the posting has no commodity.
    pub commodity: &'a str,
}

/// A posting's amount after inference.
#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedAmount {
    pub quantity: Decimal,
    pub commodity: String,
    /// The amount was left out and inferred from the other postings.
    pub inferred: bool,
}

/// Why a transaction doesn't balance or an amount can't be inferred.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BalanceError {
    #[error("a transaction needs at least two postings")]
    TooFewPostings,
    #[error("only one posting may leave its amount out")]
    MultipleElided,
    #[error(
        "the missing amount can't be inferred: the other postings don't balance in a single commodity"
    )]
    Ambiguous,
    #[error("the missing amount can't be inferred in its commodity: the rest is in another one")]
    CommodityMismatch,
    #[error("the transaction doesn't balance in every commodity")]
    Unbalanced,
    #[error("the amounts can't be totalled exactly (too large or too precise)")]
    Inexact,
}

/// Resolve every posting's amount, inferring the one left out. Doesn't check
/// that the result balances (see [`check_balanced`]).
///
/// # Errors
///
/// [`BalanceError::MultipleElided`], [`BalanceError::Ambiguous`],
/// [`BalanceError::CommodityMismatch`] or [`BalanceError::Inexact`].
pub fn resolve(postings: &[PostingAmount<'_>]) -> Result<Vec<ResolvedAmount>, BalanceError> {
    let mut elided = None;
    let mut sums: BTreeMap<&str, Decimal> = BTreeMap::new();
    for (i, p) in postings.iter().enumerate() {
        match p.quantity {
            None if elided.is_some() => return Err(BalanceError::MultipleElided),
            None => elided = Some(i),
            Some(q) => {
                let sum = sums.entry(p.commodity).or_insert(Decimal::ZERO);
                *sum = checked_exact_add(*sum, q).ok_or(BalanceError::Inexact)?;
            }
        }
    }

    let inferred = match elided {
        None => None,
        Some(i) => {
            let own = postings[i].commodity;
            let mut rest = sums.into_iter().filter(|(_, sum)| !sum.is_zero());
            let (commodity, quantity) = match (rest.next(), rest.next()) {
                (None, _) => (own, Decimal::ZERO),
                (Some((c, sum)), None) => {
                    if !own.is_empty() && own != c {
                        return Err(BalanceError::CommodityMismatch);
                    }
                    (c, -sum)
                }
                (Some(_), Some(_)) => return Err(BalanceError::Ambiguous),
            };
            Some((i, commodity.to_string(), quantity))
        }
    };

    Ok(postings
        .iter()
        .enumerate()
        .map(|(i, p)| match (&inferred, p.quantity) {
            (Some((at, commodity, quantity)), _) if *at == i => ResolvedAmount {
                quantity: *quantity,
                commodity: commodity.clone(),
                inferred: true,
            },
            (_, q) => ResolvedAmount {
                quantity: q.unwrap_or_default(),
                commodity: p.commodity.to_string(),
                inferred: false,
            },
        })
        .collect())
}

/// What a set of postings resolves to, for saving ([`check_balanced`]) and for
/// showing whether an entry balances while it's typed (the same rules).
#[derive(Clone, PartialEq, Eq)]
pub struct Evaluation {
    /// Each posting's amount after inference, when they could be resolved.
    pub resolved: Option<Vec<ResolvedAmount>>,
    /// Per commodity, how far the resolved amounts are from balancing
    /// (nonzero sums only, by commodity).
    pub residuals: Vec<(String, Decimal)>,
    /// Why the postings can't be saved, if they can't.
    pub error: Option<BalanceError>,
}

impl std::fmt::Debug for Evaluation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Evaluation")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

/// Resolve and total postings exactly, reporting the first reason they can't
/// be saved and, when they resolve but don't balance, the residual per
/// commodity.
pub fn evaluate(postings: &[PostingAmount<'_>]) -> Evaluation {
    let fail = |error| Evaluation {
        resolved: None,
        residuals: Vec::new(),
        error: Some(error),
    };
    let resolved = match resolve(postings) {
        Ok(resolved) => resolved,
        Err(e) => return fail(e),
    };
    let mut sums: BTreeMap<&str, Decimal> = BTreeMap::new();
    for r in &resolved {
        let sum = sums.entry(&r.commodity).or_insert(Decimal::ZERO);
        match checked_exact_add(*sum, r.quantity) {
            Some(total) => *sum = total,
            None => return fail(BalanceError::Inexact),
        }
    }
    let residuals: Vec<(String, Decimal)> = sums
        .into_iter()
        .filter(|(_, sum)| !sum.is_zero())
        .map(|(c, sum)| (c.to_string(), sum))
        .collect();
    let error = if postings.len() < 2 {
        Some(BalanceError::TooFewPostings)
    } else if !residuals.is_empty() {
        Some(BalanceError::Unbalanced)
    } else {
        None
    };
    Evaluation {
        resolved: Some(resolved),
        residuals,
        error,
    }
}

/// Check that a new or edited transaction balances in every commodity, and
/// return its resolved amounts.
///
/// # Errors
///
/// [`BalanceError::TooFewPostings`], [`BalanceError::Unbalanced`] or any error
/// from [`resolve`].
pub fn check_balanced(postings: &[PostingAmount<'_>]) -> Result<Vec<ResolvedAmount>, BalanceError> {
    if postings.len() < 2 {
        return Err(BalanceError::TooFewPostings);
    }
    let evaluation = evaluate(postings);
    match (evaluation.error, evaluation.resolved) {
        (Some(error), _) => Err(error),
        (None, Some(resolved)) => Ok(resolved),
        (None, None) => Err(BalanceError::Inexact),
    }
}

/// Resolve amounts for display and totals without ever failing: explicit
/// amounts are kept as stored, and an omitted amount that can't be inferred is
/// `None` (unresolved) rather than zero.
pub fn resolve_lenient(postings: &[PostingAmount<'_>]) -> Vec<Option<ResolvedAmount>> {
    match resolve(postings) {
        Ok(resolved) => resolved.into_iter().map(Some).collect(),
        Err(_) => postings
            .iter()
            .map(|p| {
                p.quantity.map(|quantity| ResolvedAmount {
                    quantity,
                    commodity: p.commodity.to_string(),
                    inferred: false,
                })
            })
            .collect(),
    }
}

impl std::fmt::Debug for PostingAmount<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PostingAmount").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ResolvedAmount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedAmount")
            .field("inferred", &self.inferred)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::quantity::parse_exact;

    fn p(q: Option<&str>, c: &'static str) -> PostingAmount<'static> {
        PostingAmount {
            quantity: q.map(|q| parse_exact(q).unwrap()),
            commodity: c,
        }
    }

    fn amounts(r: &[ResolvedAmount]) -> Vec<(String, String, bool)> {
        r.iter()
            .map(|r| (r.quantity.to_string(), r.commodity.clone(), r.inferred))
            .collect()
    }

    #[test]
    fn balanced_explicit_amounts_pass() {
        let r = check_balanced(&[p(Some("10.50"), "USD"), p(Some("-10.5"), "USD")]).unwrap();
        assert_eq!(
            amounts(&r),
            [
                ("10.50".into(), "USD".into(), false),
                ("-10.5".into(), "USD".into(), false)
            ]
        );
        // Each commodity balances on its own.
        check_balanced(&[
            p(Some("1"), "USD"),
            p(Some("-1"), "USD"),
            p(Some("2"), "EUR"),
            p(Some("-2"), "EUR"),
        ])
        .unwrap();
    }

    #[test]
    fn one_missing_amount_is_inferred_exactly() {
        let r =
            check_balanced(&[p(Some("0.1"), "USD"), p(Some("0.2"), "USD"), p(None, "")]).unwrap();
        assert_eq!(
            r[2],
            ResolvedAmount {
                quantity: parse_exact("-0.3").unwrap(),
                commodity: "USD".into(),
                inferred: true,
            }
        );
        // The missing posting may name the commodity it will be in.
        let r = check_balanced(&[p(Some("5"), "USD"), p(None, "USD")]).unwrap();
        assert_eq!(r[1].quantity, parse_exact("-5").unwrap());
        // Nothing to balance: zero, in the posting's own commodity.
        let r =
            check_balanced(&[p(Some("5"), "USD"), p(Some("-5"), "USD"), p(None, "EUR")]).unwrap();
        assert_eq!(amounts(&r[2..]), [("0".into(), "EUR".into(), true)]);
    }

    #[test]
    fn unbalanced_and_uninferable_are_rejected() {
        assert_eq!(
            check_balanced(&[p(Some("5"), "USD"), p(Some("-4"), "USD")]),
            Err(BalanceError::Unbalanced)
        );
        assert_eq!(
            check_balanced(&[p(Some("5"), "USD"), p(Some("-5"), "EUR")]),
            Err(BalanceError::Unbalanced)
        );
        assert_eq!(
            check_balanced(&[p(Some("5"), "USD"), p(None, ""), p(None, "")]),
            Err(BalanceError::MultipleElided)
        );
        assert_eq!(
            check_balanced(&[p(Some("5"), "USD"), p(Some("3"), "EUR"), p(None, "")]),
            Err(BalanceError::Ambiguous)
        );
        assert_eq!(
            check_balanced(&[p(Some("5"), "USD"), p(None, "EUR")]),
            Err(BalanceError::CommodityMismatch)
        );
        assert_eq!(
            check_balanced(&[p(Some("5"), "USD")]),
            Err(BalanceError::TooFewPostings)
        );
        let max = "79228162514264337593543950335";
        assert_eq!(
            check_balanced(&[p(Some(max), "USD"), p(Some(max), "USD"), p(None, "")]),
            Err(BalanceError::Inexact)
        );
    }

    #[test]
    fn a_missing_amount_in_an_empty_commodity_balances_unnamed_amounts() {
        let r = check_balanced(&[p(Some("7"), ""), p(None, "")]).unwrap();
        assert_eq!(amounts(&r[1..]), [("-7".into(), String::new(), true)]);
    }

    #[test]
    fn lenient_resolution_never_fails_and_never_invents_zero() {
        let r = resolve_lenient(&[p(Some("5"), "USD"), p(None, ""), p(None, "")]);
        assert_eq!(r[0].as_ref().unwrap().quantity, parse_exact("5").unwrap());
        assert!(r[1].is_none() && r[2].is_none());
        // Unbalanced but complete: shown as stored.
        let r = resolve_lenient(&[p(Some("5"), "USD"), p(Some("-4"), "USD")]);
        assert!(r.iter().all(Option::is_some));
        let r = resolve_lenient(&[p(Some("5"), "USD"), p(None, "")]);
        assert_eq!(r[1].as_ref().unwrap().quantity, parse_exact("-5").unwrap());
    }

    #[test]
    fn errors_do_not_echo_amounts() {
        let msg = check_balanced(&[p(Some("12345.67"), "USD"), p(Some("-1"), "USD")])
            .unwrap_err()
            .to_string();
        assert!(!msg.contains("12345") && !msg.contains("USD"), "{msg}");
        let resolved = check_balanced(&[p(Some("12345.67"), "USD"), p(None, "")]).unwrap();
        let debug = format!("{resolved:?} {:?}", p(Some("12345.67"), "USD"));
        assert!(
            !debug.contains("12345") && !debug.contains("USD"),
            "{debug}"
        );
    }

    #[test]
    fn evaluation_matches_saving_and_explains_why() {
        let usd = |q: &str| PostingAmount {
            quantity: Some(q.parse().unwrap()),
            commodity: "USD",
        };
        let elided = |c| PostingAmount {
            quantity: None,
            commodity: c,
        };
        let eur = |q: &str| PostingAmount {
            quantity: Some(q.parse().unwrap()),
            commodity: "EUR",
        };

        let balanced = [usd("86.42"), usd("-86.42")];
        let e = evaluate(&balanced);
        assert!(e.error.is_none() && e.residuals.is_empty());
        assert!(check_balanced(&balanced).is_ok());

        let inferred = [usd("86.42"), elided("")];
        let e = evaluate(&inferred);
        let resolved = e.resolved.unwrap();
        assert!(resolved[1].inferred);
        assert_eq!(resolved[1].quantity.to_string(), "-86.42");
        assert!(e.error.is_none());

        let off = [usd("86.42"), usd("-80.00"), eur("5"), eur("-5")];
        let e = evaluate(&off);
        assert_eq!(e.error, Some(BalanceError::Unbalanced));
        assert_eq!(e.residuals.len(), 1);
        assert_eq!(
            (
                e.residuals[0].0.as_str(),
                e.residuals[0].1.to_string().as_str()
            ),
            ("USD", "6.42")
        );
        assert_eq!(check_balanced(&off).unwrap_err(), BalanceError::Unbalanced);

        let one = [usd("1")];
        assert_eq!(evaluate(&one).error, Some(BalanceError::TooFewPostings));
        assert_eq!(evaluate(&[]).error, Some(BalanceError::TooFewPostings));
        assert_eq!(
            evaluate(&[elided(""), elided("")]).error,
            Some(BalanceError::MultipleElided)
        );
        assert_eq!(
            evaluate(&[usd("1"), eur("1"), elided("")]).error,
            Some(BalanceError::Ambiguous)
        );
        // One commodity already balances; the elided amount takes the residual.
        let e = evaluate(&[usd("5"), usd("-5"), eur("3"), elided("")]);
        assert!(e.error.is_none());
        assert_eq!(e.resolved.unwrap()[3].commodity, "EUR");
        let max = rust_decimal::Decimal::MAX.to_string();
        let big = PostingAmount {
            quantity: Some(max.parse().unwrap()),
            commodity: "USD",
        };
        assert_eq!(evaluate(&[big, big]).error, Some(BalanceError::Inexact));
    }
}
