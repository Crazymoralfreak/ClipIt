//! Secret detection: cards, tokens, Russian IDs, and a weak password guess.

use clipit_core::SecretKind;
use regex::Regex;
use std::sync::OnceLock;

fn jwt_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?i)^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$").expect("jwt")
    })
}

fn bearer_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?i)^Bearer\s+[A-Za-z0-9\-._~+/]+=*$").expect("bearer"))
}

fn keys_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r"(?i)^(sk|pk)[_-][A-Za-z0-9]{16,}$|^AKIA[0-9A-Z]{16}$|^ghp_[A-Za-z0-9]{20,}$|^xox[baprs]-[A-Za-z0-9-]{10,}$",
        )
        .expect("keys")
    })
}

fn card_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"^(?:\d[ -]*?){13,19}$").expect("card"))
}

fn inn_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"^\d{10}$|^\d{12}$").expect("inn"))
}

fn snils_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"^\d{3}-\d{3}-\d{3}\s\d{2}$").expect("snils"))
}

fn passport_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"^\d{2} ?\d{2} ?\d{6}$").expect("passport"))
}

/// What to look for besides the signs that are always looked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Take ten digits written as the series and the number of a Russian
    /// passport for one. Off unless the user asked: an order number or a
    /// phone without its code looks the same.
    pub passport: bool,
}

/// Detects a secret in trimmed text with the signs that are always looked for.
pub fn detect_secret(text: &str) -> SecretKind {
    detect_secret_with(text, Options::default())
}

/// Detects a secret in trimmed text. Stronger matches win over the password guess.
pub fn detect_secret_with(text: &str, options: Options) -> SecretKind {
    if text.is_empty() {
        return SecretKind::None;
    }
    if jwt_re().is_match(text) || bearer_re().is_match(text) || keys_re().is_match(text) {
        return SecretKind::Token;
    }
    if card_re().is_match(text) {
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        if luhn_ok(&digits) {
            return SecretKind::CreditCard;
        }
    }
    if inn_re().is_match(text) && inn_ok(text) {
        return SecretKind::Inn;
    }
    if snils_re().is_match(text) && snils_ok(text) {
        return SecretKind::Snils;
    }
    if options.passport && passport_re().is_match(text) {
        return SecretKind::Passport;
    }
    if looks_like_password(text) {
        return SecretKind::Password;
    }
    SecretKind::None
}

fn luhn_ok(digits: &str) -> bool {
    if !(13..=19).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut sum = 0_u32;
    let mut alt = false;
    for b in digits.bytes().rev() {
        let mut d = u32::from(b - b'0');
        if alt {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
        alt = !alt;
    }
    sum.is_multiple_of(10)
}

fn inn_ok(digits: &str) -> bool {
    let bytes: Vec<u32> = digits.bytes().map(|b| u32::from(b - b'0')).collect();
    match bytes.len() {
        10 => {
            const W: [u32; 9] = [2, 4, 10, 3, 5, 9, 4, 6, 8];
            let sum: u32 = W.iter().zip(&bytes).map(|(w, d)| w * d).sum();
            bytes[9] == (sum % 11) % 10
        }
        12 => {
            const W1: [u32; 10] = [7, 2, 4, 10, 3, 5, 9, 4, 6, 8];
            const W2: [u32; 11] = [3, 7, 2, 4, 10, 3, 5, 9, 4, 6, 8];
            let n11 = (W1.iter().zip(&bytes).map(|(w, d)| w * d).sum::<u32>() % 11) % 10;
            let n12 = (W2.iter().zip(&bytes).map(|(w, d)| w * d).sum::<u32>() % 11) % 10;
            bytes[10] == n11 && bytes[11] == n12
        }
        _ => false,
    }
}

fn snils_ok(text: &str) -> bool {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 11 {
        return false;
    }
    let number: Vec<u32> = digits[..9].bytes().map(|b| u32::from(b - b'0')).collect();
    let check: u32 = digits[9..].parse().unwrap_or(99);
    let value: u32 = number
        .iter()
        .enumerate()
        .map(|(i, d)| d * (9 - i as u32))
        .sum();
    let expected = match value % 101 {
        100 => 0,
        other => other,
    };
    check == expected
}

fn looks_like_password(text: &str) -> bool {
    let len = text.chars().count();
    if !(8..=64).contains(&len) || text.contains(char::is_whitespace) {
        return false;
    }
    if text.contains('@') || text.contains('\\') {
        return false;
    }
    if text.starts_with("http") {
        return false;
    }
    let has_lower = text.chars().any(|c| c.is_ascii_lowercase());
    let has_upper = text.chars().any(|c| c.is_ascii_uppercase());
    let has_digit = text.chars().any(|c| c.is_ascii_digit());
    let has_other = text.chars().any(|c| !c.is_ascii_alphanumeric());
    let classes = [has_lower, has_upper, has_digit, has_other]
        .into_iter()
        .filter(|v| *v)
        .count();
    if classes < 3 {
        return false;
    }
    let mut chars: Vec<char> = text.chars().collect();
    chars.sort_unstable();
    chars.dedup();
    chars.len() * 2 >= len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luhn_and_ids() {
        assert!(luhn_ok("4111111111111111"));
        assert!(!luhn_ok("4111111111111112"));
        assert_eq!(detect_secret("4111111111111111"), SecretKind::CreditCard);
        assert_eq!(
            detect_secret("eyJhbGciOiJub25lIn0.eyJzdWIiOiIxIn0.sig"),
            SecretKind::Token
        );
        assert_eq!(
            detect_secret("sk-abcdefghijklmnopqrstuvwxyz"),
            SecretKind::Token
        );
        assert!(inn_ok("7707083893"));
        assert_eq!(detect_secret("7707083893"), SecretKind::Inn);
    }

    #[test]
    fn a_passport_is_looked_for_only_when_asked() {
        let asked = Options { passport: true };
        for number in ["4510 123456", "45 10 123456", "4510123456"] {
            assert_eq!(detect_secret(number), SecretKind::None, "{number}");
            assert_eq!(
                detect_secret_with(number, asked),
                SecretKind::Passport,
                "{number}"
            );
        }
        // A number that is a valid taxpayer number stays one.
        assert_eq!(detect_secret_with("7707083893", asked), SecretKind::Inn);
        assert_eq!(detect_secret_with("4510 12345", asked), SecretKind::None);
        assert_eq!(detect_secret_with("4510-123456", asked), SecretKind::None);
    }

    #[test]
    fn password_guess() {
        assert_eq!(detect_secret("Abcd1234!"), SecretKind::Password);
        assert_eq!(detect_secret("password"), SecretKind::None);
        assert_eq!(detect_secret("hello world"), SecretKind::None);
    }
}
