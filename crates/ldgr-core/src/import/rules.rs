//! Payee → account rules for statement imports (release-alpha R-08).
//!
//! A rule matches a statement row's description (ignoring case and spacing)
//! and suggests the account for the other side of the transaction. When
//! several rules match, the most specific wins: an exact match before a
//! prefix before a substring, then the longer pattern, then the lower id, so
//! the outcome doesn't depend on the order rules were made or synced in. The
//! user's choice in the import preview always overrides a rule.

use serde::{Deserialize, Serialize};

/// How a rule's pattern is compared with a description.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchType {
    /// The description contains the pattern.
    Contains,
    /// The description starts with the pattern.
    StartsWith,
    /// The description is the pattern.
    Exact,
}

impl MatchType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::StartsWith => "starts_with",
            Self::Exact => "exact",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "contains" => Some(Self::Contains),
            "starts_with" => Some(Self::StartsWith),
            "exact" => Some(Self::Exact),
            _ => None,
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::Exact => 0,
            Self::StartsWith => 1,
            Self::Contains => 2,
        }
    }
}

/// A payee → account rule.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportRule {
    pub id: String,
    pub pattern: String,
    pub match_type: MatchType,
    /// The account suggested for the other side (an id).
    pub account_id: String,
}

impl std::fmt::Debug for ImportRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportRule")
            .field("id", &self.id)
            .field("match_type", &self.match_type)
            .finish_non_exhaustive()
    }
}

/// The longest pattern a rule may have.
pub const MAX_PATTERN_CHARS: usize = 200;

/// Why a rule's pattern can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PatternError {
    #[error("the pattern is empty")]
    Empty,
    #[error("the pattern is longer than {MAX_PATTERN_CHARS} characters")]
    TooLong,
    #[error("the pattern can't contain control characters")]
    Control,
}

/// The pattern as stored: trimmed, inner whitespace collapsed.
///
/// # Errors
///
/// [`PatternError`] for an empty, overlong or control-character pattern.
pub fn clean_pattern(pattern: &str) -> Result<String, PatternError> {
    if pattern
        .chars()
        .any(|c| c.is_control() && !c.is_whitespace())
    {
        return Err(PatternError::Control);
    }
    let cleaned = pattern.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        return Err(PatternError::Empty);
    }
    if cleaned.chars().count() > MAX_PATTERN_CHARS {
        return Err(PatternError::TooLong);
    }
    Ok(cleaned)
}

fn fold(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Whether `rule` matches `description`.
pub fn matches_rule(description: &str, rule: &ImportRule) -> bool {
    let description = fold(description);
    let pattern = fold(&rule.pattern);
    if pattern.is_empty() {
        return false;
    }
    match rule.match_type {
        MatchType::Contains => description.contains(&pattern),
        MatchType::StartsWith => description.starts_with(&pattern),
        MatchType::Exact => description == pattern,
    }
}

/// The most specific rule matching `description`, if any.
pub fn find_rule<'a>(description: &str, rules: &'a [ImportRule]) -> Option<&'a ImportRule> {
    rules
        .iter()
        .filter(|r| matches_rule(description, r))
        .min_by(|a, b| {
            a.match_type
                .rank()
                .cmp(&b.match_type.rank())
                .then_with(|| b.pattern.chars().count().cmp(&a.pattern.chars().count()))
                .then_with(|| a.id.cmp(&b.id))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: &str, pattern: &str, match_type: MatchType, account: &str) -> ImportRule {
        ImportRule {
            id: id.into(),
            pattern: pattern.into(),
            match_type,
            account_id: account.into(),
        }
    }

    #[test]
    fn match_types_ignore_case_and_spacing() {
        let contains = rule("a", "whole foods", MatchType::Contains, "x");
        assert!(matches_rule("POS WHOLE  FOODS #12", &contains));
        assert!(!matches_rule("TRADER JOES", &contains));
        let prefix = rule("b", "STARBUCKS", MatchType::StartsWith, "x");
        assert!(matches_rule("starbucks #456", &prefix));
        assert!(!matches_rule("AT STARBUCKS", &prefix));
        let exact = rule("c", "DIRECT DEPOSIT", MatchType::Exact, "x");
        assert!(matches_rule("direct deposit", &exact));
        assert!(!matches_rule("DIRECT DEPOSIT ACME", &exact));
    }

    #[test]
    fn the_most_specific_rule_wins_whatever_the_order() {
        let rules = vec![
            rule("1", "FOOD", MatchType::Contains, "food"),
            rule("2", "WHOLE FOODS", MatchType::Contains, "groceries"),
            rule("3", "WHOLE", MatchType::StartsWith, "prefix"),
            rule("4", "whole foods market", MatchType::Exact, "exact"),
        ];
        let pick =
            |d: &str, rules: &[ImportRule]| find_rule(d, rules).map(|r| r.account_id.clone());
        assert_eq!(pick("WHOLE FOODS MARKET", &rules).as_deref(), Some("exact"));
        assert_eq!(pick("WHOLE FOODS #1", &rules).as_deref(), Some("prefix"));
        assert_eq!(
            pick("POS WHOLE FOODS", &rules).as_deref(),
            Some("groceries")
        );
        let mut reversed = rules.clone();
        reversed.reverse();
        assert_eq!(
            pick("POS WHOLE FOODS", &reversed).as_deref(),
            Some("groceries")
        );
        assert_eq!(pick("GAS", &rules), None);
    }

    #[test]
    fn patterns_are_cleaned_and_checked() {
        assert_eq!(clean_pattern("  whole   foods ").unwrap(), "whole foods");
        assert_eq!(clean_pattern("   "), Err(PatternError::Empty));
        assert_eq!(clean_pattern("a\u{0}b"), Err(PatternError::Control));
        assert_eq!(clean_pattern(&"x".repeat(201)), Err(PatternError::TooLong));
    }

    #[test]
    fn match_type_strings_round_trip() {
        for t in [MatchType::Contains, MatchType::StartsWith, MatchType::Exact] {
            assert_eq!(MatchType::parse(t.as_str()), Some(t));
        }
        assert_eq!(MatchType::parse("regex"), None);
    }
}
