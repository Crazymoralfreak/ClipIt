//! The patterns of Lua (`string.find`, `match`, `gmatch`, `gsub`), matched
//! here instead of in the library that comes with Lua.
//!
//! The matcher of Lua backtracks, and a careless pattern on a long text can
//! keep it busy for hours. It runs inside one call of the library, where the
//! time limit of a script cannot interrupt it. This matcher follows the one
//! of Lua 5.4 step for step, so every pattern means what the manual says, and
//! looks at the clock while it works.

use std::cell::Cell;
use std::time::Instant;

const ESCAPE: u8 = b'%';

/// The most captures a pattern may have, as in Lua.
const MAX_CAPTURES: usize = 32;

/// How deep a match may nest before the pattern is called too complex, as in Lua.
const MAX_DEPTH: u32 = 200;

/// How many steps of matching pass between two looks at the clock.
const STEPS_PER_LOOK: u32 = 4096;

/// The time a script may still run.
pub(super) struct Budget {
    deadline: Instant,
    steps: Cell<u32>,
    spent: Cell<bool>,
}

impl Budget {
    pub(super) fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            steps: Cell::new(0),
            spent: Cell::new(false),
        }
    }

    /// Looks at the clock. Once the time is over it stays over.
    pub(super) fn over(&self) -> bool {
        if !self.spent.get() && Instant::now() >= self.deadline {
            self.spent.set(true);
        }
        self.spent.get()
    }

    /// Whether the time was found to be over by an earlier look.
    pub(super) fn spent(&self) -> bool {
        self.spent.get()
    }

    /// Counts one step of matching and looks at the clock now and then.
    fn step(&self) -> Result<(), Fail> {
        if self.spent.get() {
            return Err(Fail::Timeout);
        }
        let steps = self.steps.get().wrapping_add(1);
        self.steps.set(steps);
        if steps.is_multiple_of(STEPS_PER_LOOK) && self.over() {
            return Err(Fail::Timeout);
        }
        Ok(())
    }
}

/// Why a match could not be finished.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fail {
    /// The time of the script is over.
    Timeout,
    /// The pattern is not a pattern; the text is the message of Lua.
    Pattern(String),
}

fn malformed(message: &str) -> Fail {
    Fail::Pattern(message.to_owned())
}

/// What a pair of parentheses in a pattern caught.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Capture {
    /// A part of the text: where it starts and where it ends.
    Text(usize, usize),
    /// `()`: a place in the text, counted from one as Lua counts.
    Position(usize),
    /// An opening parenthesis without its closing one. Lua lets such a
    /// pattern match and complains when the capture is asked for.
    Unfinished,
}

/// A match: where it ends and what its captures are.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) end: usize,
    pub(super) captures: Vec<Capture>,
}

#[derive(Clone, Copy)]
enum Slot {
    /// Opened at this place and not closed yet.
    Open(usize),
    Position(usize),
    Closed(usize, usize),
}

/// Tries the pattern at one place of the text. An anchor (`^`) is not a part
/// of the pattern here: the caller takes it off with [`anchored`].
pub(super) fn match_at(
    text: &[u8],
    pattern: &[u8],
    at: usize,
    budget: &Budget,
) -> Result<Option<Found>, Fail> {
    let mut state = State {
        text,
        pattern,
        slots: Vec::new(),
        depth: MAX_DEPTH,
        budget,
    };
    let Some(end) = state.run(at, 0)? else {
        return Ok(None);
    };
    let captures = state
        .slots
        .iter()
        .map(|slot| match *slot {
            Slot::Open(_) => Capture::Unfinished,
            Slot::Position(place) => Capture::Position(place + 1),
            Slot::Closed(start, length) => Capture::Text(start, start + length),
        })
        .collect();
    Ok(Some(Found { end, captures }))
}

/// Takes the anchor off a pattern: whether it had one, and the rest.
pub(super) fn anchored(pattern: &[u8]) -> (bool, &[u8]) {
    match pattern.split_first() {
        Some((b'^', rest)) => (true, rest),
        _ => (false, pattern),
    }
}

/// Whether a pattern has anything but plain characters in it.
pub(super) fn has_specials(pattern: &[u8]) -> bool {
    pattern.iter().any(|byte| b"^$*+?.([%-".contains(byte))
}

/// Where `needle` is in `text` at or after `from`, compared byte by byte.
pub(super) fn plain_find(text: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return Some(from);
    }
    text.get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|place| place + from)
}

