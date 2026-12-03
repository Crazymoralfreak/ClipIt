//! `clipit snippets`: the library of texts with variables.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use clipit_core::{Error, Result, Snippet};
use clipit_engine::history::now_ms;
use clipit_engine::snippets;

use crate::args::{Args, Spec};
use crate::{print_json, text_or_input, Console};

const HELP: &str = "\
ClipIt snippets: texts kept to be pasted again

Usage: clipit snippets [command] [arguments] [options]

Commands:
  list                    List the snippets (the default)
  show <snippet>          Print a snippet as it is kept
  add <name> [text]       Add a snippet; without text, reads standard input
  delete <snippet>        Delete a snippet
  render <snippet>        Print a snippet with its variables filled in
  copy <snippet>          Put a filled-in snippet on the clipboard
  export <file>           Write every snippet to a JSON file
  import <file>           Take snippets in from such a file
  help                    Show this text

A snippet is named by its number or by its name.

Variables: {date} {time} {datetime} (a format may follow: {date:%d.%m.%Y}),
{clipboard}, {uuid}, {cursor}, and any {name} or {name=default} of your own.

Options:
  --json                  Print the result as JSON
  --tag <name>            list: only snippets with this tag
  --tags <names>          add: tags, through commas
  --set <name=value>      render, copy: the value of a variable; may repeat
";

/// The snippet a command names: by number, or by name without regard to case.
fn find(console: &Console, wanted: &str) -> Result<Snippet> {
    let store = console.engine.history.store();
    if let Ok(id) = wanted.parse::<i64>() {
        if let Some(snippet) = store.snippet(id)? {
            return Ok(snippet);
        }
    }
    let lowered = wanted.to_lowercase();
    store
        .snippets()?
        .into_iter()
        .find(|snippet| snippet.name.to_lowercase() == lowered)
        .ok_or_else(|| Error::new("notFound").with("snippet", wanted))
}

/// The answers given with `--set name=value`.
fn values(args: &Args) -> Result<BTreeMap<String, String>> {
    args.options_all("set")
        .map(|pair| {
            pair.split_once('=')
                .map(|(name, value)| (name.trim().to_owned(), value.to_owned()))
                .ok_or_else(|| {
                    Error::new("badValue")
                        .with("option", "set")
                        .with("value", pair)
                })
        })
        .collect()
}

pub(crate) fn run(words: &[String], console: &mut Console) -> Result<()> {
    // `clipit snippets --json` lists, as `clipit snippets list --json` does.
    let (command, rest) = match words.first() {
        Some(word) if !word.starts_with("--") => (word.as_str(), &words[1..]),
        _ => ("list", words),
    };
    let spec = match command {
        "help" => Spec {
            flags: &[],
            options: &[],
            plain: (0, 0),
        },
        "list" => Spec {
            flags: &["json"],
            options: &["tag"],
            plain: (0, 0),
        },
        "show" | "delete" | "export" | "import" => Spec {
            flags: &["json"],
            options: &[],
            plain: (1, 1),
        },
        "add" => Spec {
            flags: &["json"],
            options: &["tags"],
            plain: (1, 2),
        },
        "render" | "copy" => Spec {
            flags: &["json"],
            options: &["set"],
            plain: (1, 1),
        },
        _ => {
            return Err(Error::new("unknownCommand").with("command", format!("snippets {command}")))
        }
    };
    let args = Args::parse(rest, &spec)?;
    let json = args.flag("json");
    let engine = console.engine;
    let store = engine.history.store();

    match command {
        "help" => console.out.write_all(HELP.as_bytes())?,
        "list" => {
            let tag = args.option("tag").map(str::to_lowercase);
            let found: Vec<Snippet> = store
                .snippets()?
                .into_iter()
                .filter(|snippet| {
                    tag.as_ref().is_none_or(|tag| {
                        snippet.tags.iter().any(|name| &name.to_lowercase() == tag)
                    })
                })
                .collect();
            if json {
                print_json(console.out, &found)?;
            } else {
                for snippet in found {
                    writeln!(console.out, "{:>6}  {}", snippet.id, snippet.name)?;
                }
            }
        }
        "show" => {
            let snippet = find(console, &args.plain[0])?;
            if json {
                print_json(console.out, &snippet)?;
            } else {
                writeln!(console.out, "{}", snippet.body)?;
            }
        }
        "add" => {
            let body = text_or_input(console, args.plain.get(1))?;
            let tags: Vec<String> = args
                .option("tags")
                .into_iter()
                .flat_map(|names| names.split(','))
                .map(str::to_owned)
                .collect();
            let snippet = store.save_snippet(None, &args.plain[0], &body, &tags, now_ms())?;
            if json {
                print_json(console.out, &snippet)?;
            } else {
                writeln!(console.out, "added {}", snippet.id)?;
            }
        }
        "delete" => {
            let snippet = find(console, &args.plain[0])?;
            store.delete_snippet(snippet.id)?;
            if json {
                print_json(console.out, &serde_json::json!({ "deleted": snippet.id }))?;
            } else {
                writeln!(console.out, "deleted {}", snippet.id)?;
            }
        }
        "render" | "copy" => {
            let values = values(&args)?;
            let snippet = find(console, &args.plain[0])?;
            // What is on the clipboard now is what `{clipboard}` stands for.
            let copied = console.clipboard.read()?.map_or_default(|clip| clip.text);
            let rendered = snippets::fill(store, snippet.id, &copied, values)?;
            if command == "copy" {
                console.clipboard.write_text(&rendered.text)?;
            }
            if json {
                print_json(console.out, &rendered)?;
            } else if command == "copy" {
                writeln!(console.out, "copied {}", snippet.id)?;
            } else {
                writeln!(console.out, "{}", rendered.text)?;
            }
        }
        "export" => {
            let text = snippets::export(store)?;
            fs::write(Path::new(&args.plain[0]), text)?;
            let count = store.snippets()?.len();
            if json {
                print_json(console.out, &serde_json::json!({ "exported": count }))?;
            } else {
                writeln!(console.out, "exported {count} snippets")?;
            }
        }
        "import" => {
            let text = fs::read_to_string(Path::new(&args.plain[0]))?;
            let imported = snippets::import(store, &text)?;
            if json {
                print_json(console.out, &imported)?;
            } else {
                writeln!(
                    console.out,
                    "added {} snippets, skipped {}",
                    imported.added, imported.skipped
                )?;
            }
        }
        _ => unreachable!("the command was checked when its options were chosen"),
    }
    Ok(())
}
