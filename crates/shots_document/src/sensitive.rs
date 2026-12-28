//! Finds private information in recognized text.
//!
//! The rules prefer a few wrong results over a missed secret. The user sees
//! every redaction and can remove it.

use std::ops::Range;

/// The words before a secret, in lower case.
const LABELS: [&str; 9] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "api key",
    "apikey",
    "api_key",
    "access key",
];

/// The start of the keys of well-known services.
const KEY_PREFIXES: [&str; 20] = [
    "AKIA",
    "ASIA",
    "AIza",
    "eyJ",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "hf_",
    "npm_",
    "pypi-",
    "pk_live_",
    "rk_live_",
    "sk_live_",
    "sk-",
    "SG.",
    "xox",
];
/// A key of a well-known service has at least this number of characters.
const MIN_KNOWN_KEY_LENGTH: usize = 16;
/// A random text is a secret from this number of characters.
const MIN_RANDOM_LENGTH: usize = 24;

/// The number of digits of a payment card.
const CARD_DIGITS: std::ops::RangeInclusive<usize> = 13..=19;
/// The number of digits of a telephone number.
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 10..=15;

/// The type of private information.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensitiveKind {
    /// An email address.
    Email,
    /// An IPv4 address.
    IpAddress,
    /// The number of a payment card.
    CardNumber,
    /// A telephone number.
    PhoneNumber,
    /// A password, a key, or a token.
    Secret,
}

/// Returns the private parts of a line of text as ranges of bytes. The ranges
/// ascend and do not overlap.
pub fn find_sensitive(text: &str) -> Vec<(Range<usize>, SensitiveKind)> {
    let mut found = Vec::new();
    for word in words(text) {
        let content = &text[word.clone()];
        let kind = if is_email(content) {
            SensitiveKind::Email
        } else if is_ip_address(content) {
            SensitiveKind::IpAddress
        } else if is_key(content) {
            SensitiveKind::Secret
        } else {
            continue;
        };
        found.push((word, kind));
    }
    found.extend(labeled_secret(text).map(|range| (range, SensitiveKind::Secret)));
    found.extend(digit_groups(text));

    found.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    let mut end = 0;
    found.retain(|(range, _)| {
        let is_new = range.start >= end;
        if is_new {
            end = range.end;
        }
        is_new
    });
    found
}

/// Returns the parts between spaces, quotation marks, and brackets.
fn words(text: &str) -> impl Iterator<Item = Range<usize>> {
    const SEPARATORS: &[char] = &[
        '"', '\'', '`', '<', '>', '(', ')', '[', ']', '{', '}', ',', ';', '=', '|',
    ];
    text.split(|character: char| character.is_whitespace() || SEPARATORS.contains(&character))
        .map(|word| {
            // `word` is a part of `text`, so the difference is its position.
            let start = word.as_ptr().addr() - text.as_ptr().addr();
            // A sentence can end after the word.
            let word = word.trim_end_matches(['.', ':', '!', '?']);
            start..start + word.len()
        })
        .filter(|range| !range.is_empty())
}

fn is_email(word: &str) -> bool {
    let word = word.strip_prefix("mailto:").unwrap_or(word);
    let Some((name, domain)) = word.split_once('@') else {
        return false;
    };
    let is_name = !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || "._%+-".contains(character));
    let mut labels = domain.split('.');
    let is_label = |label: &str| {
        !label.is_empty()
            && label
                .chars()
                .all(|character| character.is_alphanumeric() || character == '-')
    };
    is_name
        && domain.contains('.')
        && labels.all(is_label)
        && domain
            .rsplit('.')
            .next()
            .is_some_and(|last| last.len() >= 2 && last.chars().all(char::is_alphabetic))
}

fn is_ip_address(word: &str) -> bool {
    // The address can have a port or the size of a network.
    let address = word.split([':', '/']).next().unwrap_or(word);
    address.parse::<std::net::Ipv4Addr>().is_ok()
}