struct State<'a> {
    text: &'a [u8],
    pattern: &'a [u8],
    slots: Vec<Slot>,
    depth: u32,
    budget: &'a Budget,
}

impl State<'_> {
    /// Matches the pattern from `p` on against the text from `s` on. The
    /// answer is where the match ends.
    fn run(&mut self, s: usize, p: usize) -> Result<Option<usize>, Fail> {
        if self.depth == 0 {
            return Err(malformed("pattern too complex"));
        }
        self.depth -= 1;
        let found = self.items(s, p);
        self.depth += 1;
        found
    }

    fn items(&mut self, mut s: usize, mut p: usize) -> Result<Option<usize>, Fail> {
        let pattern = self.pattern;
        loop {
            self.budget.step()?;
            let Some(&item) = pattern.get(p) else {
                return Ok(Some(s));
            };
            match item {
                b'(' if pattern.get(p + 1) == Some(&b')') => {
                    return self.open(s, p + 2, Slot::Position(s));
                }
                b'(' => return self.open(s, p + 1, Slot::Open(s)),
                b')' => return self.close(s, p + 1),
                b'$' if p + 1 == pattern.len() => {
                    return Ok((s == self.text.len()).then_some(s));
                }
                ESCAPE => match pattern.get(p + 1) {
                    Some(b'b') => {
                        let Some(after) = self.balanced(s, p + 2)? else {
                            return Ok(None);
                        };
                        s = after;
                        p += 4;
                        continue;
                    }
                    Some(b'f') => {
                        p += 2;
                        if pattern.get(p) != Some(&b'[') {
                            return Err(malformed("missing '[' after '%f' in pattern"));
                        }
                        let end = self.class_end(p)?;
                        let set = &pattern[p..end - 1];
                        let before = if s == 0 { 0 } else { self.text[s - 1] };
                        let here = self.text.get(s).copied().unwrap_or(0);
                        if set_has(before, set) || !set_has(here, set) {
                            return Ok(None);
                        }
                        p = end;
                        continue;
                    }
                    Some(digit @ b'0'..=b'9') => {
                        let Some(after) = self.same_as_capture(s, *digit)? else {
                            return Ok(None);
                        };
                        s = after;
                        p += 2;
                        continue;
                    }
                    _ => {}
                },
                _ => {}
            }
            // One character class with what may follow it: `*`, `+`, `-` or `?`.
            let end = self.class_end(p)?;
            let suffix = pattern.get(end).copied();
            if !self.single(s, p, end) {
                if matches!(suffix, Some(b'*' | b'?' | b'-')) {
                    p = end + 1;
                    continue;
                }
                return Ok(None);
            }
            match suffix {
                Some(b'?') => {
                    if let Some(found) = self.run(s + 1, end + 1)? {
                        return Ok(Some(found));
                    }
                    p = end + 1;
                }
                Some(b'+') => return self.longest_first(s + 1, p, end),
                Some(b'*') => return self.longest_first(s, p, end),
                Some(b'-') => return self.shortest_first(s, p, end),
                _ => {
                    s += 1;
                    p = end;
                }
            }
        }
    }

    fn open(&mut self, s: usize, p: usize, slot: Slot) -> Result<Option<usize>, Fail> {
        if self.slots.len() >= MAX_CAPTURES {
            return Err(malformed("too many captures"));
        }
        self.slots.push(slot);
        let found = self.run(s, p)?;
        if found.is_none() {
            self.slots.pop();
        }
        Ok(found)
    }

    fn close(&mut self, s: usize, p: usize) -> Result<Option<usize>, Fail> {
        let last_open = self
            .slots
            .iter()
            .rposition(|slot| matches!(slot, Slot::Open(_)))
            .ok_or_else(|| malformed("invalid pattern capture"))?;
        let Slot::Open(start) = self.slots[last_open] else {
            return Err(malformed("invalid pattern capture"));
        };
        self.slots[last_open] = Slot::Closed(start, s - start);
        let found = self.run(s, p)?;
        if found.is_none() {
            self.slots[last_open] = Slot::Open(start);
        }
        Ok(found)
    }

    /// `%bxy`: a stretch that starts with `x`, ends with `y` and has as many
    /// of one as of the other in between.
    fn balanced(&mut self, s: usize, p: usize) -> Result<Option<usize>, Fail> {
        let (Some(&opening), Some(&closing)) = (self.pattern.get(p), self.pattern.get(p + 1))
        else {
            return Err(malformed("malformed pattern (missing arguments to '%b')"));
        };
        if self.text.get(s) != Some(&opening) {
            return Ok(None);
        }
        let mut depth = 1_usize;
        for (index, byte) in self.text.iter().enumerate().skip(s + 1) {
            self.budget.step()?;
            if *byte == closing {
                depth -= 1;
                if depth == 0 {
                    return Ok(Some(index + 1));
                }
            } else if *byte == opening {
                depth += 1;
            }
        }
        Ok(None)
    }

    /// `%1`..`%9`: the same text an earlier capture caught.
    fn same_as_capture(&mut self, s: usize, digit: u8) -> Result<Option<usize>, Fail> {
        let slot = digit
            .checked_sub(b'1')
            .and_then(|index| self.slots.get(usize::from(index)));
        let (start, length) = match slot {
            Some(Slot::Closed(start, length)) => (*start, *length),
            // Lua compares against a length no text has.
            Some(Slot::Position(_)) => return Ok(None),
            Some(Slot::Open(_)) | None => {
                let index = i32::from(digit) - i32::from(b'0');
                return Err(Fail::Pattern(format!("invalid capture index %{index}")));
            }
        };
        let caught = &self.text[start..start + length];
        let matches = self
            .text
            .get(s..s + length)
            .is_some_and(|here| here == caught);
        Ok(matches.then_some(s + length))
    }

    /// Where the character class that starts at `p` ends.
    fn class_end(&self, mut p: usize) -> Result<usize, Fail> {
        let pattern = self.pattern;
        let first = pattern[p];
        p += 1;
        match first {
            ESCAPE => {
                if p == pattern.len() {
                    return Err(malformed("malformed pattern (ends with '%')"));
                }
                Ok(p + 1)
            }
            b'[' => {
                if pattern.get(p) == Some(&b'^') {
                    p += 1;
                }
                // The first character of a set is taken as it is, so `[]]`
                // is the set of one bracket.
                loop {
                    let Some(&byte) = pattern.get(p) else {
                        return Err(malformed("malformed pattern (missing ']')"));
                    };
                    p += 1;
                    if byte == ESCAPE && p < pattern.len() {
                        p += 1;
                    }
                    if pattern.get(p) == Some(&b']') {
                        return Ok(p + 1);
                    }
                }
            }
            _ => Ok(p),
        }
    }

    /// Whether the character at `s` is of the class at `p..end`.
    fn single(&self, s: usize, p: usize, end: usize) -> bool {
        let Some(&byte) = self.text.get(s) else {
            return false;
        };
        match self.pattern[p] {
            b'.' => true,
            ESCAPE => class_has(byte, self.pattern[p + 1]),
            b'[' => set_has(byte, &self.pattern[p..end - 1]),
            literal => literal == byte,
        }
    }

    /// `*` and `+`: as many characters of the class as there are, then fewer
    /// and fewer until the rest of the pattern matches.
    fn longest_first(&mut self, s: usize, p: usize, end: usize) -> Result<Option<usize>, Fail> {
        let mut count = 0;
        while self.single(s + count, p, end) {
            self.budget.step()?;
            count += 1;
        }
        loop {
            if let Some(found) = self.run(s + count, end + 1)? {
                return Ok(Some(found));
            }
            if count == 0 {
                return Ok(None);
            }
            count -= 1;
        }
    }

    /// `-`: no character of the class, then more and more until the rest of
    /// the pattern matches.
    fn shortest_first(
        &mut self,
        mut s: usize,
        p: usize,
        end: usize,
    ) -> Result<Option<usize>, Fail> {
        loop {
            if let Some(found) = self.run(s, end + 1)? {
                return Ok(Some(found));
            }
            if !self.single(s, p, end) {
                return Ok(None);
            }
            s += 1;
        }
    }
}

