//! Finds international bank account numbers in a line of text.

use std::ops::Range;

/// The number of characters for each country in the IBAN registry of SWIFT.
///
/// The length finds the end of a number between other words. It also rejects
/// most identifiers with the same form.
const LENGTHS: &[(&str, usize)] = &[
    ("AD", 24),
    ("AE", 23),
    ("AL", 28),
    ("AT", 20),
    ("AZ", 28),
    ("BA", 20),
    ("BE", 16),
    ("BG", 22),
    ("BH", 22),
    ("BI", 27),
    ("BR", 29),
    ("BY", 28),
    ("CH", 21),
    ("CR", 22),
    ("CY", 28),
    ("CZ", 24),
    ("DE", 22),
    ("DJ", 27),
    ("DK", 18),
    ("DO", 28),
    ("EE", 20),
    ("EG", 29),
    ("ES", 24),
    ("FI", 18),
    ("FK", 18),
    ("FO", 18),
    ("FR", 27),
    ("GB", 22),
    ("GE", 22),
    ("GI", 23),
    ("GL", 18),
    ("GR", 27),
    ("GT", 28),
    ("HN", 28),
    ("HR", 21),
    ("HU", 28),
    ("IE", 22),
    ("IL", 23),
    ("IQ", 23),
    ("IS", 26),
    ("IT", 27),
    ("JO", 30),
    ("KW", 30),
    ("KZ", 20),
    ("LB", 28),
    ("LC", 32),
    ("LI", 21),
    ("LT", 20),
    ("LU", 20),
    ("LV", 21),
    ("LY", 25),
    ("MC", 27),
    ("MD", 24),
    ("ME", 22),
    ("MK", 19),
    ("MN", 20),
    ("MR", 27),
    ("MT", 31),
    ("MU", 30),
    ("NI", 28),
    ("NL", 18),
    ("NO", 15),
    ("OM", 23),
    ("PK", 24),
    ("PL", 28),
    ("PS", 29),
    ("PT", 25),
    ("QA", 29),
    ("RO", 24),
    ("RS", 22),
    ("RU", 33),
    ("SA", 24),
    ("SC", 31),
    ("SD", 18),
    ("SE", 24),
    ("SI", 19),
    ("SK", 24),
    ("SM", 27),
    ("SO", 23),
    ("ST", 25),
    ("SV", 28),
    ("TL", 23),
    ("TN", 24),
    ("TR", 26),
    ("UA", 29),
    ("VA", 22),
    ("VG", 24),
    ("XK", 20),
    ("YE", 30),
];
/// The number of characters with the country and the check digits.
const HEADER_LENGTH: usize = 4;

/// Returns the numbers with valid check digits as ranges of bytes.
pub fn find_ibans(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut position = 0;
    while position < bytes.len() {
        let is_inside_word = position > 0 && bytes[position - 1].is_ascii_alphanumeric();
        match iban_end(bytes, position).filter(|_| !is_inside_word) {
            Some(end) => {
                found.push(position..end);
                position = end;
            }
            None => position += 1,
        }
    }
    found
}

/// Returns the end of the number that starts at `start`.
fn iban_end(bytes: &[u8], start: usize) -> Option<usize> {
    let country = bytes.get(start..start + 2)?.to_ascii_uppercase();
    let &(_, length) = LENGTHS
        .iter()
        .find(|(known, _)| known.as_bytes() == country)?;
    let mut characters = Vec::with_capacity(length);
    let mut position = start;
    while characters.len() < length {
        let is_separator = |byte: u8| matches!(byte, b' ' | b'-');
        // The recognition can miss or add the space between two groups.
        if characters.len() >= HEADER_LENGTH && is_separator(*bytes.get(position)?) {
            position += 1;
        }
        let byte = *bytes.get(position)?;
        if !byte.is_ascii_alphanumeric() {
            return None;
        }
        characters.push(byte);
        position += 1;
    }
    let is_complete = !bytes
        .get(position)
        .is_some_and(|byte| byte.is_ascii_alphanumeric());
    (is_complete && has_valid_check(&characters)).then_some(position)
}

/// Checks the two digits after the country with the algorithm of ISO 7064.
fn has_valid_check(characters: &[u8]) -> bool {
    const RADIX: u32 = 36;
    const MODULUS: u32 = 97;
    let (header, account) = characters.split_at(HEADER_LENGTH);
    if !header[2..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let remainder = account
        .iter()
        .chain(header)
        .filter_map(|&byte| char::from(byte).to_digit(RADIX))
        .fold(0, |remainder, value| {
            // A letter stands for a number with two digits.
            let factor = if value < 10 { 10 } else { 100 };
            (remainder * factor + value) % MODULUS
        });
    remainder == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        find_ibans(text)
            .into_iter()
            .map(|range| &text[range])
            .collect()
    }

    #[test]
    fn finds_numbers_with_valid_check_digits() {
        // The examples come from the IBAN registry.
        for iban in [
            "DE89 3704 0044 0532 0130 00",
            "GB29 NWBK 6016 1331 9268 19",
            "FR14 2004 1010 0505 0001 3M02 606",
            "NO93 8601 1117 947",
            "MT84 MALT 0110 0001 2345 MTLC AST0 01S",
            "CH93-0076-2011-6238-5295-7",
            "nl91abna0417164300",
            // The recognition missed one space.
            "DE89 37040044 0532 0130 00",
        ] {
            for text in [
                iban.to_owned(),
                format!("Pay to {iban} BIC COBADEFF"),
                format!("IBAN:{iban}, thanks"),
                format!("口座{iban}です"),
            ] {
                assert_eq!(found(&text), [iban], "{text}");
            }
        }
    }

    #[test]
    fn rejects_other_identifiers() {
        for text in [
            // One digit is wrong.
            "DE89 3704 0044 0532 0130 01",
            // The number is too short or too long.
            "DE89 3704 0044 0532 0130",
            "DE89 3704 0044 0532 0130 000",
            // The number is a part of a word.
            "XDE89370400440532013000",
            // No country has the code.
            "ZZ89 3704 0044 0532 0130 00",
            "DE",
            "",
            "日本語",
        ] {
            assert_eq!(found(text), Vec::<&str>::new(), "{text}");
        }
    }

    #[test]
    fn every_country_has_one_length() {
        assert!(LENGTHS.is_sorted_by(|(a, _), (b, _)| a < b));
        assert!(LENGTHS.iter().all(|(_, length)| (15..=34).contains(length)));
    }
}
