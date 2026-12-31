//! The words that the user wants to hide.

use std::{fmt, ops::Range};

use icu_normalizer::ComposingNormalizerBorrowed;
use unicode_segmentation::UnicodeSegmentation as _;

/// A list of words, such as the name of a customer or of a project.
///
/// The search ignores the case and the width of the characters, and the spaces.
/// For example, `ａｃｍｅ` is equal to `ACME`, and `BlueHeron` is equal to
/// `Blue  Heron`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PrivateWords(Vec<String>);

impl PrivateWords {
    /// Creates a list from a text with one word on each line.
    pub fn from_lines(text: &str) -> Self {
        let mut words = Self::default();
        for line in text.lines() {
            words.add(line);
        }
        words
    }

    /// Returns a text with one word on each line.
    pub fn to_lines(&self) -> String {
        self.0.join("\n")
    }

    /// Returns the words in the order of the user.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    /// Adds a word without the spaces around it. Returns `false` if the word is
    /// empty or if the list already contains it.
    pub fn add(&mut self, word: &str) -> bool {
        // A line break separates the words in the settings.
        let word = word.split_whitespace().collect::<Vec<_>>().join(" ");
        let folded = Folded::new(&word);
        let is_equal = |old: &String| {
            let old = Folded::new(old);
            old.text == folded.text && old.spaces == folded.spaces
        };
        let is_new = !folded.text.is_empty() && !self.0.iter().any(is_equal);
        if is_new {
            self.0.push(word);
        }
        is_new
    }

    /// Removes a word.
    pub fn remove(&mut self, word: &str) {
        self.0.retain(|old| old != word);
    }

    /// Returns the positions of all words in a line of text as ranges of bytes.
    /// The ranges can overlap.
    pub fn find(&self, text: &str) -> Vec<Range<usize>> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let text = Folded::new(text);
        self.0.iter().flat_map(|word| text.find(word)).collect()
    }
}

impl fmt::Debug for PrivateWords {
    /// Writes only the number of words, because a log must not contain them.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "PrivateWords({})", self.0.len())
    }
}

/// A text without spaces in which the case and the width of the characters are
/// equal.
struct Folded {
    text: String,
    /// The positions in the folded text at which the original text has spaces.
    spaces: Vec<usize>,
    /// The end of each visible character in the folded text, and its range in
    /// the original text.
    characters: Vec<(usize, Range<usize>)>,
}

impl Folded {
    fn new(original: &str) -> Self {
        let normalizer = ComposingNormalizerBorrowed::new_nfkc();
        let mut text = String::with_capacity(original.len());
        let mut spaces = Vec::new();
        let mut characters = Vec::with_capacity(original.len());
        for (start, character) in original.grapheme_indices(true) {
            if character.chars().all(char::is_whitespace) {
                spaces.push(text.len());
                continue;
            }
            text.push_str(&normalizer.normalize(character).to_lowercase());
            characters.push((text.len(), start..start + character.len()));
        }
        spaces.dedup();
        Self {
            text,
            spaces,
            characters,
        }
    }

    /// Returns all positions of `word` in the original text.
    fn find(&self, word: &str) -> Vec<Range<usize>> {
        let word = Self::new(word);
        let mut found = Vec::new();
        let mut position = 0;
        while let Some(offset) = self.text[position..].find(&word.text) {
            let start = position + offset;
            let range = start..start + word.text.len();
            if self.is_match(range.clone(), &word) {
                found.extend(self.original_range(range));
            }
            // The next word can start inside the current one.
            position = start + self.text[start..].chars().next().map_or(1, char::len_utf8);
        }
        found
    }

    /// Returns whether `range` is really the word. The end of one word and the
    /// start of the next one, such as `ac me` in `Mac menu`, are not a word.
    fn is_match(&self, range: Range<usize>, word: &Self) -> bool {
        let has_other_space = self.spaces.iter().any(|&space| {
            range.start < space
                && space < range.end
                && !word.spaces.contains(&(space - range.start))
        });
        !has_other_space || !(self.is_inside_word(range.start) || self.is_inside_word(range.end))
    }

