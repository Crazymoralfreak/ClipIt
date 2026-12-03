//! Text transformations: the built-in steps of an action chain and of the
//! "Paste as" menu.

use regex::RegexBuilder;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const HEX: &[u8; 16] = b"0123456789ABCDEF";
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// A pattern may not compile into a program larger than this.
const REGEX_SIZE_LIMIT: usize = 1 << 20;

/// One transformation of a text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Transform {
    Upper,
    Lower,
    /// Every Word Starts With A Capital.
    Title,
    /// The first letter of every sentence is a capital.
    Sentence,
    /// `someLongName`
    Camel,
    /// `some_long_name`
    Snake,
    /// `some-long-name`
    Kebab,
    /// Removes white space around the text.
    Trim,
    /// Removes white space at the end of every line.
    TrimLines,
    /// Every run of white space becomes one space.
    CollapseSpace,
    Base64Encode,
    Base64Decode,
    UrlEncode,
    UrlDecode,
    JsonPretty,
    JsonCompact,
    /// Replaces every match of a regular expression. The replacement may
    /// refer to groups as `$1` or `${name}`.
    RegexReplace {
        pattern: String,
        replacement: String,
    },
}

impl Transform {
    /// Every transformation that needs no parameters, in the order of the menu.
    pub const SIMPLE: [Transform; 16] = [
        Transform::Upper,
        Transform::Lower,
        Transform::Title,
        Transform::Sentence,
        Transform::Camel,
        Transform::Snake,
        Transform::Kebab,
        Transform::Trim,
        Transform::TrimLines,
        Transform::CollapseSpace,
        Transform::Base64Encode,
        Transform::Base64Decode,
        Transform::UrlEncode,
        Transform::UrlDecode,
        Transform::JsonPretty,
        Transform::JsonCompact,
    ];

    /// The name used in the settings, the command line and the dictionaries.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Upper => "upper",
            Self::Lower => "lower",
            Self::Title => "title",
            Self::Sentence => "sentence",
            Self::Camel => "camel",
            Self::Snake => "snake",
            Self::Kebab => "kebab",
            Self::Trim => "trim",
            Self::TrimLines => "trimLines",
            Self::CollapseSpace => "collapseSpace",
            Self::Base64Encode => "base64Encode",
            Self::Base64Decode => "base64Decode",
            Self::UrlEncode => "urlEncode",
            Self::UrlDecode => "urlDecode",
            Self::JsonPretty => "jsonPretty",
            Self::JsonCompact => "jsonCompact",
            Self::RegexReplace { .. } => "regexReplace",
        }
    }

    /// A transformation without parameters, by its name.
    pub fn by_name(name: &str) -> Option<Self> {
        Self::SIMPLE.into_iter().find(|step| step.name() == name)
    }

    /// Applies the transformation. Text it cannot work on is an error, so the
    /// user is told instead of getting the same text back.
    pub fn apply(&self, text: &str) -> Result<String> {
        Ok(match self {
            Self::Upper => text.to_uppercase(),
            Self::Lower => text.to_lowercase(),
            Self::Title => title_case(text),
            Self::Sentence => sentence_case(text),
            Self::Camel => camel_case(text),
            Self::Snake => join_words(text, '_'),
            Self::Kebab => join_words(text, '-'),
            Self::Trim => text.trim().to_owned(),
            Self::TrimLines => text
                .split('\n')
                .map(|line| line.trim_end_matches([' ', '\t', '\r']))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::CollapseSpace => text.split_whitespace().collect::<Vec<_>>().join(" "),
            Self::Base64Encode => base64_encode(text.as_bytes()),
            Self::Base64Decode => base64_decode(text)
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .ok_or_else(|| Error::new("badBase64"))?,
            Self::UrlEncode => url_encode(text),
            Self::UrlDecode => url_decode(text),
            Self::JsonPretty => {
                let value: serde_json::Value = serde_json::from_str(text)
                    .map_err(|error| Error::new("badJson").detail(error))?;
                serde_json::to_string_pretty(&value)?
            }
            Self::JsonCompact => {
                let value: serde_json::Value = serde_json::from_str(text)
                    .map_err(|error| Error::new("badJson").detail(error))?;
                serde_json::to_string(&value)?
            }
            Self::RegexReplace {
                pattern,
                replacement,
            } => RegexBuilder::new(pattern)
                .size_limit(REGEX_SIZE_LIMIT)
                .build()
                .map_err(|error| Error::new("badRegex").detail(error))?
                .replace_all(text, replacement.as_str())
                .into_owned(),
        })
    }
}

