//! Text transformations the user writes in Lua 5.4.
//!
//! A script gets the text in the global `text` and returns the new text:
//!
//! ```lua
//! return text:upper():gsub("%s+", " ")
//! ```
//!
//! A script is somebody's code run on whatever was copied, so it gets
//! nothing but the text: the libraries for strings, tables, numbers and
//! UTF-8, without files, the system, other modules or the loading of code.
//! It may use only so much memory and time; a script that goes over either
//! is stopped and reported.

mod patterns;

use std::rc::Rc;
use std::time::{Duration, Instant};

use clipit_core::{Error, Result};
use mlua::prelude::LuaChunkMode as ChunkMode;
use mlua::{
    Function, HookTriggers, Lua, LuaOptions, LuaString, MultiValue, StdLib, Table, Value, VmState,
};

use self::patterns::{anchored, has_specials, match_at, plain_find, Budget, Capture, Fail, Found};

/// What a script may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub memory_bytes: usize,
    pub time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_bytes: 16 * 1024 * 1024,
            time: Duration::from_millis(500),
        }
    }
}

/// How many instructions of a script run between two looks at the clock.
const INSTRUCTIONS_PER_LOOK: u32 = 1000;

/// The name of a script in the messages of Lua: `script:3: ...`.
const CHUNK_NAME: &str = "=script";

/// What the base library offers that reaches outside the script or loads code.
const FORBIDDEN: [&str; 7] = [
    "collectgarbage",
    "dofile",
    "load",
    "loadfile",
    "loadstring",
    "print",
    "require",
];

/// `pcall` and `xpcall` that do not catch the end of the time.
///
/// The error that stops a script is an error like any other, and a script
/// that calls its endless loop through `pcall` would catch it and go on
/// forever. These pass it on once the time is over; before that they are
/// what they are in Lua.
const GUARDED_CALLS: &str = r"
local spent = ...
local pcall, xpcall, error, pack, unpack = pcall, xpcall, error, table.pack, table.unpack
local function passed(results)
  if not results[1] and spent() then error(results[2], 0) end
  return unpack(results, 1, results.n)
end
_G.pcall = function(...) return passed(pack(pcall(...))) end
_G.xpcall = function(...) return passed(pack(xpcall(...))) end
";

/// Runs a script on a text and gives the text it returns.
pub fn run(source: &str, input: &str, limits: Limits) -> Result<String> {
    let budget = Rc::new(Budget::new(Instant::now() + limits.time));
    let returned = sandbox(&budget, limits.memory_bytes).and_then(|lua| {
        lua.globals().set("text", lua.create_string(input)?)?;
        let value: Value = lua
            .load(source)
            .set_name(CHUNK_NAME)
            .set_mode(ChunkMode::Text)
            .eval()?;
        match value {
            Value::String(text) => Ok(Some(text.to_string_lossy())),
            Value::Integer(_) | Value::Number(_) => {
                Ok(lua.coerce_string(value)?.map(|text| text.to_string_lossy()))
            }
            _ => Ok(None),
        }
    });
    match returned {
        Ok(Some(text)) => Ok(text),
        Ok(None) => Err(Error::new("scriptNoResult")),
        Err(error) => Err(failure(&error, &budget)),
    }
}

/// Whether a script can be read as Lua at all, without running it.
pub fn check(source: &str) -> Result<()> {
    let budget = Rc::new(Budget::new(Instant::now() + Limits::default().time));
    sandbox(&budget, Limits::default().memory_bytes)
        .and_then(|lua| {
            lua.load(source)
                .set_name(CHUNK_NAME)
                .set_mode(ChunkMode::Text)
                .into_function()
                .map(|_| ())
        })
        .map_err(|error| failure(&error, &budget))
}

