//! Master-password policy (release-alpha R-01; ADR-013 §4, **provisional**
//! while ADR-013 is proposed).
//!
//! A new master password must have at least [`MIN_CHARS`] characters, counted
//! after Unicode NFC normalization, and a `zxcvbn` score of at least
//! [`MIN_SCORE`], with the vault name's words as user inputs (so a password
//! built from the vault name scores lower). The estimator version is pinned
//! (`zxcvbn = "=3.1.2"`) so the same password always gets the same verdict.
//!
//! This only *checks* the password: the key-derivation input is unchanged
//! (UTF-8 bytes as typed); hashing the NFC form belongs to the format-v2 key
//! derivation (ADR-013 §3). Results never contain the password.

use unicode_normalization::UnicodeNormalization;

/// Minimum length in characters after NFC (provisional, ADR-013 §4).
pub const MIN_CHARS: usize = 12;
/// Minimum `zxcvbn` score, 0–4 (provisional, ADR-013 §4).
pub const MIN_SCORE: u8 = 3;
/// Passwords longer than this (in bytes) are refused (ADR-013 §3 bound).
pub const MAX_BYTES: usize = 1024;

/// The verdict on a candidate master password.
#[derive(Clone, PartialEq, Eq)]
pub struct PassphraseCheck {
    /// Characters after NFC normalization.
    pub length: usize,
    /// `zxcvbn` score, 0 (weakest) to 4.
    pub score: u8,
    /// Meets the policy.
    pub acceptable: bool,
    /// Why it is weak, if `zxcvbn` has a warning.
    pub warning: Option<String>,
    /// How to make it stronger.
    pub suggestions: Vec<String>,
}

impl std::fmt::Debug for PassphraseCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PassphraseCheck")
            .field("score", &self.score)
            .field("acceptable", &self.acceptable)
            .finish_non_exhaustive()
    }
}

/// Check `password` against the policy; `vault_name` lowers the score of
/// passwords built from it.
pub fn check_passphrase(password: &str, vault_name: &str) -> PassphraseCheck {
    let normalized: String = password.nfc().collect();
    let length = normalized.chars().count();
    let words: Vec<String> = vault_name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect();
    let mut inputs: Vec<&str> = words.iter().map(String::as_str).collect();
    inputs.push("ldgr");
    let entropy = zxcvbn::zxcvbn(&normalized, &inputs);
    let score = u8::from(entropy.score());
    let mut warning = entropy
        .feedback()
        .and_then(zxcvbn::feedback::Feedback::warning)
        .map(|w| w.to_string());
    let mut suggestions: Vec<String> = entropy
        .feedback()
        .map(|f| f.suggestions().iter().map(ToString::to_string).collect())
        .unwrap_or_default();
    if length < MIN_CHARS {
        suggestions.insert(0, format!("Use at least {MIN_CHARS} characters."));
    }
    if password.len() > MAX_BYTES {
        warning = Some(format!("Use at most {MAX_BYTES} bytes."));
    }
    PassphraseCheck {
        length,
        score,
        acceptable: length >= MIN_CHARS && score >= MIN_SCORE && password.len() <= MAX_BYTES,
        warning,
        suggestions,
    }
}

/// Why a new master password was refused. Never contains the password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PassphraseError {
    /// Long enough but too easy to guess (`zxcvbn` score below [`MIN_SCORE`]).
    #[error("the master password doesn't meet the strength policy")]
    Weak,
    /// Fewer than [`MIN_CHARS`] characters after NFC.
    #[error("the master password is too short")]
    TooShort,
    /// More than [`MAX_BYTES`] bytes.
    #[error("the master password is too long")]
    TooLong,
}

/// A new master password for the shared vault format (spec 003, research R9):
/// ldgr's policy first ([`check_passphrase`]), then the format's own rules
/// (`kafkade_crypt::NewPassword::new`: NFC, at most 1,024 bytes, at least 12
/// characters). The result is the normalized password, wiped when dropped.
pub fn new_password(
    password: &str,
    vault_name: &str,
) -> Result<kafkade_crypt::NewPassword, PassphraseError> {
    let check = check_passphrase(password, vault_name);
    if !check.acceptable {
        return Err(if password.len() > MAX_BYTES {
            PassphraseError::TooLong
        } else if check.length < MIN_CHARS {
            PassphraseError::TooShort
        } else {
            PassphraseError::Weak
        });
    }
    kafkade_crypt::NewPassword::new(password).map_err(|e| match e {
        kafkade_crypt::CryptError::PasswordTooShort => PassphraseError::TooShort,
        _ => PassphraseError::TooLong,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_password_checks_policy_then_format() {
        let name = "Personal Finances";
        assert_eq!(
            new_password("password1234", name).unwrap_err(),
            PassphraseError::Weak
        );
        assert_eq!(
            new_password("x7#Lq!vB2@z", name).unwrap_err(),
            PassphraseError::TooShort,
            "11 characters"
        );
        assert_eq!(
            new_password(&"Zq9!".repeat(256).replacen('Z', "ZZ", 1), name).unwrap_err(),
            PassphraseError::TooLong,
            "1,025 bytes"
        );
        // Eleven characters after NFC, though 22 scalar values as typed.
        assert_eq!(
            new_password(&"e\u{301}".repeat(11), name).unwrap_err(),
            PassphraseError::TooShort
        );
        // A strong password typed decomposed passes both rules.
        let decomposed = "correct horse battery staple wobbly cafe\u{301}";
        assert!(new_password(decomposed, name).is_ok());
        assert!(new_password("correct horse battery staple wobbly", name).is_ok());
        let text = format!("{:?}", new_password(decomposed, name).unwrap());
        assert!(!text.contains("horse"), "{text}");
    }

    #[test]
    fn short_or_guessable_passwords_are_refused() {
        for weak in [
            "",
            "password",
            "Tr0ub4dor&3",
            "correcthorse",
            "aaaaaaaaaaaaaaaa",
            "123456789012",
        ] {
            let c = check_passphrase(weak, "Personal Finances");
            assert!(!c.acceptable, "{weak:?} accepted: {c:?}");
        }
        let short = check_passphrase("x7#Lq!", "v");
        assert_eq!(short.length, 6);
        assert!(short.suggestions[0].contains("12"));
    }

    #[test]
    fn long_unpredictable_passwords_pass() {
        let c = check_passphrase("correct horse battery staple wobbly", "Personal Finances");
        assert!(c.acceptable, "{c:?}");
        assert!(c.score >= MIN_SCORE);
    }

    #[test]
    fn the_vault_name_counts_against_the_password() {
        let name = "Bluebell Orchard Ledger";
        let pw = "bluebellorchardledger";
        assert!(check_passphrase(pw, name).score < check_passphrase(pw, "x").score);
    }

    #[test]
    fn length_is_counted_after_nfc() {
        // "é" as e + combining acute is one character after NFC.
        let decomposed = "e\u{301}".repeat(11);
        assert_eq!(check_passphrase(&decomposed, "v").length, 11);
        assert!(!check_passphrase(&"a".repeat(MAX_BYTES + 1), "v").acceptable);
    }

    #[test]
    fn verdicts_are_stable_and_never_echo_the_password() {
        let pw = "s3cret-Pineapple-Galaxy";
        let a = check_passphrase(pw, "Home");
        assert_eq!(a, check_passphrase(pw, "Home"));
        let text = format!("{a:?} {:?} {:?}", a.warning, a.suggestions);
        assert!(!text.contains("Pineapple"), "{text}");
    }
}