/// Applies transformations one after another.
pub fn apply_chain(text: &str, chain: &[Transform]) -> Result<String> {
    chain
        .iter()
        .try_fold(text.to_owned(), |current, step| step.apply(&current))
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '\'' || ch == '’' {
            word.push(ch);
        } else {
            out.push_str(&capitalized(&word));
            word.clear();
            out.push(ch);
        }
    }
    out.push_str(&capitalized(&word));
    out
}

fn sentence_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if start {
                out.extend(ch.to_uppercase());
                start = false;
            } else {
                out.extend(ch.to_lowercase());
            }
        } else {
            if matches!(ch, '.' | '!' | '?' | '\n') {
                start = true;
            }
            out.push(ch);
        }
    }
    out
}

/// The words of a name written in any style: `someName`, `some_name`,
/// `Some name`, `HTTPServer` (two words).
fn words(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut word = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (index, ch) in chars.iter().copied().enumerate() {
        if !ch.is_alphanumeric() {
            if !word.is_empty() {
                found.push(std::mem::take(&mut word));
            }
            continue;
        }
        let previous = index.checked_sub(1).map(|at| chars[at]);
        let next = chars.get(index + 1).copied();
        let boundary = ch.is_uppercase()
            && previous.is_some_and(|before| {
                before.is_lowercase()
                    || before.is_numeric()
                    || (before.is_uppercase() && next.is_some_and(char::is_lowercase))
            });
        if boundary && !word.is_empty() {
            found.push(std::mem::take(&mut word));
        }
        word.extend(ch.to_lowercase());
    }
    if !word.is_empty() {
        found.push(word);
    }
    found
}

fn join_words(text: &str, separator: char) -> String {
    words(text).join(&separator.to_string())
}

fn camel_case(text: &str) -> String {
    words(text)
        .iter()
        .enumerate()
        .map(|(index, word)| {
            if index == 0 {
                word.clone()
            } else {
                capitalized(word)
            }
        })
        .collect()
}