fn is_key(word: &str) -> bool {
    let is_key_text = word
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"_-+/.~".contains(&byte));
    if !is_key_text {
        return false;
    }
    let is_known = KEY_PREFIXES.iter().any(|prefix| word.starts_with(prefix));
    if is_known && word.len() >= MIN_KNOWN_KEY_LENGTH {
        return true;
    }
    // Paths, versions, and names with dots are not random.
    let has = |test: fn(&u8) -> bool| word.as_bytes().iter().any(test);
    word.len() >= MIN_RANDOM_LENGTH
        && !word.contains(['/', '.'])
        && has(u8::is_ascii_uppercase)
        && has(u8::is_ascii_lowercase)
        && word.bytes().filter(u8::is_ascii_digit).count() >= 3
}

/// Returns the value after a label such as `password:`.
fn labeled_secret(text: &str) -> Option<Range<usize>> {
    // The conversion must not change the positions of the bytes.
    let lower = text.to_ascii_lowercase();
    let label_end = LABELS
        .iter()
        .filter_map(|label| Some(lower.find(label)? + label.len()))
        .min()?;
    let rest = &text[label_end..];
    let (separator, _) = rest
        .char_indices()
        .find(|(_, character)| matches!(character, ':' | '=' | '：'))?;
    // Other words between the label and the separator make a sentence.
    if rest[..separator]
        .chars()
        .filter(|c| c.is_whitespace())
        .count()
        > 1
    {
        return None;
    }
    let value = rest[separator..].trim_start_matches([':', '=', '：', ' ', '"', '\'']);
    let start = text.len() - value.len();
    let length = value
        .find(|character: char| character.is_whitespace() || character == '"')
        .unwrap_or(value.len());
    (length > 0).then_some(start..start + length)
}

/// Returns the numbers of payment cards and telephones.
fn digit_groups(text: &str) -> Vec<(Range<usize>, SensitiveKind)> {
    let mut found = Vec::new();
    let is_part = |character: char| character.is_ascii_digit() || "+-() ".contains(character);
    let mut rest = 0;
    while let Some(offset) = text[rest..].find(is_part) {
        let start = rest + offset;
        let length = text[start..]
            .find(|character| !is_part(character))
            .unwrap_or(text.len() - start);
        rest = start + length;
        // A number inside a word is an identifier.
        let is_inside_word = text[..start].ends_with(|c: char| c.is_alphanumeric() || c == '_')
            || text[rest..].starts_with(|c: char| c.is_alphanumeric() || c == '_');
        let group = &text[start..rest];
        let trimmed = group.trim_matches([' ', '-', ')']).trim_end_matches('(');
        if is_inside_word && trimmed.len() == group.len() {
            continue;
        }
        let trimmed_start = start + (group.len() - group.trim_start_matches([' ', '-', ')']).len());
        if let Some(kind) = classify_digits(trimmed) {
            found.push((trimmed_start..trimmed_start + trimmed.len(), kind));
        }
    }
    found
}

fn classify_digits(text: &str) -> Option<SensitiveKind> {
    let digits: Vec<u8> = text
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|digit| digit - b'0')
        .collect();
    if CARD_DIGITS.contains(&digits.len()) && !text.contains(['+', '(']) && has_valid_check(&digits)
    {
        return Some(SensitiveKind::CardNumber);
    }
    let is_international = text.starts_with('+');
    let has_groups = text.contains(['-', ' ', '(']);
    let is_national = text.starts_with(['0', '(']) && has_groups;
    (PHONE_DIGITS.contains(&digits.len()) && (is_international || is_national))
        .then_some(SensitiveKind::PhoneNumber)
}

