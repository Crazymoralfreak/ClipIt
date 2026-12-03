//! Content-kind detection for a single trimmed string.

use clipit_core::ContentKind;
use regex::Regex;
use std::sync::OnceLock;

fn color_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r"(?ix)^(?:
                \#(?:[0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})
              | rgba?\([^)]*\)
              | hsla?\([^)]*\)
            )$",
        )
        .expect("color pattern")
    })
}

fn link_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?i)^https?://\S+$").expect("link pattern"))
}

fn email_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?i)^[a-z0-9._%+\-]+@[a-z0-9.\-]+\.[a-z]{2,}$").expect("email pattern")
    })
}

fn windows_path_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?i)^(?:[a-z]:\\|\\\\[^\\/]+\\[^\\/]+)\\?(?:[^<>:|?*]*)$")
            .expect("windows path pattern")
    })
}

fn unix_path_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"^/(?:[^/]+/)*[^/]+$").expect("unix path pattern"))
}

/// Kind and optional language for a trimmed string.
pub fn detect_kind(text: &str) -> (ContentKind, String) {
    if text.is_empty() {
        return (ContentKind::Text, String::new());
    }
    if color_re().is_match(text) {
        return (ContentKind::Color, String::new());
    }
    if link_re().is_match(text) {
        return (ContentKind::Link, String::new());
    }
    if email_re().is_match(text) {
        return (ContentKind::Email, String::new());
    }
    if windows_path_re().is_match(text) || (text.starts_with('/') && unix_path_re().is_match(text))
    {
        return (ContentKind::Path, String::new());
    }
    if let Some(language) = detect_code(text) {
        return (ContentKind::Code, language);
    }
    (ContentKind::Text, String::new())
}

fn detect_code(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let multi = lines.len() >= 2;
    let has_braces = text.contains('{') && text.contains('}');
    let has_semicolons = text.matches(';').count() >= 2;
    let shebang = text.starts_with("#!");
    let keyword = [
        ("fn ", "rust"),
        ("def ", "python"),
        ("function ", "js"),
        ("const ", "js"),
        ("let ", "js"),
        ("class ", ""),
        ("import ", ""),
        ("#include", "c"),
        ("package ", "go"),
        ("SELECT ", "sql"),
        ("select ", "sql"),
        ("CREATE TABLE", "sql"),
        ("<?xml", "xml"),
        ("<!DOCTYPE html", "html"),
        ("<html", "html"),
    ]
    .iter()
    .find(|(needle, _)| text.contains(needle));

    if !(shebang || (multi && (has_braces || has_semicolons || keyword.is_some()))) {
        let trimmed = text.trim();
        if ((trimmed.starts_with('{') && trimmed.ends_with('}'))
            || (trimmed.starts_with('[') && trimmed.ends_with(']')))
            && serde_json_looks_like(trimmed)
        {
            return Some(String::from("json"));
        }
        return None;
    }

    if let Some((_, lang)) = keyword {
        if !lang.is_empty() {
            return Some((*lang).to_owned());
        }
    }
    Some(guess_language(text))
}

fn serde_json_looks_like(text: &str) -> bool {
    let mut depth = 0_i32;
    let mut in_string = false;
    let mut escape = false;
    for ch in text.chars() {
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0 && (text.contains(':') || text.starts_with('['))
}

fn guess_language(text: &str) -> String {
    if text.contains("fn ") && text.contains("let ") {
        return String::from("rust");
    }
    if text.contains("def ") || text.contains("self.") {
        return String::from("python");
    }
    if text.contains("console.log") || text.contains("=>") {
        return String::from("js");
    }
    if text.contains("#include") {
        return String::from("c");
    }
    if text.contains("package ") && text.contains("func ") {
        return String::from("go");
    }
    if text.to_ascii_uppercase().contains("SELECT ") {
        return String::from("sql");
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_links_emails_paths() {
        assert_eq!(detect_kind("#abc").0, ContentKind::Color);
        assert_eq!(detect_kind("#0f8a6c").0, ContentKind::Color);
        assert_eq!(detect_kind("rgb(1, 2, 3)").0, ContentKind::Color);
        assert_eq!(detect_kind("https://a.b/c").0, ContentKind::Link);
        assert_eq!(detect_kind("me@host.org").0, ContentKind::Email);
        assert_eq!(detect_kind(r"D:\a\b.txt").0, ContentKind::Path);
        assert_eq!(detect_kind(r"\\server\share\f").0, ContentKind::Path);
        assert_eq!(detect_kind("/usr/local/bin/x").0, ContentKind::Path);
    }
}
