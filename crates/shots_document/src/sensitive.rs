//! Finds private information in recognized text.
//!
//! The rules prefer a few wrong results over a missed secret. The user sees
//! every redaction and can remove it.

use std::ops::Range;

use crate::{iban::find_ibans, private_words::PrivateWords};

/// The words before a secret, in lower case. A space also stands for a hyphen
/// and for an underscore.
const LABELS: [&str; 15] = [
    "password",
    "passwd",
    "passphrase",
    "passcode",
    "pwd",
    "パスワード",
    "暗証番号",
    "パスコード",
    "シークレット",
    "secret",
    "token",
    "api key",
    "apikey",
    "access key",
    "accesskey",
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
/// The number of digits of a telephone number with the code of the country.
const INTERNATIONAL_DIGITS: std::ops::RangeInclusive<usize> = 10..=15;
/// The number of digits of a telephone number without the code of the country.
const NATIONAL_DIGITS: std::ops::RangeInclusive<usize> = 10..=11;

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
    /// An international bank account number.
    BankAccount,
    /// The hardware address of a network device.
    MacAddress,
    /// The user name and the password in a URL.
    UrlCredentials,
    /// A JSON Web Token.
    JsonWebToken,
    /// A word from the list of the user.
    PrivateWord,
}

/// Returns the private parts of a line of text as ranges of bytes. The ranges
/// ascend and do not overlap.
///
/// The search does not distinguish full-width letters, digits, and symbols from
/// ASCII characters.
pub fn find_sensitive(
    text: &str,
    private_words: &PrivateWords,
) -> Vec<(Range<usize>, SensitiveKind)> {
    let (text, positions) = with_ascii_width(text);
    find_in_line(&text, private_words)
        .into_iter()
        .map(|(range, kind)| (positions[range.start]..positions[range.end], kind))
        .collect()
}

/// Replaces each full-width character with its ASCII character. The second
/// value contains the position in `text` for each byte of the result and for its
/// end.
fn with_ascii_width(text: &str) -> (String, Vec<usize>) {
    const FULL_WIDTH_SPACE: char = '\u{3000}';
    /// The full-width characters have the order of the ASCII characters.
    const DISTANCE: u32 = '！' as u32 - '!' as u32;
    let mut result = String::with_capacity(text.len());
    let mut positions = Vec::with_capacity(text.len() + 1);
    for (position, character) in text.char_indices() {
        let character = match character {
            FULL_WIDTH_SPACE => ' ',
            '！'..='～' => char::from_u32(u32::from(character) - DISTANCE).unwrap_or(character),
            _ => character,
        };
        result.push(character);
        positions.resize(result.len(), position);
    }
    positions.push(text.len());
    (result, positions)
}

fn find_in_line(text: &str, private_words: &PrivateWords) -> Vec<(Range<usize>, SensitiveKind)> {
    let credentials = url_credentials(text);
    // The end of a password and the host look like an email address.
    let is_after_password = |word: &Range<usize>| {
        credentials
            .iter()
            .any(|range| word.contains(&range.end) && word.start < range.end)
    };
    // For equal ranges, the first type remains.
    let mut found: Vec<(Range<usize>, SensitiveKind)> = [
        (find_ibans(text), SensitiveKind::BankAccount),
        (mac_addresses(text), SensitiveKind::MacAddress),
        (credentials.clone(), SensitiveKind::UrlCredentials),
        (json_web_tokens(text), SensitiveKind::JsonWebToken),
        (private_words.find(text), SensitiveKind::PrivateWord),
    ]
    .into_iter()
    .flat_map(|(ranges, kind)| ranges.into_iter().map(move |range| (range, kind)))
    .collect();
    for word in words(text) {
        let content = &text[word.clone()];
        let kind = if is_email(content)
            && !is_public_repository_host(content)
            && !is_after_password(&word)
        {
            SensitiveKind::Email
        } else if content.parse::<std::net::Ipv4Addr>().is_ok() {
            SensitiveKind::IpAddress
        } else if is_key(content) {
            SensitiveKind::Secret
        } else {
            continue;
        };
        found.push((word, kind));
    }
    let secrets = labeled_secrets(text).into_iter();
    found.extend(secrets.map(|range| (range, SensitiveKind::Secret)));
    found.extend(numbers(text));

    found.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    // Overlapping ranges become one. Otherwise, the end of the second one would
    // stay visible.
    let mut merged: Vec<(Range<usize>, SensitiveKind)> = Vec::with_capacity(found.len());
    for (range, kind) in found {
        match merged.last_mut() {
            Some((last, _)) if range.start < last.end => last.end = last.end.max(range.end),
            _ => merged.push((range, kind)),
        }
    }
    merged
}

