//! Rich Text Format turned into plain text.
//!
//! A word processor may offer only RTF, without a plain copy. The reader
//! walks groups and control words, keeps the text of the document and leaves
//! out the tables of fonts, colours and styles, pictures and other
//! destinations that are not text.

/// Groups that hold something other than the text of the document.
const SKIPPED: [&str; 24] = [
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "object",
    "header",
    "headerl",
    "headerr",
    "headerf",
    "footer",
    "footerl",
    "footerr",
    "footerf",
    "generator",
    "listtable",
    "listoverridetable",
    "rsidtbl",
    "themedata",
    "colorschememapping",
    "latentstyles",
    "datastore",
    "xmlnstbl",
    "filetbl",
];

/// A document nested deeper than this is not a document.
const MAX_DEPTH: usize = 256;

/// Windows-1252, bytes 0x80..=0x9F. The rest of the page is Latin-1.
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Windows-1251, bytes 0x80..=0xBF. From 0xC0 the page is the Russian alphabet in order.
const CP1251: [char; 64] = [
    'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ', 'ђ', '‘', '’',
    '“', '”', '•', '–', '—', '\u{98}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ', '\u{a0}', 'Ў', 'ў', 'Ј',
    '¤', 'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{ad}', '®', 'Ї', '°', '±', 'І', 'і', 'ґ', 'µ',
    '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї',
];