/// A Lua with nothing in it a script could reach the computer through.
fn sandbox(budget: &Rc<Budget>, memory_bytes: usize) -> mlua::Result<Lua> {
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )?;
    let globals = lua.globals();
    for name in FORBIDDEN {
        globals.raw_set(name, Value::Nil)?;
    }
    let strings: Table = globals.get("string")?;
    // Compiled code can be made to crash the interpreter when loaded back.
    strings.raw_set("dump", Value::Nil)?;
    install_patterns(&lua, &strings, budget, memory_bytes)?;
    let clock = Rc::clone(budget);
    let spent = lua.create_function(move |_, ()| Ok(clock.spent()))?;
    lua.load(GUARDED_CALLS)
        .set_name("=sandbox")
        .call::<()>(spent)?;

    lua.set_memory_limit(memory_bytes)?;
    let clock = Rc::clone(budget);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(INSTRUCTIONS_PER_LOOK),
        move |_, _| {
            if clock.over() {
                Err(mlua::Error::runtime("time limit exceeded"))
            } else {
                Ok(VmState::Continue)
            }
        },
    )?;
    Ok(lua)
}

/// Puts the pattern functions of this module in place of the ones of Lua,
/// which cannot be stopped when the time is over.
fn install_patterns(
    lua: &Lua,
    strings: &Table,
    budget: &Rc<Budget>,
    memory_bytes: usize,
) -> mlua::Result<()> {
    let clock = Rc::clone(budget);
    strings.raw_set(
        "find",
        lua.create_function(
            move |lua,
                  (text, pattern, init, plain): (
                LuaString,
                LuaString,
                Option<i64>,
                Option<bool>,
            )| {
                find(
                    lua,
                    &clock,
                    &text,
                    &pattern,
                    init,
                    plain.unwrap_or(false),
                    true,
                )
            },
        )?,
    )?;
    let clock = Rc::clone(budget);
    strings.raw_set(
        "match",
        lua.create_function(
            move |lua, (text, pattern, init): (LuaString, LuaString, Option<i64>)| {
                find(lua, &clock, &text, &pattern, init, false, false)
            },
        )?,
    )?;
    let clock = Rc::clone(budget);
    strings.raw_set(
        "gmatch",
        lua.create_function(
            move |lua, (text, pattern, init): (LuaString, LuaString, Option<i64>)| {
                gmatch(lua, &clock, &text, &pattern, init)
            },
        )?,
    )?;
    let clock = Rc::clone(budget);
    strings.raw_set(
        "gsub",
        lua.create_function(
            move |lua, (text, pattern, replacement, max): (LuaString, LuaString, Value, Option<i64>)| {
                gsub(lua, &clock, memory_bytes, &text, &pattern, replacement, max)
            },
        )?,
    )
}

/// `string.find` and `string.match`: the first match at or after `init`.
/// `find` answers with the place of the match and its captures, `match` with
/// the captures or the whole match.
fn find(
    lua: &Lua,
    budget: &Budget,
    text: &LuaString,
    pattern: &LuaString,
    init: Option<i64>,
    plain: bool,
    places: bool,
) -> mlua::Result<MultiValue> {
    let text = text.as_bytes();
    let pattern = pattern.as_bytes();
    let nothing = || Ok(MultiValue::from_iter([Value::Nil]));
    let start = start_of(init.unwrap_or(1), text.len());
    if start > text.len() {
        return nothing();
    }
    if places && (plain || !has_specials(&pattern)) {
        return match plain_find(&text, &pattern, start) {
            Some(place) => Ok(MultiValue::from_iter([
                Value::Integer(place as i64 + 1),
                Value::Integer((place + pattern.len()) as i64),
            ])),
            None => nothing(),
        };
    }
    let (anchor, pattern) = anchored(&pattern);
    for at in start..=text.len() {
        if let Some(found) = match_at(&text, pattern, at, budget).map_err(lua_error)? {
            let mut values = Vec::new();
            if places {
                values.push(Value::Integer(at as i64 + 1));
                values.push(Value::Integer(found.end as i64));
                for capture in &found.captures {
                    values.push(value_of(lua, &text, *capture)?);
                }
            } else {
                values = captures_or_whole(lua, &text, at, &found)?;
            }
            return Ok(MultiValue::from_iter(values));
        }
        if anchor {
            break;
        }
    }
    nothing()
}

