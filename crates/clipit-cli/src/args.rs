//! The words after the command: switches, options with a value and plain
//! arguments. Every command names what it accepts, and anything else is an
//! error instead of being ignored.

use clipit_core::{Error, Result};

/// What a command accepts.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Switches without a value, such as `--json`.
    pub flags: &'static [&'static str],
    /// Options followed by a value: `--limit 20` or `--limit=20`.
    pub options: &'static [&'static str],
    /// The fewest and the most plain arguments.
    pub plain: (usize, usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    flags: Vec<String>,
    options: Vec<(String, String)>,
    pub plain: Vec<String>,
}

impl Args {
    pub fn parse(words: &[String], spec: &Spec) -> Result<Self> {
        let mut args = Self::default();
        let mut words = words.iter();
        let mut only_plain = false;
        while let Some(word) = words.next() {
            let Some(name) = word.strip_prefix("--").filter(|_| !only_plain) else {
                args.plain.push(word.clone());
                continue;
            };
            // Everything after a bare `--` is an argument, even with dashes.
            if name.is_empty() {
                only_plain = true;
                continue;
            }
            let (name, attached) = match name.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (name, None),
            };
            if spec.flags.contains(&name) {
                if attached.is_some() {
                    return Err(Error::new("unexpectedValue").with("option", word));
                }
                args.flags.push(name.to_owned());
            } else if spec.options.contains(&name) {
                let value = match attached {
                    Some(value) => value.to_owned(),
                    None => words
                        .next()
                        .cloned()
                        .ok_or_else(|| Error::new("missingValue").with("option", word))?,
                };
                args.options.push((name.to_owned(), value));
            } else {
                return Err(Error::new("unknownOption").with("option", word));
            }
        }
        let (fewest, most) = spec.plain;
        if args.plain.len() < fewest {
            return Err(Error::new("missingArgument"));
        }
        if args.plain.len() > most {
            return Err(Error::new("unexpectedArgument").with("argument", &args.plain[most]));
        }
        Ok(args)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }

    /// The value of an option; the last one wins when it is given twice.
    pub fn option(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .rev()
            .find(|(option, _)| option == name)
            .map(|(_, value)| value.as_str())
    }

    /// Every value of an option that may be given several times, in order.
    pub fn options_all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.options
            .iter()
            .filter(move |(option, _)| option == name)
            .map(|(_, value)| value.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: Spec = Spec {
        flags: &["json"],
        options: &["limit"],
        plain: (1, 2),
    };

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn switches_options_and_arguments_are_told_apart() {
        let args = Args::parse(&words("first --json --limit 5 second"), &SPEC).unwrap();
        assert!(args.flag("json"));
        assert_eq!(args.option("limit"), Some("5"));
        assert_eq!(args.plain, ["first", "second"]);
        assert!(!args.flag("limit"));
        assert_eq!(args.option("json"), None);
    }

    #[test]
    fn a_value_may_be_attached_and_the_last_one_wins() {
        let args = Args::parse(&words("a --limit=5 --limit 7"), &SPEC).unwrap();
        assert_eq!(args.option("limit"), Some("7"));
        assert_eq!(args.options_all("limit").collect::<Vec<_>>(), ["5", "7"]);
        assert_eq!(args.options_all("json").count(), 0);
    }

    #[test]
    fn two_dashes_end_the_options() {
        let args = Args::parse(&words("-- --json"), &SPEC).unwrap();
        assert!(!args.flag("json"));
        assert_eq!(args.plain, ["--json"]);
    }

    #[test]
    fn what_a_command_does_not_accept_is_an_error() {
        let code = |text: &str| Args::parse(&words(text), &SPEC).unwrap_err().code;
        assert_eq!(code("a --unknown"), "unknownOption");
        assert_eq!(code("a --limit"), "missingValue");
        assert_eq!(code("a --json=yes"), "unexpectedValue");
        assert_eq!(code("--json"), "missingArgument");
        assert_eq!(code("a b c"), "unexpectedArgument");
    }
}