/// Returns the parts between spaces, punctuation marks, and the separators of a
/// URL.
fn words(text: &str) -> impl Iterator<Item = Range<usize>> {
    const SEPARATORS: &[char] = &[
        '"', '\'', '`', '<', '>', '(', ')', '[', ']', '{', '}', ',', ';', ':', '=', '|', '/', '&',
        '?', '#', '、', '。', '：', '；', '，', '「', '」', '『', '』', '（', '）', '【', '】',
    ];
    text.split(|character: char| character.is_whitespace() || SEPARATORS.contains(&character))
        .map(|word| {
            // `word` is a part of `text`, so the difference is its position.
            let start = word.as_ptr().addr() - text.as_ptr().addr();
            // A sentence can end after the word.
            let word = word.trim_end_matches(['.', '!']);
            start..start + word.len()
        })
        .filter(|range| !range.is_empty())
}

fn is_email(word: &str) -> bool {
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

/// Returns whether `word` is the start of a repository address of a public
/// service, for example `git@github.com`. The name of another host can be a
/// secret.
fn is_public_repository_host(word: &str) -> bool {
    const USER: &str = "git";
    const HOSTS: [&str; 3] = ["github.com", "gitlab.com", "bitbucket.org"];
    word.split_once('@').is_some_and(|(user, host)| {
        user.eq_ignore_ascii_case(USER)
            && HOSTS.iter().any(|known| host.eq_ignore_ascii_case(known))
    })
}

fn is_key(word: &str) -> bool {
    let is_key_text = word
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"_-+.~".contains(&byte));
    if !is_key_text {
        return false;
    }
    let is_known = KEY_PREFIXES.iter().any(|prefix| word.starts_with(prefix));
    if is_known && word.len() >= MIN_KNOWN_KEY_LENGTH {
        return true;
    }
    // Versions and names with dots are not random.
    let has = |test: fn(&u8) -> bool| word.as_bytes().iter().any(test);
    word.len() >= MIN_RANDOM_LENGTH
        && !word.contains('.')
        && has(u8::is_ascii_uppercase)
        && has(u8::is_ascii_lowercase)
        && word.bytes().filter(u8::is_ascii_digit).count() >= 3
}

/// Returns the user names and the passwords in URLs, for example `jane:pass` in
/// `https://jane:pass@example.com`.
fn url_credentials(text: &str) -> Vec<Range<usize>> {
    const SCHEME_END: &str = "://";
    const URL_ENDS: &[char] = &['"', '\'', '`', '<', '>', '、', '。', '」'];
    const HOST_ENDS: [char; 3] = ['/', '?', '#'];
    text.match_indices(SCHEME_END)
        .filter_map(|(index, _)| {
            let start = index + SCHEME_END.len();
            let url = text[start..]
                .split(|character: char| character.is_whitespace() || URL_ENDS.contains(&character))
                .next()?;
            let host = url.split(HOST_ENDS).next()?;
            let (_, password) = host.split_once(':')?;
            // Without `@`, a number is a port. Other characters belong to a
            // password with a character such as `/`.
            let is_port = password.bytes().all(|byte| byte.is_ascii_digit());
            let length = match host.rfind('@') {
                Some(length) => length,
                None if is_port || host.starts_with('[') => return None,
                None => url.rfind('@')?,
            };
            let has_password = length > host.find(':')? + 1;
            has_password.then_some(start..start + length)
        })
        .collect()
}