/// Whether a byte is of the class a letter after `%` names. A capital letter
/// is the class of everything else; any other character stands for itself.
fn class_has(byte: u8, class: u8) -> bool {
    let has = match class.to_ascii_lowercase() {
        b'a' => byte.is_ascii_alphabetic(),
        b'c' => byte.is_ascii_control(),
        b'd' => byte.is_ascii_digit(),
        b'g' => byte.is_ascii_graphic(),
        b'l' => byte.is_ascii_lowercase(),
        b'p' => byte.is_ascii_punctuation(),
        // The vertical tab is a space for C and not for Rust.
        b's' => byte.is_ascii_whitespace() || byte == 0x0b,
        b'u' => byte.is_ascii_uppercase(),
        b'w' => byte.is_ascii_alphanumeric(),
        b'x' => byte.is_ascii_hexdigit(),
        _ => return class == byte,
    };
    has == class.is_ascii_lowercase()
}

/// Whether a byte is in a set. `set` starts at the `[` and ends before the
/// closing `]`.
fn set_has(byte: u8, set: &[u8]) -> bool {
    let mut index = 0;
    let mut wanted = true;
    if set.get(1) == Some(&b'^') {
        wanted = false;
        index = 1;
    }
    loop {
        index += 1;
        let Some(&item) = set.get(index) else {
            return !wanted;
        };
        if item == ESCAPE {
            index += 1;
            if set.get(index).is_some_and(|class| class_has(byte, *class)) {
                return wanted;
            }
        } else if set.get(index + 1) == Some(&b'-') && index + 2 < set.len() {
            index += 2;
            if item <= byte && byte <= set[index] {
                return wanted;
            }
        } else if item == byte {
            return wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn budget() -> Budget {
        Budget::new(Instant::now() + Duration::from_secs(60))
    }

    /// The first match in the text, as `string.find` looks for it: where it
    /// starts, where it ends and the texts of its captures.
    fn find(text: &str, pattern: &str) -> Option<(usize, usize, Vec<String>)> {
        let (anchor, pattern) = anchored(pattern.as_bytes());
        let budget = budget();
        for at in 0..=text.len() {
            if let Some(found) = match_at(text.as_bytes(), pattern, at, &budget).unwrap() {
                let captures = found
                    .captures
                    .iter()
                    .map(|capture| match *capture {
                        Capture::Text(start, end) => text[start..end].to_owned(),
                        Capture::Position(place) => format!("@{place}"),
                        Capture::Unfinished => String::from("?"),
                    })
                    .collect();
                return Some((at, found.end, captures));
            }
            if anchor {
                break;
            }
        }
        None
    }

    fn whole(text: &str, pattern: &str) -> Option<String> {
        find(text, pattern).map(|(start, end, _)| text[start..end].to_owned())
    }

    fn captures(text: &str, pattern: &str) -> Vec<String> {
        find(text, pattern).map_or_default(|(_, _, captures)| captures)
    }

    fn error(text: &str, pattern: &str) -> String {
        match match_at(text.as_bytes(), pattern.as_bytes(), 0, &budget()) {
            Err(Fail::Pattern(message)) => message,
            other => panic!("{pattern} gave {other:?}"),
        }
    }

    #[test]
    fn plain_characters_and_classes_match() {
        assert_eq!(whole("hello world", "o w").as_deref(), Some("o w"));
        assert_eq!(whole("abc123", "%d+").as_deref(), Some("123"));
        assert_eq!(whole("abc123", "%a+").as_deref(), Some("abc"));
        assert_eq!(whole("  x", "%s*").as_deref(), Some("  "));
        assert_eq!(whole("a\u{b}b", "%s").as_deref(), Some("\u{b}"));
        assert_eq!(whole("Hello", "%u%l+").as_deref(), Some("Hello"));
        assert_eq!(whole("x=0xFF;", "%x+;").as_deref(), Some("FF;"));
        assert_eq!(whole("a.b", "%.").as_deref(), Some("."));
        assert_eq!(whole("a.b", ".").as_deref(), Some("a"));
        assert_eq!(whole("abc", "%A"), None);
        assert_eq!(whole("ab1", "%D+").as_deref(), Some("ab"));
        assert_eq!(whole("50%", "%%").as_deref(), Some("%"));
    }

    #[test]
    fn sets_match_ranges_classes_and_their_opposites() {
        assert_eq!(whole("key_1 = 2", "[%w_]+").as_deref(), Some("key_1"));
        assert_eq!(whole("abc", "[b-c]+").as_deref(), Some("bc"));
        assert_eq!(whole("abc", "[^a]+").as_deref(), Some("bc"));
        assert_eq!(whole("a]b", "[]]").as_deref(), Some("]"));
        assert_eq!(whole("a-b", "[a%-]+").as_deref(), Some("a-"));
        assert_eq!(whole("a-b", "[-a]+").as_deref(), Some("a-"));
        assert_eq!(whole("x^y", "[%^x]+").as_deref(), Some("x^"));
    }

    #[test]
    fn repetitions_take_as_much_or_as_little_as_they_should() {
        assert_eq!(whole("<a><b>", "<.*>").as_deref(), Some("<a><b>"));
        assert_eq!(whole("<a><b>", "<.->").as_deref(), Some("<a>"));
        assert_eq!(whole("aaa", "a+").as_deref(), Some("aaa"));
        assert_eq!(whole("colour", "colou?r").as_deref(), Some("colour"));
        assert_eq!(whole("color", "colou?r").as_deref(), Some("color"));
        assert_eq!(whole("b", "a*").as_deref(), Some(""));
        assert_eq!(whole("b", "a+"), None);
    }

    #[test]
    fn anchors_hold_the_match_to_the_ends() {
        assert_eq!(
            whole("  trim  ", "^%s*(.-)%s*$").as_deref(),
            Some("  trim  ")
        );
        assert_eq!(captures("  trim  ", "^%s*(.-)%s*$"), ["trim"]);
        assert_eq!(whole("abc", "^b"), None);
        assert_eq!(whole("abc", "b$"), None);
        assert_eq!(whole("abc", "c$").as_deref(), Some("c"));
        // A dollar that is not the last character is a plain dollar.
        assert_eq!(whole("a$b", "a$b").as_deref(), Some("a$b"));
    }

    #[test]
    fn captures_catch_texts_and_places() {
        assert_eq!(
            captures("key = value", "(%w+)%s*=%s*(%w+)"),
            ["key", "value"]
        );
        assert_eq!(captures("hello", "()ll()"), ["@3", "@5"]);
        assert_eq!(captures("abc", "((a)(b))"), ["ab", "a", "b"]);
        assert_eq!(whole("abab", "(ab)%1").as_deref(), Some("abab"));
        assert_eq!(whole("abba", "(a)(b)%2%1").as_deref(), Some("abba"));
        assert_eq!(whole("abcd", "(ab)%1"), None);
        // A capture that is never closed matches and is marked as such.
        assert_eq!(captures("x", "(x"), ["?"]);
    }

    #[test]
    fn balanced_stretches_and_frontiers_match() {
        assert_eq!(whole("f(a(b)c) d", "%b()").as_deref(), Some("(a(b)c)"));
        assert_eq!(whole("f(a(b c", "%b()"), None);
        assert_eq!(
            whole("THE (quick) fox", "%f[%a]%a+").as_deref(),
            Some("THE")
        );
        assert_eq!(whole("the quick", "%f[%s]%s%a+").as_deref(), Some(" quick"));
        assert_eq!(whole("word", "%a+%f[%A]").as_deref(), Some("word"));
    }

    #[test]
    fn a_pattern_that_is_not_one_is_refused_with_the_words_of_lua() {
        assert_eq!(error("x", "%"), "malformed pattern (ends with '%')");
        assert_eq!(error("x", "[a"), "malformed pattern (missing ']')");
        assert_eq!(error("x", "[x%"), "malformed pattern (missing ']')");
        assert_eq!(
            error("x", "%b"),
            "malformed pattern (missing arguments to '%b')"
        );
        assert_eq!(error("x", "%f"), "missing '[' after '%f' in pattern");
        assert_eq!(error("x", "x)"), "invalid pattern capture");
        assert_eq!(error("x", "%1"), "invalid capture index %1");
        assert_eq!(error("x", "(x%1)"), "invalid capture index %1");
        assert_eq!(error("x", &"()".repeat(33)), "too many captures");
        assert_eq!(
            error(&"x".repeat(300), &"x?".repeat(300)),
            "pattern too complex"
        );
    }

    #[test]
    fn plain_search_and_the_look_for_special_characters() {
        assert!(!has_specials(b"plain text_1"));
        for special in "^$*+?.([%-".chars() {
            assert!(has_specials(format!("a{special}b").as_bytes()));
        }
        assert_eq!(plain_find(b"a.b.c", b".", 2), Some(3));
        assert_eq!(plain_find(b"a.b.c", b"", 2), Some(2));
        assert_eq!(plain_find(b"abc", b"abcd", 0), None);
        assert_eq!(plain_find(b"abc", b"c", 3), None);
        assert_eq!(anchored(b"^a"), (true, &b"a"[..]));
        assert_eq!(anchored(b"a^"), (false, &b"a^"[..]));
    }

    #[test]
    fn a_pattern_that_would_run_for_hours_is_stopped() {
        let text = "a".repeat(5000);
        let budget = Budget::new(Instant::now() + Duration::from_millis(30));
        let started = Instant::now();
        let outcome = match_at(text.as_bytes(), b".-.-.-.-.-.-b", 0, &budget);
        assert_eq!(outcome, Err(Fail::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(budget.spent());
        // Nothing more is matched once the time is over.
        assert_eq!(match_at(b"a", b"a", 0, &budget), Err(Fail::Timeout));
    }
}
