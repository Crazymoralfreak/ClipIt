//! `HTML Format` of the Windows clipboard.
//!
//! The format is a short header of `Name:Value` lines with byte offsets,
//! followed by an HTML document in which comments mark the copied fragment:
//!
//! ```text
//! Version:0.9
//! StartHTML:0000000105
//! EndHTML:0000000170
//! StartFragment:0000000141
//! EndFragment:0000000154
//! <html><body>
//! <!--StartFragment--><b>copied</b><!--EndFragment-->
//! </body></html>
//! ```
//!
//! ClipIt keeps only the fragment and builds the header again when it writes.

const START_MARK: &str = "<!--StartFragment-->";
const END_MARK: &str = "<!--EndFragment-->";
const PREFIX: &str = "<html><body>\r\n";
const SUFFIX: &str = "\r\n</body></html>";
/// A header never needs more: five short lines and an optional address.
const HEADER_LIMIT: usize = 4096;

/// The offsets a header names. Programs write them with or without padding.
#[derive(Default)]
struct Header {
    start_html: Option<usize>,
    end_html: Option<usize>,
    start_fragment: Option<usize>,
    end_fragment: Option<usize>,
}

fn header(bytes: &[u8]) -> Header {
    let mut found = Header::default();
    let head = &bytes[..bytes.len().min(HEADER_LIMIT)];
    for line in head.split(|byte| *byte == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else {
            break;
        };
        let line = line.trim();
        let Some((name, value)) = line.split_once(':') else {
            // The first line that is not `Name:Value` is the document.
            break;
        };
        if name.contains('<') {
            break;
        }
        let number = value.trim().parse::<usize>().ok();
        match name {
            "StartHTML" => found.start_html = number,
            "EndHTML" => found.end_html = number,
            "StartFragment" => found.start_fragment = number,
            "EndFragment" => found.end_fragment = number,
            _ => {}
        }
    }
    found
}

fn slice(bytes: &[u8], start: Option<usize>, end: Option<usize>) -> Option<&[u8]> {
    let (start, end) = (start?, end?);
    if start <= end && end <= bytes.len() {
        Some(&bytes[start..end])
    } else {
        None
    }
}

fn find(bytes: &[u8], needle: &str) -> Option<usize> {
    bytes
        .windows(needle.len())
        .position(|window| window == needle.as_bytes())
}

/// The copied fragment of a clipboard `HTML Format` block, without the header
/// and the wrapping document. Bytes that are not a header are taken as HTML.
pub fn fragment(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    let bytes = &bytes[..end];
    let named = header(bytes);
    let cut = slice(bytes, named.start_fragment, named.end_fragment)
        .or_else(|| {
            // Some programs write wrong offsets but still mark the fragment.
            let start = find(bytes, START_MARK)? + START_MARK.len();
            let length = find(&bytes[start..], END_MARK)?;
            Some(&bytes[start..start + length])
        })
        .or_else(|| slice(bytes, named.start_html, named.end_html))
        .unwrap_or(bytes);
    let text = String::from_utf8_lossy(cut);
    // Offsets that include the marks themselves are common enough.
    text.replace(START_MARK, "")
        .replace(END_MARK, "")
        .trim()
        .to_owned()
}

/// A clipboard `HTML Format` block that holds `fragment`.
pub fn wrap(fragment: &str) -> String {
    // The header has a fixed width, so the offsets are known before it is written.
    let header_length = "Version:0.9\r\n".len()
        + "StartHTML:0000000000\r\n".len()
        + "EndHTML:0000000000\r\n".len()
        + "StartFragment:0000000000\r\n".len()
        + "EndFragment:0000000000\r\n".len();
    let start_html = header_length;
    let start_fragment = start_html + PREFIX.len() + START_MARK.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + END_MARK.len() + SUFFIX.len();
    format!(
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\n\
         StartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n\
         {PREFIX}{START_MARK}{fragment}{END_MARK}{SUFFIX}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wrapped_comes_back() {
        for html in ["<b>bold</b>", "", "Привет, <i>мир</i>", "a\r\nb"] {
            let block = wrap(html);
            assert_eq!(fragment(block.as_bytes()), html.trim(), "{block}");
        }
    }

    #[test]
    fn the_offsets_of_a_written_block_point_at_the_fragment() {
        let block = wrap("<p>я</p>");
        let named = header(block.as_bytes());
        let cut = slice(block.as_bytes(), named.start_fragment, named.end_fragment).unwrap();
        assert_eq!(cut, "<p>я</p>".as_bytes());
        assert_eq!(named.end_html, Some(block.len()));
        assert!(block[named.start_html.unwrap()..].starts_with("<html>"));
    }

    #[test]
    fn a_block_of_a_browser_gives_its_fragment() {
        let block = "Version:0.9\r\nStartHTML:0000000105\r\nEndHTML:0000000197\r\n\
                     StartFragment:0000000141\r\nEndFragment:0000000161\r\n\
                     <html>\r\n<body>\r\n<!--StartFragment--><a href=\"x\">link</a><!--EndFragment-->\r\n</body>\r\n</html>";
        assert_eq!(fragment(block.as_bytes()), "<a href=\"x\">link</a>");
    }

    #[test]
    fn wrong_offsets_fall_back_to_the_marks_and_then_to_the_whole_text() {
        let marked = "Version:1.0\r\nStartFragment:9999\r\nEndFragment:10\r\n\
                      <html><!--StartFragment-->kept<!--EndFragment--></html>";
        assert_eq!(fragment(marked.as_bytes()), "kept");
        assert_eq!(fragment(b"<p>just html</p>\0garbage"), "<p>just html</p>");
        assert_eq!(fragment(b""), "");
        // An offset in the middle of a character must not panic.
        let odd = "StartFragment:1\r\nEndFragment:40\r\nяяяяяяяяяяяя";
        let _ = fragment(odd.as_bytes());
    }
}