/// Returns the hardware addresses, for example `00:1A:2B:3C:4D:5E`,
/// `0:1a:2b:3c:4d:5e`, `00-1A-2B-3C-4D-5E`, and `001A.2B3C.4D5E`.
fn mac_addresses(text: &str) -> Vec<Range<usize>> {
    /// The separator, the lengths of a group, and the number of groups. A time
    /// has fewer groups.
    const FORMS: [(&str, std::ops::RangeInclusive<usize>, usize); 3] =
        [(":", 1..=2, 6), ("-", 1..=2, 6), (".", 4..=4, 3)];
    let is_word = |character: char| character.is_ascii_alphanumeric() || character == '_';
    let groups: Vec<Range<usize>> = text
        .split(|character| !is_word(character))
        .filter(|group| !group.is_empty())
        .map(|group| {
            // `group` is a part of `text`, so the difference is its position.
            let start = group.as_ptr().addr() - text.as_ptr().addr();
            start..start + group.len()
        })
        .collect();
    let mut found = Vec::new();
    for (separator, lengths, count) in FORMS {
        let is_group = |group: &Range<usize>| {
            lengths.contains(&group.len())
                && text[group.clone()].bytes().all(|b| b.is_ascii_hexdigit())
        };
        let runs = groups
            .chunk_by(|a, b| is_group(a) && is_group(b) && text[a.end..b.start] == *separator);
        // A longer run is a fingerprint.
        for run in runs.filter(|run| run.len() == count) {
            let range = run[0].start..run[count - 1].end;
            // A date with a time can have the same form without a letter.
            let has_letter = text[range.clone()].contains(|c: char| c.is_ascii_alphabetic());
            if has_letter || separator == ":" {
                found.push(range);
            }
        }
    }
    found
}

/// Returns the JSON Web Tokens. The recognition can add a space next to a
/// period, so the parts of a token are not always one word.
fn json_web_tokens(text: &str) -> Vec<Range<usize>> {
    /// The start of a JSON object in the Base64 encoding.
    const OBJECT: &str = "eyJ";
    let is_part = |character: char| character.is_ascii_alphanumeric() || "_-".contains(character);
    let part_end = |start: usize| {
        let length = text[start..].find(|c| !is_part(c));
        let end = length.map_or(text.len(), |length| start + length);
        (end - start >= MIN_KNOWN_KEY_LENGTH).then_some(end)
    };
    let next_part = |end: usize| {
        let rest = &text[end..];
        let rest = rest.strip_prefix(' ').unwrap_or(rest).strip_prefix('.')?;
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        Some(text.len() - rest.len())
    };
    let mut found: Vec<Range<usize>> = Vec::new();
    for (start, _) in text.match_indices(OBJECT) {
        let is_inside_word = text[..start].ends_with(is_part);
        let is_inside_token = found.last().is_some_and(|last| start < last.end);
        if is_inside_word || is_inside_token {
            continue;
        }
        let payload_end = part_end(start)
            .and_then(next_part)
            .filter(|&payload| text[payload..].starts_with(OBJECT))
            .and_then(part_end);
        if let Some(payload_end) = payload_end {
            // A token without a signature is also valid.
            let signature_end = next_part(payload_end).and_then(part_end);
            found.push(start..signature_end.unwrap_or(payload_end));
        }
    }
    found
}

/// Returns the values after labels such as `password:`.
fn labeled_secrets(text: &str) -> Vec<Range<usize>> {
    // The conversion must not change the positions of the bytes.
    let lower = text.to_ascii_lowercase().replace(['-', '_'], " ");
    let mut found = Vec::new();
    let mut position = 0;
    while let Some(label_end) = LABELS
        .iter()
        .filter_map(|label| Some(position + lower[position..].find(label)? + label.len()))
        .min()
    {
        position = label_end;
        if let Some(value) = value_after(text, label_end) {
            position = value.end;
            found.push(value);
        }
    }
    found
}

/// Returns the value after a label that ends at `label_end`.
fn value_after(text: &str, label_end: usize) -> Option<Range<usize>> {
    const SEPARATORS: [char; 3] = [':', '=', '：'];
    let rest = &text[label_end..];
    let separator = rest.find(SEPARATORS)?;
    // Other words between the label and the separator make a sentence.
    let spaces = rest[..separator].chars().filter(|c| c.is_whitespace());
    if spaces.count() > 1 {
        return None;
    }
    let is_before_value = |character: char| {
        SEPARATORS.contains(&character)
            || character.is_whitespace()
            || matches!(character, '"' | '\'')
    };
    let value = rest[separator..].trim_start_matches(is_before_value);
    let start = text.len() - value.len();
    let length = value
        .find(|character: char| character.is_whitespace() || character == '"')
        .unwrap_or(value.len());
    (length > 0).then_some(start..start + length)
}

