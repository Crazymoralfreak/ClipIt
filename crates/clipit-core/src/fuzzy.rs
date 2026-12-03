//! Fuzzy matching for the search box: the letters of the query have to
//! appear in the text in order, not side by side. `gthb` finds `github`.
//!
//! A match is scored so that the list can be ranked: letters in a row, at
//! the start of a word and near the start of the text count for more.

use std::cell::RefCell;
use std::sync::LazyLock;

/// Texts are compared up to this many characters: a preview is shorter.
const MAX_TEXT: usize = 400;
/// A query longer than this is cut: nobody types more to find an entry.
const MAX_QUERY: usize = 64;

const MATCH: i32 = 16;
const ROW_BONUS: i32 = 12;
const WORD_BONUS: i32 = 10;
const START_BONUS: i32 = 8;
const GAP_PENALTY: i32 = 1;
/// A score that cannot be reached: "no match ends here".
const NONE: i32 = i32::MIN / 2;

/// A query prepared once to be compared with many texts.
#[derive(Clone, Debug)]
pub struct Matcher {
    query: Vec<char>,
}

/// The buffers one comparison works in. A search compares one query with
/// every entry of the history, so each thread keeps its buffers between
/// the comparisons instead of asking for memory a hundred thousand times.
#[derive(Default)]
struct Scratch {
    text: Vec<char>,
    lowered: Vec<char>,
    best: Vec<i32>,
    row: Vec<i32>,
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch::default());
}

/// The letters before this one are Latin, Greek and Cyrillic: their small
/// forms are kept in a table, because the general way of finding a small
/// letter is a search through all of Unicode and a history is compared
/// letter by letter.
const TABLE_END: u32 = 0x0530;

static SMALL: LazyLock<Vec<char>> = LazyLock::new(|| {
    (0..TABLE_END)
        .map(|code| char::from_u32(code).map_or('\0', small))
        .collect()
});