/// Bytes written with the 64 characters of the standard alphabet, padded.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut group = [0_u8; 3];
        group[..chunk.len()].copy_from_slice(chunk);
        let bits = (u32::from(group[0]) << 16) | (u32::from(group[1]) << 8) | u32::from(group[2]);
        out.push(char::from(BASE64[((bits >> 18) & 63) as usize]));
        out.push(char::from(BASE64[((bits >> 12) & 63) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(BASE64[((bits >> 6) & 63) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(BASE64[(bits & 63) as usize])
        } else {
            '='
        });
    }
    out
}

fn base64_value(symbol: u8) -> Option<u32> {
    Some(u32::from(match symbol {
        b'A'..=b'Z' => symbol - b'A',
        b'a'..=b'z' => symbol - b'a' + 26,
        b'0'..=b'9' => symbol - b'0' + 52,
        // The alphabet of addresses and file names is read as well.
        b'+' | b'-' => 62,
        b'/' | b'_' => 63,
        _ => return None,
    }))
}

/// Reads Base64 with or without padding, in the standard alphabet or in the
/// one of addresses, ignoring white space. `None` when the text is not Base64.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let symbols: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let symbols = match symbols.iter().position(|byte| *byte == b'=') {
        Some(end) if symbols[end..].iter().all(|byte| *byte == b'=') => &symbols[..end],
        Some(_) => return None,
        None => &symbols[..],
    };
    let mut out = Vec::with_capacity(symbols.len() / 4 * 3 + 2);
    for chunk in symbols.chunks(4) {
        // Four characters of six bits make three bytes; a shorter last group makes fewer.
        if chunk.len() == 1 {
            return None;
        }
        let mut bits = 0_u32;
        for symbol in chunk {
            bits = (bits << 6) | base64_value(*symbol)?;
        }
        bits <<= 6 * (4 - chunk.len());
        out.push((bits >> 16) as u8);
        if chunk.len() > 2 {
            out.push((bits >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(bits as u8);
        }
    }
    Some(out)
}

fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => {
                out.push('%');
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    out
}

fn url_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escaped = (bytes[at] == b'%')
            .then(|| bytes.get(at + 1..at + 3))
            .flatten()
            .and_then(|pair| Some((from_hex(pair[0])? << 4) | from_hex(pair[1])?));
        if let Some(byte) = escaped {
            out.push(byte);
            at += 3;
        } else {
            // A plus is a space in the address of a form.
            out.push(if bytes[at] == b'+' { b' ' } else { bytes[at] });
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn applied(step: Transform, text: &str) -> String {
        step.apply(text).unwrap()
    }

    #[test]
    fn letter_cases() {
        assert_eq!(applied(Transform::Upper, "Ab я"), "AB Я");
        assert_eq!(applied(Transform::Lower, "Ab Я"), "ab я");
        assert_eq!(
            applied(Transform::Title, "hello wORLD, it's me"),
            "Hello World, It's Me"
        );
        assert_eq!(
            applied(Transform::Sentence, "hello WORLD. second one! третье?да"),
            "Hello world. Second one! Третье?Да"
        );
    }

    #[test]
    fn names_are_rewritten_between_styles() {
        for source in [
            "some long name",
            "someLongName",
            "Some_Long-Name",
            "SOME LONG NAME",
        ] {
            assert_eq!(
                applied(Transform::Camel, source),
                "someLongName",
                "{source}"
            );
            assert_eq!(
                applied(Transform::Snake, source),
                "some_long_name",
                "{source}"
            );
            assert_eq!(
                applied(Transform::Kebab, source),
                "some-long-name",
                "{source}"
            );
        }
        assert_eq!(
            applied(Transform::Snake, "HTTPServer2Go"),
            "http_server2_go"
        );
        assert_eq!(applied(Transform::Snake, "имяКлиента"), "имя_клиента");
        assert_eq!(applied(Transform::Camel, ""), "");
    }

    #[test]
    fn white_space() {
        assert_eq!(applied(Transform::Trim, "  a b \n"), "a b");
        assert_eq!(applied(Transform::TrimLines, "a  \r\nb\t\n c "), "a\nb\n c");
        assert_eq!(applied(Transform::CollapseSpace, " a \n\t b "), "a b");
    }

    #[test]
    fn base64_and_percent_coding_keep_every_byte() {
        for text in ["", "a", "ab", "abc", "Привет, мир!", "a/b?c=d&e+f"] {
            let encoded = applied(Transform::Base64Encode, text);
            assert_eq!(
                applied(Transform::Base64Decode, &encoded),
                text,
                "{encoded}"
            );
            let coded = applied(Transform::UrlEncode, text);
            assert_eq!(applied(Transform::UrlDecode, &coded), text, "{coded}");
        }
        assert_eq!(applied(Transform::Base64Encode, "ab"), "YWI=");
        assert_eq!(applied(Transform::UrlEncode, "я/1"), "%D1%8F%2F1");
        assert_eq!(applied(Transform::UrlDecode, "a+b%20c%2"), "a b c%2");
    }

    #[test]
    fn base64_is_read_without_padding_and_in_the_alphabet_of_addresses() {
        assert_eq!(applied(Transform::Base64Decode, "YWI"), "ab");
        assert_eq!(applied(Transform::Base64Decode, " YW\nJj "), "abc");
        assert_eq!(applied(Transform::Base64Encode, "??>???"), "Pz8+Pz8/");
        assert_eq!(applied(Transform::Base64Decode, "Pz8-Pz8_"), "??>???");
        // The last one is a byte that is not text.
        for broken in ["not base64!", "Y", "YW=I", "====x", "/w=="] {
            assert_eq!(
                Transform::Base64Decode.apply(broken).unwrap_err().code,
                "badBase64",
                "{broken}"
            );
        }
    }

    #[test]
    fn json_is_laid_out_and_packed() {
        assert_eq!(
            applied(Transform::JsonPretty, r#"{"a":[1,2]}"#),
            "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
        );
        assert_eq!(
            applied(Transform::JsonCompact, "{ \"a\" : [ 1, 2 ] }"),
            r#"{"a":[1,2]}"#
        );
        assert_eq!(
            Transform::JsonPretty.apply("{oops").unwrap_err().code,
            "badJson"
        );
    }

    #[test]
    fn a_regular_expression_replaces_every_match() {
        let step = Transform::RegexReplace {
            pattern: String::from(r"(\d+)-(\d+)"),
            replacement: String::from("$2/$1"),
        };
        assert_eq!(applied(step, "10-20, 3-4"), "20/10, 4/3");
        let broken = Transform::RegexReplace {
            pattern: String::from("("),
            replacement: String::new(),
        };
        assert_eq!(broken.apply("x").unwrap_err().code, "badRegex");
        let huge = Transform::RegexReplace {
            pattern: String::from(r"(\w{1000}){1000}"),
            replacement: String::new(),
        };
        assert_eq!(huge.apply("x").unwrap_err().code, "badRegex");
    }

    #[test]
    fn a_chain_runs_in_order_and_stops_at_the_first_failure() {
        assert_eq!(
            apply_chain(
                " Ab Cd ",
                &[Transform::Trim, Transform::Snake, Transform::Upper]
            )
            .unwrap(),
            "AB_CD"
        );
        assert_eq!(
            apply_chain("x", &[Transform::JsonPretty, Transform::Upper])
                .unwrap_err()
                .code,
            "badJson"
        );
        assert_eq!(apply_chain("same", &[]).unwrap(), "same");
    }

    #[test]
    fn every_simple_transformation_has_a_name_of_its_own() {
        for step in Transform::SIMPLE {
            assert_eq!(Transform::by_name(step.name()), Some(step.clone()));
            let written = serde_json::to_string(&step).unwrap();
            assert_eq!(written, format!("{{\"kind\":\"{}\"}}", step.name()));
            assert_eq!(serde_json::from_str::<Transform>(&written).unwrap(), step);
        }
        assert_eq!(Transform::by_name("regexReplace"), None);
    }

    proptest! {
        #[test]
        fn base64_gives_back_any_text(text in ".*") {
            let encoded = Transform::Base64Encode.apply(&text).unwrap();
            prop_assert_eq!(Transform::Base64Decode.apply(&encoded).unwrap(), text);
        }

        #[test]
        fn percent_coding_gives_back_any_text(text in ".*") {
            let encoded = Transform::UrlEncode.apply(&text).unwrap();
            prop_assert!(encoded.is_ascii());
            prop_assert_eq!(Transform::UrlDecode.apply(&encoded).unwrap(), text);
        }

        #[test]
        fn no_transformation_panics(text in ".*") {
            for step in Transform::SIMPLE {
                let _ = step.apply(&text);
            }
        }

        #[test]
        fn a_name_keeps_its_words_in_every_style(words in proptest::collection::vec("[a-z]{2,8}", 1..5)) {
            let spaced = words.join(" ");
            let snake = Transform::Snake.apply(&spaced).unwrap();
            prop_assert_eq!(&snake, &words.join("_"));
            let camel = Transform::Camel.apply(&snake).unwrap();
            prop_assert_eq!(Transform::Snake.apply(&camel).unwrap(), snake);
        }
    }
}