/// Returns the numbers of payment cards and telephones.
fn numbers(text: &str) -> Vec<(Range<usize>, SensitiveKind)> {
    let mut found = Vec::new();
    for groups in digit_runs(text) {
        let mut first = 0;
        while first < groups.len() {
            let candidate = (first..groups.len()).rev().find_map(|last| {
                let kind = classify(text, &groups[first..=last])?;
                Some((last, kind))
            });
            let Some((last, kind)) = candidate else {
                first += 1;
                continue;
            };
            let start = groups[first].start - prefix(text, &groups[first]).len();
            found.push((start..groups[last].end, kind));
            first = last + 1;
        }
    }
    found
}

/// Returns the groups of digits. A run contains the groups between which there
/// are only the separators of a number.
fn digit_runs(text: &str) -> Vec<Vec<Range<usize>>> {
    /// For example, the separator in `(020) 7946` has two characters.
    const MAX_SEPARATOR: usize = 2;
    let mut runs: Vec<Vec<Range<usize>>> = Vec::new();
    let mut position = 0;
    while let Some(offset) = text[position..].find(|c: char| c.is_ascii_digit()) {
        let start = position + offset;
        let end = text[start..]
            .find(|c: char| !c.is_ascii_digit())
            .map_or(text.len(), |length| start + length);
        let separator = &text[position..start];
        let continues = separator.len() <= MAX_SEPARATOR
            && separator
                .chars()
                .all(|character| "-() ".contains(character));
        match runs.last_mut() {
            Some(run) if continues => run.push(start..end),
            _ => runs.push(std::iter::once(start..end).collect()),
        }
        position = end;
    }
    runs
}

/// Returns the character before a number that is a part of it.
fn prefix<'a>(text: &'a str, group: &Range<usize>) -> &'a str {
    let before = &text[..group.start];
    if before.ends_with(['+', '(']) {
        &before[before.len() - 1..]
    } else {
        ""
    }
}

/// Returns the type of a number that consists of `groups`.
fn classify(text: &str, groups: &[Range<usize>]) -> Option<SensitiveKind> {
    let (first, last) = (groups.first()?, groups.last()?);
    let lengths: Vec<usize> = groups.iter().map(ExactSizeIterator::len).collect();
    let count: usize = lengths.iter().sum();
    let number = &text[first.start..last.end];
    let prefix = prefix(text, first);

    // A number inside a word is an identifier, unless it has the separators of a
    // number. A label can precede the number without a space.
    let is_letter = |character: char| character.is_ascii_alphanumeric() || character == '_';
    let start = first.start - prefix.len();
    let is_inside_word =
        text[..start].ends_with(is_letter) || text[last.end..].starts_with(is_letter);
    if is_inside_word && groups.len() < 3 {
        return None;
    }

    let is_card = prefix.is_empty()
        && CARD_DIGITS.contains(&count)
        && (is_card_layout(&lengths) || is_whole_run(text, first, last))
        && has_valid_check(number);
    if is_card {
        return Some(SensitiveKind::CardNumber);
    }
    let is_phone = match prefix {
        "+" => INTERNATIONAL_DIGITS.contains(&count),
        "(" => NATIONAL_DIGITS.contains(&count),
        _ if groups.len() == 1 => is_mobile_number(number),
        _ if number.starts_with('0') => NATIONAL_DIGITS.contains(&count),
        // The layout of North America. Other numbers with spaces are common.
        _ => !number.contains(' ') && matches!(lengths.as_slice(), [3, 3, 4] | [1, 3, 3, 4]),
    };
    is_phone.then_some(SensitiveKind::PhoneNumber)
}

/// Returns whether payment cards show their number in groups with these lengths.
fn is_card_layout(lengths: &[usize]) -> bool {
    matches!(
        lengths,
        [_] | [4, 4, 4, 1..=4] | [4, 4, 4, 4, 1..=3] | [4, 6, 4 | 5]
    )
}