/// One byte of the document's code page as a character.
fn decode(byte: u8, code_page: u32) -> char {
    if byte < 0x80 {
        return char::from(byte);
    }
    match code_page {
        1251 if byte >= 0xC0 => char::from_u32(0x0410 + u32::from(byte - 0xC0)).unwrap_or('?'),
        1251 => CP1251[usize::from(byte - 0x80)],
        _ if byte < 0xA0 => CP1252[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// What is known inside one group; a closing brace brings the outer state back.
#[derive(Clone, Copy)]
struct State {
    skip: bool,
    /// How many characters after `\uN` repeat it for old readers.
    fallback: usize,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    out: String,
    code_page: u32,
    /// Fallback characters still to be dropped after a `\uN`.
    pending: usize,
    /// The first half of a character outside the basic plane, written as two `\uN`.
    high: Option<u16>,
}

impl Reader<'_> {
    fn push(&mut self, state: State, ch: char) {
        if state.skip {
            return;
        }
        if self.pending > 0 {
            self.pending -= 1;
            return;
        }
        self.out.push(ch);
    }

    /// Reads the letters of a control word and its number, if it has one.
    fn word(&mut self) -> (&str, Option<i32>) {
        let start = self.at;
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_alphabetic) {
            self.at += 1;
        }
        let name = std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or_default();
        let number_start = self.at;
        if self.bytes.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        let number = std::str::from_utf8(&self.bytes[number_start..self.at])
            .ok()
            .and_then(|digits| digits.parse::<i32>().ok());
        if number.is_none() {
            self.at = number_start;
        }
        // One space after a control word belongs to it.
        if self.bytes.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
        (name, number)
    }

    fn unicode(&mut self, state: State, number: i32) {
        // Values above 32767 are written as negative numbers.
        let unit = number as u16;
        let ch = match (self.high.take(), unit) {
            (Some(high), 0xDC00..=0xDFFF) => {
                char::decode_utf16([high, unit]).next().and_then(Result::ok)
            }
            (_, 0xD800..=0xDBFF) => {
                self.high = Some(unit);
                None
            }
            _ => char::from_u32(u32::from(unit)),
        };
        if !state.skip {
            if let Some(ch) = ch {
                self.out.push(ch);
            }
            self.pending = state.fallback;
        }
    }
}

/// The text of an RTF document. Bytes that are not RTF give an empty string.
pub fn to_text(bytes: &[u8]) -> String {
    if !bytes.starts_with(b"{\\rtf") {
        return String::new();
    }
    let mut reader = Reader {
        bytes,
        at: 0,
        out: String::new(),
        code_page: 1252,
        pending: 0,
        high: None,
    };
    let mut state = State {
        skip: false,
        fallback: 1,
    };
    let mut stack: Vec<State> = Vec::new();
    while let Some(&byte) = reader.bytes.get(reader.at) {
        reader.at += 1;
        match byte {
            b'{' => {
                if stack.len() >= MAX_DEPTH {
                    break;
                }
                stack.push(state);
            }
            b'}' => {
                let Some(outer) = stack.pop() else {
                    break;
                };
                state = outer;
            }
            b'\\' => {
                let Some(&next) = reader.bytes.get(reader.at) else {
                    break;
                };
                if next.is_ascii_alphabetic() {
                    let (name, number) = reader.word();
                    let name = name.to_owned();
                    match name.as_str() {
                        "par" | "line" | "row" | "sect" | "page" => reader.push(state, '\n'),
                        "tab" | "cell" => reader.push(state, '\t'),
                        "emdash" => reader.push(state, '—'),
                        "endash" => reader.push(state, '–'),
                        "lquote" => reader.push(state, '‘'),
                        "rquote" => reader.push(state, '’'),
                        "ldblquote" => reader.push(state, '“'),
                        "rdblquote" => reader.push(state, '”'),
                        "bullet" => reader.push(state, '•'),
                        "u" => {
                            if let Some(number) = number {
                                reader.unicode(state, number);
                            }
                        }
                        "uc" => state.fallback = number.unwrap_or(1).clamp(0, 16) as usize,
                        "ansicpg" => reader.code_page = number.unwrap_or(1252).unsigned_abs(),
                        "bin" => {
                            // Raw bytes follow: they are not text and may hold braces.
                            let length = number.unwrap_or(0).max(0) as usize;
                            reader.at = reader.at.saturating_add(length).min(reader.bytes.len());
                        }
                        other if SKIPPED.contains(&other) => state.skip = true,
                        _ => {}
                    }
                } else {
                    reader.at += 1;
                    match next {
                        b'\'' => {
                            let hex = reader.bytes.get(reader.at..reader.at + 2);
                            let value = hex
                                .and_then(|hex| std::str::from_utf8(hex).ok())
                                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                            if let Some(value) = value {
                                reader.at += 2;
                                let ch = decode(value, reader.code_page);
                                reader.push(state, ch);
                            }
                        }
                        // A destination a reader may ignore when it does not know it.
                        b'*' => state.skip = true,
                        b'~' => reader.push(state, ' '),
                        b'_' => reader.push(state, '-'),
                        b'\\' | b'{' | b'}' => reader.push(state, char::from(next)),
                        b'\n' | b'\r' => reader.push(state, '\n'),
                        _ => {}
                    }
                }
            }
            // Line ends of the file itself mean nothing.
            b'\r' | b'\n' => {}
            other => {
                let ch = decode(other, reader.code_page);
                reader.push(state, ch);
            }
        }
    }
    reader.out.trim_end_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_of_a_document_is_kept_and_its_tables_are_not() {
        let rtf =
            br"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0 Calibri;}}{\colortbl;\red0\green0\blue0;}
{\*\generator Riched20}\pard\f0\fs22 Hello, \b world\b0 !\par
Second\tab line\par
}";
        assert_eq!(to_text(rtf), "Hello, world!\nSecond\tline");
    }

    #[test]
    fn letters_outside_ascii_come_through_every_way_of_writing_them() {
        // Unicode with a fallback character, then the same letters in the code page.
        let rtf = br"{\rtf1\ansi\ansicpg1251 \u1055?\u1088?\u1080?\'e2\'e5\'f2 \'a8\'b8}";
        assert_eq!(to_text(rtf), "Привет Ёё");
        let west = br"{\rtf1\ansi caf\'e9 \'80 \u8364?}";
        assert_eq!(to_text(west), "café € €");
        // No fallback characters at all, and two of them.
        assert_eq!(to_text(br"{\rtf1\uc0\u1071 x}"), "Яx");
        assert_eq!(to_text(br"{\rtf1\uc2\u1071 ??x}"), "Яx");
        // A character outside the basic plane is two units.
        assert_eq!(to_text(br"{\rtf1 \u-10179?\u-8704?}"), "😀");
    }

    #[test]
    fn escaped_characters_and_special_words() {
        assert_eq!(to_text(br"{\rtf1 a\{b\}c\\d\~e\_f}"), "a{b}c\\d e-f");
        assert_eq!(
            to_text(br"{\rtf1 \ldblquote q\rdblquote  \emdash  \bullet}"),
            "“q” — •"
        );
    }

    #[test]
    fn pictures_and_raw_bytes_are_left_out() {
        let rtf = b"{\\rtf1 before{\\pict\\wmetafile8 0100090000}{\\bin4 }{}{after}";
        assert_eq!(to_text(rtf), "beforeafter");
    }

    #[test]
    fn what_is_not_rtf_gives_nothing_and_broken_rtf_does_not_break_the_reader() {
        assert_eq!(to_text(b"plain text"), "");
        assert_eq!(to_text(b""), "");
        for rtf in [
            &b"{\\rtf1"[..],
            b"{\\rtf1 \\",
            b"{\\rtf1 \\'",
            b"{\\rtf1 \\'z",
            b"{\\rtf1 \\u",
            b"{\\rtf1 \\u-",
            b"{\\rtf1 \\bin999999999 x}",
            b"{\\rtf1 }}}}",
            b"{\\rtf1 \\u55357 alone}",
        ] {
            let _ = to_text(rtf);
        }
        let deep = format!("{{\\rtf1 {}x", "{".repeat(10_000));
        let _ = to_text(deep.as_bytes());
    }
}