/// The small form of a letter, the general way.
fn small(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

fn lower(ch: char) -> char {
    // Most of what is copied is ASCII, which needs no table at all.
    if ch.is_ascii() {
        ch.to_ascii_lowercase()
    } else {
        SMALL.get(ch as usize).copied().unwrap_or_else(|| small(ch))
    }
}

impl Matcher {
    /// White space in the query is ignored: `git hub` is `github`.
    pub fn new(query: &str) -> Self {
        Self {
            query: query
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .map(lower)
                .take(MAX_QUERY)
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.query.is_empty()
    }

    /// How well `text` matches, or `None` when it does not. A larger score
    /// is a better match. An empty query matches everything with a score of zero.
    pub fn score(&self, text: &str) -> Option<i32> {
        if self.query.is_empty() {
            return Some(0);
        }
        // Most texts do not match at all: find that out before anything is allocated.
        let mut wanted = self.query.iter();
        let mut next = wanted.next();
        for ch in text.chars().take(MAX_TEXT) {
            if Some(&lower(ch)) == next {
                next = wanted.next();
                if next.is_none() {
                    break;
                }
            }
        }
        if next.is_some() {
            return None;
        }
        SCRATCH.with_borrow_mut(|scratch| self.rank(text, scratch))
    }

    /// The score of a text that is known to have the letters of the query.
    fn rank(&self, text: &str, scratch: &mut Scratch) -> Option<i32> {
        let Scratch {
            text: letters,
            lowered,
            best,
            row,
        } = scratch;
        letters.clear();
        letters.extend(text.chars().take(MAX_TEXT));
        lowered.clear();
        lowered.extend(letters.iter().copied().map(lower));

        // best[j]: the best score of a match of the query so far that ends at
        // text[j]. One row per letter of the query, built from the row before.
        best.clear();
        best.resize(lowered.len(), NONE);
        for (index, wanted) in self.query.iter().enumerate() {
            row.clear();
            row.resize(lowered.len(), NONE);
            // The best score of the previous row to the left of j, with the
            // penalty for the gap already taken off.
            let mut carried = NONE;
            for (j, ch) in lowered.iter().enumerate() {
                if ch == wanted {
                    let bonus = position_bonus(letters, j);
                    let score = if index == 0 {
                        MATCH + bonus - GAP_PENALTY * (j.min(START_BONUS as usize) as i32)
                    } else {
                        let in_a_row = j
                            .checked_sub(1)
                            .map_or(NONE, |before| best[before].saturating_add(ROW_BONUS));
                        in_a_row.max(carried).saturating_add(MATCH + bonus)
                    };
                    row[j] = score;
                }
                if index > 0 && j > 0 {
                    carried = carried.max(best[j - 1]).saturating_sub(GAP_PENALTY);
                }
            }
            std::mem::swap(best, row);
        }
        best.iter().copied().max().filter(|score| *score > NONE / 2)
    }
}

/// A letter counts for more at the start of the text and at the start of a word.
fn position_bonus(text: &[char], at: usize) -> i32 {
    let Some(before) = at.checked_sub(1).map(|index| text[index]) else {
        return START_BONUS + WORD_BONUS;
    };
    let current = text[at];
    if !before.is_alphanumeric() || (before.is_lowercase() && current.is_uppercase()) {
        WORD_BONUS
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn score(query: &str, text: &str) -> Option<i32> {
        Matcher::new(query).score(text)
    }

    #[test]
    fn letters_have_to_come_in_order() {
        assert!(score("gthb", "https://github.com").is_some());
        assert!(score("GitHub", "github").is_some());
        assert!(score("привет", "ПРИВЕТ, мир").is_some());
        assert!(score("git hub", "github").is_some());
        assert_eq!(score("bg", "github"), None);
        assert_eq!(score("githubb", "github"), None);
        assert_eq!(score("x", ""), None);
        assert_eq!(score("", "anything"), Some(0));
        assert_eq!(score("   ", "anything"), Some(0));
    }

    #[test]
    fn the_table_of_small_letters_agrees_with_unicode() {
        for ch in (0..0x3000).filter_map(char::from_u32) {
            assert_eq!(lower(ch), small(ch), "{ch:?}");
        }
        // Capitals whose small form is an ASCII letter are still found.
        assert!(score("k", "\u{212A}").is_some());
        assert!(score("ё", "Ёлка").is_some());
        assert!(score("ω", "ΑΩ").is_some());
    }

    #[test]
    fn a_comparison_leaves_nothing_behind_for_the_next_one() {
        let matcher = Matcher::new("abc");
        let long = matcher.score(&"a b c ".repeat(60));
        let short = matcher.score("abc");
        assert_eq!(matcher.score(&"a b c ".repeat(60)), long);
        assert_eq!(matcher.score("abc"), short);
        assert_eq!(matcher.score("ab"), None);
        assert_eq!(matcher.score("abc"), short);
    }

    #[test]
    fn a_closer_match_scores_higher() {
        let ranked = |query: &str, better: &str, worse: &str| {
            let (better_score, worse_score) = (score(query, better), score(query, worse));
            assert!(
                better_score > worse_score,
                "{query}: {better} ({better_score:?}) should beat {worse} ({worse_score:?})"
            );
        };
        // Letters in a row beat scattered letters.
        ranked("hub", "github", "hxuxbx");
        // The start of a word beats the middle of one.
        ranked("cl", "open clipboard", "circle");
        // The start of the text beats later in it.
        ranked("re", "report", "more");
        // Capitals inside a name start words.
        ranked("sn", "someName", "session");
        // The whole word beats the same letters spread over the text.
        ranked("paste", "paste as text", "p a s t e");
    }

    #[test]
    fn a_long_text_is_compared_by_its_beginning() {
        let text = format!("{}needle", "x".repeat(MAX_TEXT));
        assert_eq!(score("needle", &text), None);
        assert!(score("xxn", &format!("{}n", "x".repeat(MAX_TEXT - 1))).is_some());
    }

    proptest! {
        #[test]
        fn a_text_matches_any_run_of_its_own_letters(text in "[a-zа-я ]{1,40}", from in 0_usize..40, length in 1_usize..10) {
            let letters: Vec<char> = text.chars().collect();
            let from = from % letters.len();
            let query: String = letters[from..(from + length).min(letters.len())].iter().collect();
            prop_assert!(Matcher::new(&query).score(&text).is_some());
        }

        #[test]
        fn matching_never_panics(query in ".{0,80}", text in ".{0,500}") {
            let _ = Matcher::new(&query).score(&text);
        }
    }
}
