//! Master-password policy (release-alpha R-01; ADR-013 §4, **provisional**
//! while ADR-013 is proposed).
//!
//! Whether a password is valid at all (normalization, length, size) is the
//! shared format's rule, checked only by `kafkade_crypt::NewPassword::new`
//! (spec 003, FR-004). ldgr adds one rule the format allows on top: a
//! `zxcvbn` score of at least [`MIN_SCORE`], with the vault name's words as
//! user inputs (so a password built from the vault name scores lower). The
//! estimator version is pinned (`zxcvbn = "=3.1.2"`) so the same password
//! always gets the same verdict. Results never contain the password.

use unicode_normalization::UnicodeNormalization;

/// The format's minimum length, used only in the message that asks for a
/// longer password; `NewPassword::new` decides.
pub const MIN_CHARS: usize = 12;
/// Minimum `zxcvbn` score, 0–4 (provisional, ADR-013 §4).
pub const MIN_SCORE: u8 = 3;

/// The verdict on a candidate master password.
#[derive(Clone, PartialEq, Eq)]
pub struct PassphraseCheck {
    /// Characters after NFC normalization, for display.
    pub length: usize,
    /// `zxcvbn` score, 0 (weakest) to 4.
    pub score: u8,
    /// Valid in the shared format and meets ldgr's policy.
    pub acceptable: bool,
    /// Why it is weak or refused, if there is a reason to show.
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

/// Why the shared format refuses a new password.
fn format_refusal(e: kafkade_crypt::CryptError) -> PassphraseError {
    match e {
        kafkade_crypt::CryptError::PasswordTooShort => PassphraseError::TooShort,
        _ => PassphraseError::TooLong,
    }
}

/// Check `password` against the format and ldgr's policy; `vault_name` lowers
/// the score of passwords built from it.
pub fn check_passphrase(password: &str, vault_name: &str) -> PassphraseCheck {
    // Score and count the NFC text `kafkade-crypt` hashes: lent by `NewPassword`
    // when the format accepts the password (spec 007, S8); a refused one has none
    // to lend, so its hint uses the same NFC form, computed here.
    let new = kafkade_crypt::NewPassword::new(password);
    let normalized: std::borrow::Cow<'_, str> = match &new {
        Ok(p) => p.as_str().into(),
        Err(_) => password.nfc().collect::<String>().into(),
    };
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
    let refusal = new.as_ref().err().copied().map(format_refusal);
    match refusal {
        Some(PassphraseError::TooShort) => {
            suggestions.insert(0, format!("Use at least {MIN_CHARS} characters."));
        }
        Some(_) => warning = Some("This password is too long.".to_string()),
        None => {}
    }
    PassphraseCheck {
        length,
        score,
        acceptable: refusal.is_none() && score >= MIN_SCORE,
        warning,
        suggestions,
    }
}

/// Why a new master password was refused. Never contains the password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PassphraseError {
    /// Valid in the format but too easy to guess (`zxcvbn` score below [`MIN_SCORE`]).
    #[error("the master password doesn't meet the strength policy")]
    Weak,
    /// Too short for the shared format.
    #[error("the master password is too short")]
    TooShort,
    /// Too long for the shared format.
    #[error("the master password is too long")]
    TooLong,
}

/// A new master password for the shared vault format (spec 003, research R9):
/// the format's rules (`kafkade_crypt::NewPassword::new`), then ldgr's
/// strength policy ([`check_passphrase`]). The result is the normalized
/// password, wiped when dropped.
pub fn new_password(
    password: &str,
    vault_name: &str,
) -> Result<kafkade_crypt::NewPassword, PassphraseError> {
    let new = kafkade_crypt::NewPassword::new(password).map_err(|e| match e {
        kafkade_crypt::CryptError::PasswordTooShort => PassphraseError::TooShort,
        _ => PassphraseError::TooLong,
    })?;
    if check_passphrase(password, vault_name).score < MIN_SCORE {
        return Err(PassphraseError::Weak);
    }
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_password_checks_format_then_policy() {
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
    fn the_byte_limit_is_the_formats_after_nfc() {
        // Over 1,024 bytes as typed (decomposed), under it after NFC: the format accepts it, so ldgr must too.
        let pw = format!(
            "correct horse battery staple wobbly {}",
            "e\u{301}".repeat(360)
        );
        assert!(pw.len() > 1024);
        assert!(kafkade_crypt::NewPassword::new(&pw).is_ok());
        assert!(check_passphrase(&pw, "Personal Finances").acceptable);
        assert!(new_password(&pw, "Personal Finances").is_ok());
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
        assert!(!check_passphrase(&"a".repeat(1025), "v").acceptable);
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