/// Checks the last digit of a payment card with the Luhn algorithm.
fn has_valid_check(digits: &[u8]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, &digit)| {
            let digit = u32::from(digit);
            match (index % 2, digit) {
                (0, _) => digit,
                (_, 5..) => 2 * digit - 9,
                _ => 2 * digit,
            }
        })
        .sum();
    sum.is_multiple_of(10) && digits.iter().any(|&digit| digit != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(&str, SensitiveKind)> {
        find_sensitive(text)
            .into_iter()
            .map(|(range, kind)| (&text[range], kind))
            .collect()
    }

    #[test]
    fn finds_email_addresses() {
        assert_eq!(
            found("Contact: jane.doe+test@example.co.jp, or <x@example.com>."),
            [
                ("jane.doe+test@example.co.jp", SensitiveKind::Email),
                ("x@example.com", SensitiveKind::Email),
            ]
        );
        assert_eq!(
            found("宛先　山田@example.com　様"),
            [("山田@example.com", SensitiveKind::Email)]
        );
        for text in [
            "@mention",
            "a@b",
            "user@localhost",
            "price @ 5.00",
            "@types/node",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_ip_addresses() {
        assert_eq!(
            found("ssh 192.168.10.4 and 10.0.0.1:8080"),
            [
                ("192.168.10.4", SensitiveKind::IpAddress),
                ("10.0.0.1:8080", SensitiveKind::IpAddress),
            ]
        );
        for text in ["Version 1.2.3", "1.2.3.4.5", "999.1.1.1"] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_payment_cards_with_a_valid_check_digit() {
        assert_eq!(
            found("Card 4111 1111 1111 1111 exp"),
            [("4111 1111 1111 1111", SensitiveKind::CardNumber)]
        );
        assert_eq!(
            found("5500-0000-0000-0004"),
            [("5500-0000-0000-0004", SensitiveKind::CardNumber)]
        );
        assert_eq!(found("4111 1111 1111 1112"), []);
        assert_eq!(found("0000 0000 0000 0000"), []);
    }

    #[test]
    fn finds_telephone_numbers() {
        for number in ["03-1234-5678", "+81 90 1234 5678", "(020) 7946 0958"] {
            let text = format!("Call {number} now");
            assert_eq!(found(&text), [(number, SensitiveKind::PhoneNumber)]);
        }
        for text in [
            "2026-12-28 10:30:15",
            "1,234,567,890",
            "id_0123456789",
            "00:00:00",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_keys_of_known_services() {
        // The parts are separate, so secret scanners ignore this file.
        for (prefix, rest) in [
            ("AKIA", "IOSFODNN7EXAMPLE"),
            ("ghp_", "abcdefghijklmnopqrstuvwxyz0123456789"),
            ("sk-", "proj-abcdef0123456789"),
        ] {
            let key = format!("{prefix}{rest}");
            let text = format!("export KEY={key}");
            assert_eq!(found(&text), [(key.as_str(), SensitiveKind::Secret)]);
        }
    }

    #[test]
    fn finds_random_text() {
        let text = "id Zk3TqLw8RvXy2NbMc7HdPf5J end";
        assert_eq!(
            found(text),
            [("Zk3TqLw8RvXy2NbMc7HdPf5J", SensitiveKind::Secret)]
        );
        for text in [
            "d7b6d1742b731d2ae1530154d2366c7a93ffcdb5",
            "/Users/Shared/Projects2026/Report01.pdf",
            "SCScreenshotManagerConfiguration",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_the_value_after_a_label() {
        assert_eq!(
            found("Password: hunter2"),
            [("hunter2", SensitiveKind::Secret)]
        );
        assert_eq!(
            found("DB_PASSWORD=\"p@ss\" # local"),
            [("p@ss", SensitiveKind::Secret)]
        );
        assert_eq!(found("api key : abc"), [("abc", SensitiveKind::Secret)]);
        for text in [
            "Reset your password",
            "Password:",
            "The token is not in the list: a",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn the_results_do_not_overlap() {
        let text = "token: a@example.com 03-1234-5678";
        let ranges = find_sensitive(text);
        assert!(
            ranges
                .windows(2)
                .all(|pair| pair[0].0.end <= pair[1].0.start)
        );
        assert_eq!(ranges.len(), 2);
    }

    #[test]
    fn accepts_any_text() {
        for text in [
            "",
            " ",
            "日本語 ： テスト",
            "パスワード：",
            "İ password: x",
            "((((",
            "+-+-",
        ] {
            let _ = find_sensitive(text);
        }
    }
}
