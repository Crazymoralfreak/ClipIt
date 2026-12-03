//! Comma-separated values as spreadsheets read and write them (RFC 4180):
//! fields with a comma, a quote or a line end are quoted, a quote inside is doubled.

/// Adds one row to `out`, ending it with CRLF.
pub fn write_row(out: &mut String, fields: &[&str]) {
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        if field.contains([',', '"', '\n', '\r']) || field.starts_with(' ') || field.ends_with(' ')
        {
            out.push('"');
            out.push_str(&field.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    out.push_str("\r\n");
}

/// The rows of a CSV text. A mark of the byte order at the start is skipped,
/// both kinds of line end are understood, an empty last line is not a row.
pub fn parse(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    // A quoted empty field is a field: `""` on a line of its own is a row.
    let mut touched = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => {
                quoted = true;
                touched = true;
            }
            ',' => {
                row.push(std::mem::take(&mut field));
                touched = true;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                if touched || !field.is_empty() {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                touched = false;
            }
            other => field.push(other),
        }
    }
    if touched || !field.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(rows: &[&[&str]]) -> String {
        let mut out = String::new();
        for row in rows {
            write_row(&mut out, row);
        }
        out
    }

    #[test]
    fn only_fields_that_need_quotes_get_them() {
        assert_eq!(
            written(&[&["plain", "a,b", "say \"hi\"", "two\nlines", " padded "]]),
            "plain,\"a,b\",\"say \"\"hi\"\"\",\"two\nlines\",\" padded \"\r\n"
        );
    }

    #[test]
    fn what_is_written_is_read_back() {
        let rows: &[&[&str]] = &[
            &["id", "text"],
            &["1", "a,b"],
            &["2", "line one\r\nline two"],
            &["3", "\"quoted\""],
            &["4", ""],
            &["", ""],
        ];
        let parsed = parse(&written(rows));
        let expected: Vec<Vec<String>> = rows
            .iter()
            .map(|row| row.iter().map(|field| (*field).to_owned()).collect())
            .collect();
        assert_eq!(parsed, expected);
    }

    #[test]
    fn files_of_other_programs_are_read() {
        assert_eq!(
            parse("\u{feff}a,b\nc,d\n"),
            vec![vec!["a", "b"], vec!["c", "d"]]
        );
        assert_eq!(parse("a\rb"), vec![vec!["a"], vec!["b"]]);
        assert_eq!(parse("a,\"b"), vec![vec!["a", "b"]]);
        assert_eq!(parse("\"\"\n"), vec![vec![""]]);
        assert_eq!(parse("\n\n"), Vec::<Vec<String>>::new());
        assert_eq!(parse(""), Vec::<Vec<String>>::new());
    }
}