/// `string.gmatch`: a function that gives the next match every time it is called.
fn gmatch(
    lua: &Lua,
    budget: &Rc<Budget>,
    text: &LuaString,
    pattern: &LuaString,
    init: Option<i64>,
) -> mlua::Result<Function> {
    let text = text.as_bytes().to_vec();
    let pattern = pattern.as_bytes().to_vec();
    let budget = Rc::clone(budget);
    let mut at = start_of(init.unwrap_or(1), text.len());
    let mut last_end = None;
    lua.create_function_mut(move |lua, ()| {
        while at <= text.len() {
            let found = match_at(&text, &pattern, at, &budget).map_err(lua_error)?;
            if let Some(found) = found.filter(|found| Some(found.end) != last_end) {
                let values = captures_or_whole(lua, &text, at, &found)?;
                at = found.end;
                last_end = Some(found.end);
                return Ok(MultiValue::from_iter(values));
            }
            at += 1;
        }
        Ok(MultiValue::new())
    })
}

/// `string.gsub`: the text with every match replaced, and how many there were.
fn gsub(
    lua: &Lua,
    budget: &Budget,
    memory_bytes: usize,
    subject: &LuaString,
    pattern: &LuaString,
    replacement: Value,
    max: Option<i64>,
) -> mlua::Result<(Value, i64)> {
    let text = subject.as_bytes();
    let pattern = pattern.as_bytes();
    let (anchor, pattern) = anchored(&pattern);
    let max = max.unwrap_or(text.len() as i64 + 1);
    let replacement = match replacement {
        Value::Integer(_) | Value::Number(_) => lua
            .coerce_string(replacement)?
            .map_or(Value::Nil, Value::String),
        other => other,
    };
    if !matches!(
        replacement,
        Value::String(_) | Value::Function(_) | Value::Table(_)
    ) {
        return Err(mlua::Error::runtime(format!(
            "bad argument #3 to 'gsub' (string/function/table expected, got {})",
            replacement.type_name()
        )));
    }

    let mut out = Vec::new();
    let mut at = 0;
    let mut last_end = None;
    let mut count = 0;
    let mut changed = false;
    while count < max {
        let found = match_at(&text, pattern, at, budget).map_err(lua_error)?;
        if let Some(found) = found.filter(|found| Some(found.end) != last_end) {
            count += 1;
            changed |= replace(lua, &mut out, &text, at, &found, &replacement)?;
            at = found.end;
            last_end = Some(found.end);
        } else if let Some(byte) = text.get(at) {
            out.push(*byte);
            at += 1;
        } else {
            break;
        }
        // The result grows outside the memory Lua counts, so it is counted here.
        if out.len() > memory_bytes {
            return Err(mlua::Error::MemoryError(String::from("not enough memory")));
        }
        if anchor {
            break;
        }
    }
    if !changed {
        return Ok((Value::String(subject.clone()), count));
    }
    out.extend_from_slice(&text[at..]);
    Ok((Value::String(lua.create_string(&out)?), count))
}

/// Adds what one match is replaced with. The answer says whether that is
/// anything else than the match itself.
fn replace(
    lua: &Lua,
    out: &mut Vec<u8>,
    text: &[u8],
    start: usize,
    found: &Found,
    replacement: &Value,
) -> mlua::Result<bool> {
    let value = match replacement {
        Value::String(template) => {
            fill(out, &template.as_bytes(), text, start, found)?;
            return Ok(true);
        }
        Value::Function(function) => {
            let arguments = captures_or_whole(lua, text, start, found)?;
            function.call::<Value>(MultiValue::from_iter(arguments))?
        }
        Value::Table(table) => {
            let key = captures_or_whole(lua, text, start, found)?.swap_remove(0);
            table.get::<Value>(key)?
        }
        _ => Value::Nil,
    };
    match value {
        // Nothing to put in place of the match: the match stays.
        Value::Nil | Value::Boolean(false) => {
            out.extend_from_slice(&text[start..found.end]);
            Ok(false)
        }
        Value::String(put) => {
            out.extend_from_slice(&put.as_bytes());
            Ok(true)
        }
        Value::Integer(_) | Value::Number(_) => {
            if let Some(put) = lua.coerce_string(value)? {
                out.extend_from_slice(&put.as_bytes());
            }
            Ok(true)
        }
        other => Err(mlua::Error::runtime(format!(
            "invalid replacement value (a {})",
            other.type_name()
        ))),
    }
}

