//! Readers and writers of the formats that travel through the clipboard and
//! through exported files. They take bytes or text and give bytes or text:
//! whatever the input is, they must not panic, and the fuzz targets hold them to it.

pub mod cf_html;
pub mod csv;
pub mod hdrop;
pub mod html;
pub mod rtf;

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Bytes that look like the start of a real block, so that the readers
    /// get past their first check, followed by anything.
    fn block(start: &'static [u8]) -> impl Strategy<Value = Vec<u8>> {
        prop::collection::vec(any::<u8>(), 0..512).prop_map(move |tail| {
            let mut bytes = start.to_vec();
            bytes.extend(tail);
            bytes
        })
    }

    /// Markup made of the pieces the readers tell apart.
    fn markup() -> impl Strategy<Value = String> {
        let piece = prop_oneof![
            Just("<"),
            Just(">"),
            Just("</"),
            Just("/>"),
            Just("<p>"),
            Just("</p>"),
            Just("<b>"),
            Just("<a href=\""),
            Just("<ul><li>"),
            Just("<pre>"),
            Just("<script>"),
            Just("</script>"),
            Just("<!--"),
            Just("-->"),
            Just("&"),
            Just("&amp;"),
            Just("&#"),
            Just("&#x"),
            Just("&#99999999999;"),
            Just(";"),
            Just("\""),
            Just("'"),
            Just("="),
            Just(" "),
            Just("\n"),
            Just("text"),
            Just("я"),
            Just("😀"),
        ];
        prop::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
    }

    proptest! {
        /// Whatever a program put on the clipboard as HTML, a fragment comes
        /// out of it.
        #[test]
        fn any_bytes_are_read_as_an_html_block(
            bytes in prop_oneof![
                block(b""),
                block(b"Version:0.9\r\nStartHTML:0000000050\r\nEndHTML:9\r\nStartFragment:"),
                block(b"StartFragment:3\r\nEndFragment:400\r\n<!--StartFragment-->"),
            ],
        ) {
            let _ = cf_html::fragment(&bytes);
        }

        /// A fragment that is wrapped comes back as it was.
        #[test]
        fn a_wrapped_fragment_comes_back(fragment in "[^\0]*") {
            let block = cf_html::wrap(&fragment);
            let without_marks = fragment
                .replace("<!--StartFragment-->", "")
                .replace("<!--EndFragment-->", "");
            prop_assert_eq!(cf_html::fragment(block.as_bytes()), without_marks.trim());
        }

        /// A broken list of files is not read, and never brings the reader down.
        #[test]
        fn any_bytes_are_read_as_a_file_list(
            bytes in prop_oneof![
                block(b""),
                block(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]),
                block(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            ],
        ) {
            if let Some(files) = hdrop::parse(&bytes) {
                prop_assert!(!files.is_empty());
                prop_assert!(files.iter().all(|name| !name.is_empty()));
            }
        }

        /// The names of files survive the way to the clipboard and back.
        #[test]
        fn a_file_list_comes_back(files in prop::collection::vec("[^\0]{1,40}", 1..6)) {
            prop_assert_eq!(hdrop::parse(&hdrop::build(&files)), Some(files));
        }

        /// Whatever a program put on the clipboard as RTF, text comes out of it.
        #[test]
        fn any_bytes_are_read_as_rtf(
            bytes in prop_oneof![
                block(b""),
                block(b"{\\rtf1\\ansi "),
                block(b"{\\rtf1{\\fonttbl{\\f0 Arial;}}\\u1103?\\'ff\\bin5 "),
            ],
        ) {
            let _ = rtf::to_text(&bytes);
        }

        /// Markup of any shape is turned into text and into Markdown.
        #[test]
        fn any_markup_is_read(html in prop_oneof![markup(), any::<String>()]) {
            let _ = html::to_text(&html);
            let _ = html::to_markdown(&html);
            let _ = html::unescape(&html);
        }

        /// Text that is turned into markup reads back as the same text.
        #[test]
        fn text_survives_being_markup(words in prop::collection::vec("[^\\s\\p{Cc}]{1,8}", 0..8)) {
            // Runs of white space are one space in markup, so the words are
            // what has to survive.
            let text = words.join(" ");
            prop_assert_eq!(html::to_text(&html::from_text(&text)), text);
        }

        /// Any text is read as a table, and a table that is written is read
        /// back as it was.
        #[test]
        fn any_text_is_read_as_csv(text in any::<String>()) {
            let _ = csv::parse(&text);
        }

        #[test]
        fn a_written_table_comes_back(
            rows in prop::collection::vec(prop::collection::vec("[^\u{feff}]{0,12}", 1..5), 1..6),
        ) {
            let mut written = String::new();
            for row in &rows {
                let fields: Vec<&str> = row.iter().map(String::as_str).collect();
                csv::write_row(&mut written, &fields);
            }
            // A row of one empty field is written as an empty line, which
            // is not a row.
            let expected: Vec<Vec<String>> = rows
                .into_iter()
                .filter(|row| row.len() > 1 || !row[0].is_empty())
                .collect();
            prop_assert_eq!(csv::parse(&written), expected);
        }
    }
}