    /// Returns whether a position is between two letters or digits of a word.
    /// Scripts without lower case, such as Japanese, do not separate words.
    fn is_inside_word(&self, position: usize) -> bool {
        let is_letter = |character: char| character.is_lowercase() || character.is_numeric();
        let (before, after) = self.text.split_at(position);
        !self.spaces.contains(&position)
            && before.ends_with(is_letter)
            && after.starts_with(is_letter)
    }

    fn original_range(&self, range: Range<usize>) -> Option<Range<usize>> {
        let first = self
            .characters
            .partition_point(|(end, _)| *end <= range.start);
        let last = self.characters.partition_point(|(end, _)| *end < range.end);
        let (_, first) = self.characters.get(first)?;
        let (_, last) = self.characters.get(last)?;
        Some(first.start..last.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(words: &[&str]) -> PrivateWords {
        PrivateWords::from_lines(&words.join("\n"))
    }

    fn found<'a>(words: &PrivateWords, text: &'a str) -> Vec<&'a str> {
        words
            .find(text)
            .into_iter()
            .map(|range| &text[range])
            .collect()
    }

    #[test]
    fn ignores_the_case_and_the_width() {
        for (word, text, expected) in [
            ("Acme", "for ACME, Inc.", "ACME"),
            ("ＡＣＭＥ", "for acme", "acme"),
            ("acme 1", "宛先ＡＣＭＥ　１様", "ＡＣＭＥ　１"),
            ("ガイド", "新しいｶﾞｲﾄﾞです", "ｶﾞｲﾄﾞ"),
            ("ｱｸﾒ", "株式会社アクメ", "アクメ"),
            ("été", "L'E\u{301}TE\u{301} 2026", "E\u{301}TE\u{301}"),
            ("株", "㈱アクメ", "㈱"),
        ] {
            assert_eq!(found(&words(&[word]), text), [expected], "{word}");
        }
    }

    #[test]
    fn ignores_different_spaces() {
        for (word, text, expected) in [
            ("Project Falcon", "the ProjectFalcon plan", "ProjectFalcon"),
            ("Project Falcon", "Project  Falconry", "Project  Falcon"),
            ("Project Falcon", "Project　Falcon", "Project　Falcon"),
            ("ProjectFalcon", "(Project Falcon)", "Project Falcon"),
            ("山田太郎", "担当は山田　太郎です", "山田　太郎"),
            ("山田 太郎", "担当は山田太郎です", "山田太郎"),
        ] {
            assert_eq!(found(&words(&[word]), text), [expected], "{word}");
        }
        // A space between two other words does not create a private word.
        let list = words(&["IT", "acme"]);
        for text in ["I think so", "Mac menu", "hi there", "an ac meter"] {
            assert_eq!(found(&list, text), Vec::<&str>::new(), "{text}");
        }
    }

    #[test]
    fn finds_every_position() {
        let list = words(&["ana", "Falcon"]);
        assert_eq!(
            found(&list, "Banana falcon Falcon"),
            ["ana", "ana", "falcon", "Falcon"]
        );
        assert_eq!(found(&list, "An apple"), Vec::<&str>::new());
        assert_eq!(found(&list, ""), Vec::<&str>::new());
        assert_eq!(found(&PrivateWords::default(), "ana"), Vec::<&str>::new());
    }

    #[test]
    fn the_list_contains_each_word_once() {
        let mut list = PrivateWords::default();
        assert!(list.add("  Project \n Falcon "));
        assert!(!list.add("ＰＲＯＪＥＣＴ falcon"));
        assert!(!list.add(" \n"));
        assert!(list.add("Acme"));
        assert_eq!(list.iter().collect::<Vec<_>>(), ["Project Falcon", "Acme"]);
        assert_eq!(PrivateWords::from_lines(&list.to_lines()), list);
        list.remove("Project Falcon");
        assert_eq!(list.to_lines(), "Acme");
    }

    #[test]
    fn the_debug_output_contains_no_words() {
        assert_eq!(format!("{:?}", words(&["a", "b"])), "PrivateWords(2)");
    }
}