/// Returns whether no other digits are next to the number. The recognition can
/// miss the spaces between the groups.
fn is_whole_run(text: &str, first: &Range<usize>, last: &Range<usize>) -> bool {
    let is_separator = |character: char| "-() ".contains(character);
    let is_digit = |character: char| character.is_ascii_digit();
    !text[..first.start]
        .trim_end_matches(is_separator)
        .ends_with(is_digit)
        && !text[last.end..]
            .trim_start_matches(is_separator)
            .starts_with(is_digit)
}

/// Returns whether a number without separators is a mobile number in Japan.
/// Other numbers without separators look like identifiers.
fn is_mobile_number(number: &str) -> bool {
    const LENGTH: usize = 11;
    const PREFIXES: [&str; 4] = ["050", "070", "080", "090"];
    number.len() == LENGTH && PREFIXES.iter().any(|prefix| number.starts_with(prefix))
}

/// Checks the last digit of a payment card with the Luhn algorithm.
fn has_valid_check(number: &str) -> bool {
    let digits = number.bytes().filter(u8::is_ascii_digit);
    let digits: Vec<u32> = digits.map(|digit| u32::from(digit - b'0')).collect();
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, &digit)| match (index % 2, digit) {
            (0, _) => digit,
            (_, 5..) => 2 * digit - 9,
            _ => 2 * digit,
        })
        .sum();
    sum.is_multiple_of(10) && digits.iter().any(|&digit| digit != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_parts_become_one() {
        let found = find_sensitive("token: #4111 1111 1111 1111", &PrivateWords::default());
        assert_eq!(found, [(7..27, SensitiveKind::Secret)]);
    }

    fn found(text: &str) -> Vec<(&str, SensitiveKind)> {
        find_sensitive(text, &PrivateWords::default())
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
            "Email:jane@example.com",
            "連絡先：jane@example.com",
            "jane@example.com、",
            "jane@example.com。",
            "mailto:jane@example.com?subject=a",
            "https://example.com/?email=jane@example.com&x=1",
        ] {
            assert_eq!(
                found(text),
                [("jane@example.com", SensitiveKind::Email)],
                "{text}"
            );
        }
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
    fn the_address_of_a_public_repository_is_not_private() {
        for text in [
            "git@github.com:owner/repository.git",
            "git clone git@gitlab.com:group/project.git",
            "ssh://git@bitbucket.org/owner/repository",
            "origin GIT@GitHub.com:owner/repository (fetch)",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
        // The name of another host can be a secret.
        for address in [
            "git@git.corp.example",
            "git@github.com.example",
            "git@sub.github.com",
            "jane@github.com",
            "digit@github.com",
        ] {
            let text = format!("{address}:owner/repository.git");
            assert_eq!(found(&text), [(address, SensitiveKind::Email)], "{text}");
        }
    }

    #[test]
    fn finds_ip_addresses() {
        assert_eq!(
            found("ssh 192.168.10.4 and 10.0.0.1:8080"),
            [
                ("192.168.10.4", SensitiveKind::IpAddress),
                ("10.0.0.1", SensitiveKind::IpAddress),
            ]
        );
        for text in ["IP:192.168.10.4", "http://192.168.10.4/", "192.168.10.4、"] {
            assert_eq!(found(text), [("192.168.10.4", SensitiveKind::IpAddress)]);
        }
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
        for text in [
            "4111 1111 1111 1111 12/28",
            "4111 1111 1111 1111 123",
            "1 4111 1111 1111 1111",
            "カード番号4111 1111 1111 1111",
        ] {
            assert_eq!(
                found(text),
                [("4111 1111 1111 1111", SensitiveKind::CardNumber)],
                "{text}"
            );
        }
        // The recognition missed two spaces.
        assert_eq!(
            found("411111111111 1111"),
            [("411111111111 1111", SensitiveKind::CardNumber)]
        );
        assert_eq!(found("4111 1111 1111 1112"), []);
        assert_eq!(found("0000 0000 0000 0000"), []);
    }

    #[test]
    fn finds_telephone_numbers() {
        for number in [
            "03-1234-5678",
            "+81 90 1234 5678",
            "(020) 7946 0958",
            "(415) 555-2671",
            "415-555-2671",
            "1-415-555-2671",
            "09012345678",
        ] {
            let text = format!("Call {number} now");
            assert_eq!(found(&text), [(number, SensitiveKind::PhoneNumber)]);
        }
        let kind = SensitiveKind::PhoneNumber;
        assert_eq!(
            found("03-1234-5678 03-8765-4321"),
            [("03-1234-5678", kind), ("03-8765-4321", kind)]
        );
        for text in ["電話03-1234-5678", "TEL03-1234-5678"] {
            assert_eq!(found(text), [("03-1234-5678", kind)], "{text}");
        }
        for text in [
            "2026-12-28 10:30:15",
            "150 200 1000",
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
            for text in [
                format!("export KEY={key}"),
                format!("key:{key}"),
                format!("https://example.com/?key={key}&x=1"),
            ] {
                assert_eq!(found(&text), [(key.as_str(), SensitiveKind::Secret)]);
            }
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
        for label in [
            "api key",
            "X-API-Key",
            "API_KEY",
            "aws_access_key_id",
            "accessKey",
        ] {
            let text = format!("{label} : abc");
            assert_eq!(found(&text), [("abc", SensitiveKind::Secret)], "{label}");
        }
        for text in [
            "The password is new. Password: hunter2",
            "Token settings password: hunter2",
            "パスワード：hunter2",
            "pwd=hunter2",
        ] {
            assert_eq!(found(text), [("hunter2", SensitiveKind::Secret)], "{text}");
        }
        assert_eq!(
            found("password: b token: c"),
            [("b", SensitiveKind::Secret), ("c", SensitiveKind::Secret)]
        );
        for text in [
            "Reset your password",
            "Password:",
            "The token is not in the list: a",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_bank_accounts() {
        let kind = SensitiveKind::BankAccount;
        for iban in ["DE89 3704 0044 0532 0130 00", "GB29NWBK60161331926819"] {
            // The digits alone can look like a card or a telephone number.
            let text = format!("IBAN: {iban} (Jane)");
            assert_eq!(found(&text), [(iban, kind)]);
        }
    }

    #[test]
    fn finds_hardware_addresses() {
        let kind = SensitiveKind::MacAddress;
        for address in [
            "00:1A:2B:3C:4D:5E",
            "00-1a-2b-3c-4d-5e",
            "001A.2B3C.4D5E",
            "00:11:22:33:44:55",
            // The command `arp` omits the first zero of each group.
            "0:1c:42:0:0:8",
            "0-1c-42-0-0-8",
        ] {
            for text in [
                format!("ether {address} media"),
                format!("MAC:{address}"),
                format!("アドレス{address}、"),
            ] {
                assert_eq!(found(&text), [(address, kind)], "{text}");
            }
        }
        for text in [
            "10:30:15",
            "26-12-28-10-30-ab-cd",
            "MD5 16:27:ac:a5:76:28:2d:36:63:1b:56:4d:eb:df:a6:48",
            "fe80:0000:1c2d:3e4f",
            "2026.1228.1030",
            "1A:2B:3C:4D:5E",
            "1:02:03:04",
            "26-1-2-10-30-0",
            "fe80:0:0:0:1c:42:0:8",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_credentials_in_urls() {
        let kind = SensitiveKind::UrlCredentials;
        for (text, expected) in [
            ("https://jane:s3cret@example.com/a", "jane:s3cret"),
            ("DB=postgres://app:p@ss@db.example.com:5432/x", "app:p@ss"),
            ("redis://:hunter2@localhost:6379/0", ":hunter2"),
            ("mysql://app:a/b#c@localhost", "app:a/b#c"),
            ("「ftp://jane:pass@example.com」", "jane:pass"),
        ] {
            assert_eq!(found(text), [(expected, kind)], "{text}");
        }
        for text in [
            "https://example.com:8080/@scope/package",
            "http://localhost:3000/a:b@c",
            "http://[::1]:3000/@vite/client",
            "ssh://git@localhost/repository",
            "https://jane:@localhost",
            "https://example.com/?time=10:30",
            "://",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_json_web_tokens() {
        let kind = SensitiveKind::JsonWebToken;
        // The parts are separate, so secret scanners ignore this file.
        let header = format!("eyJ{}", "hbGciOiJIUzI1NiJ9");
        let payload = format!("eyJ{}", "zdWIiOiIxMjM0NTY3ODkwIn0");
        let signature = "dozjgNryP4J3jVmNHl0w5N_XgL0n3I9P";
        for token in [
            format!("{header}.{payload}.{signature}"),
            // The recognition added spaces.
            format!("{header}. {payload} .{signature}"),
            format!("{header}.{payload}"),
        ] {
            let text = format!("Authorization: Bearer {token} HTTP");
            assert_eq!(found(&text), [(token.as_str(), kind)]);
        }
        for text in ["eyJ", "eyJhbG.eyJzdWI", "Say heyJude to eyJ."] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_text_with_full_width_characters() {
        for (text, expected, kind) in [
            (
                "口座：ＤＥ８９　３７０４　００４４　０５３２　０１３０　００",
                "ＤＥ８９　３７０４　００４４　０５３２　０１３０　００",
                SensitiveKind::BankAccount,
            ),
            (
                "連絡先：ｊａｎｅ＠ｅｘａｍｐｌｅ．ｃｏｍ、東京",
                "ｊａｎｅ＠ｅｘａｍｐｌｅ．ｃｏｍ",
                SensitiveKind::Email,
            ),
            (
                "電話０３－１２３４－５６７８まで",
                "０３－１２３４－５６７８",
                SensitiveKind::PhoneNumber,
            ),
            (
                "カード 4111　1111 １１１１ １１１１。",
                "4111　1111 １１１１ １１１１",
                SensitiveKind::CardNumber,
            ),
            (
                "ＩＰ：１９２．１６８．１０．４",
                "１９２．１６８．１０．４",
                SensitiveKind::IpAddress,
            ),
            (
                "ＰＡＳＳＷＯＲＤ＝ｈｕｎｔｅｒ２",
                "ｈｕｎｔｅｒ２",
                SensitiveKind::Secret,
            ),
        ] {
            assert_eq!(found(text), [(expected, kind)], "{text}");
        }
        for text in [
            "売上は１，２３４，５６７円（前年比　１２．５％）です。",
            "２０２６－１２－２８　１０：３０：１５",
            "東京都千代田区１－２－３　第２ビル　１０階",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn finds_the_words_of_the_user() {
        let words = PrivateWords::from_lines("Falcon\n株式会社アクメ");
        let text = "ＦＡＬＣＯＮ for 株式会社ｱｸﾒ, jane@falcon.example.com";
        let found: Vec<(&str, SensitiveKind)> = find_sensitive(text, &words)
            .into_iter()
            .map(|(range, kind)| (&text[range], kind))
            .collect();
        assert_eq!(
            found,
            [
                ("ＦＡＬＣＯＮ", SensitiveKind::PrivateWord),
                ("株式会社ｱｸﾒ", SensitiveKind::PrivateWord),
                ("jane@falcon.example.com", SensitiveKind::Email),
            ]
        );
    }

    #[test]
    fn ordinary_text_is_not_private() {
        for text in [
            "The meeting on 2026-12-28 at 10:30:15 has 12 participants.",
            "Order DE12 3456 ships from GB in 3 to 5 days.",
            "Build 26.12.28-1 of 001A.2B is ready: https://example.com/a/b?c=1#d",
            "commit d7b6d1742b731d2ae1530154d2366c7a93ffcdb5",
            "id: 550e8400-e29b-41d4-a716-446655440000",
            "at main (http://localhost:8080/app.js:120:15)",
            "Colors: #1A2B3C, #4D5E6F and rgb(12, 34, 56)",
            "Serial NO12-AB34-CD56, model AT-20-X",
            "ISBN 978-3-16-148410-0",
            "東京都千代田区1-2-3 第2ビル 10階",
            "売上は1,234,567円（前年比 12.5%）です。",
            "SHA256:Zk3 aa:bb:cc:dd",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn the_results_do_not_overlap() {
        let text = "token: a@example.com 03-1234-5678";
        let ranges = find_sensitive(text, &PrivateWords::default());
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
            let _ = find_sensitive(text, &PrivateWords::from_lines("a\nテ"));
        }
    }
}