/// Writes a replacement text with `%0`..`%9` filled in from the match.
fn fill(
    out: &mut Vec<u8>,
    template: &[u8],
    text: &[u8],
    start: usize,
    found: &Found,
) -> mlua::Result<()> {
    let mut bytes = template.iter();
    while let Some(&byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        match bytes.next() {
            Some(b'%') => out.push(b'%'),
            Some(b'0') => out.extend_from_slice(&text[start..found.end]),
            Some(digit @ b'1'..=b'9') => {
                let index = usize::from(digit - b'1');
                match found.captures.get(index) {
                    Some(Capture::Text(from, to)) => out.extend_from_slice(&text[*from..*to]),
                    Some(Capture::Position(place)) => {
                        out.extend_from_slice(place.to_string().as_bytes());
                    }
                    Some(Capture::Unfinished) => return Err(unfinished()),
                    // Without captures the first one is the whole match.
                    None if index == 0 && found.captures.is_empty() => {
                        out.extend_from_slice(&text[start..found.end]);
                    }
                    None => {
                        return Err(mlua::Error::runtime(format!(
                            "invalid capture index %{} in replacement string",
                            index + 1
                        )));
                    }
                }
            }
            _ => {
                return Err(mlua::Error::runtime(
                    "invalid use of '%' in replacement string",
                ));
            }
        }
    }
    Ok(())
}

/// The captures of a match as values of Lua; the whole match when the
/// pattern has no captures.
fn captures_or_whole(
    lua: &Lua,
    text: &[u8],
    start: usize,
    found: &Found,
) -> mlua::Result<Vec<Value>> {
    if found.captures.is_empty() {
        return Ok(vec![Value::String(
            lua.create_string(&text[start..found.end])?,
        )]);
    }
    found
        .captures
        .iter()
        .map(|capture| value_of(lua, text, *capture))
        .collect()
}

fn value_of(lua: &Lua, text: &[u8], capture: Capture) -> mlua::Result<Value> {
    Ok(match capture {
        Capture::Text(from, to) => Value::String(lua.create_string(&text[from..to])?),
        Capture::Position(place) => Value::Integer(place as i64),
        Capture::Unfinished => return Err(unfinished()),
    })
}

fn unfinished() -> mlua::Error {
    mlua::Error::runtime("unfinished capture")
}

/// Where a search starts for the `init` a script gave, counted from zero.
/// Lua counts from one, and from the end of the text when the number is negative.
fn start_of(init: i64, length: usize) -> usize {
    let length = length as i64;
    let place = if init > 0 {
        init
    } else if init == 0 || init < -length {
        1
    } else {
        length + init + 1
    };
    (place - 1) as usize
}

fn lua_error(fail: Fail) -> mlua::Error {
    match fail {
        Fail::Timeout => mlua::Error::runtime("time limit exceeded"),
        Fail::Pattern(message) => mlua::Error::runtime(message),
    }
}

/// What went wrong, as ClipIt reports it.
fn failure(error: &mlua::Error, budget: &Budget) -> Error {
    if budget.spent() {
        return Error::new("scriptTimeout");
    }
    if is_memory(error) {
        return Error::new("scriptMemory");
    }
    Error::new("scriptError").detail(message(error))
}

fn is_memory(error: &mlua::Error) -> bool {
    match error {
        mlua::Error::MemoryError(_) => true,
        mlua::Error::CallbackError { cause, .. } => is_memory(cause),
        _ => false,
    }
}

/// The message of Lua without what the binding adds around it.
fn message(error: &mlua::Error) -> String {
    let text = match error {
        mlua::Error::CallbackError { cause, .. } => return message(cause),
        mlua::Error::RuntimeError(text) => text.clone(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        other => other.to_string(),
    };
    let text = text.split("\nstack traceback:").next().unwrap_or_default();
    text.trim().to_owned()
}

#[cfg(test)]
mod tests;
