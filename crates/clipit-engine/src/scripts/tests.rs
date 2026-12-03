use proptest::prelude::*;

use super::*;

fn run_default(source: &str, input: &str) -> Result<String> {
    run(source, input, Limits::default())
}

fn code_of(source: &str, input: &str) -> String {
    run_default(source, input).unwrap_err().code
}

fn quick() -> Limits {
    Limits {
        time: Duration::from_millis(100),
        ..Limits::default()
    }
}

#[test]
fn a_script_gets_the_text_and_returns_the_new_one() {
    assert_eq!(
        run_default("return text:upper()", "hello").unwrap(),
        "HELLO"
    );
    // Without `return` the script is read as one expression.
    assert_eq!(run_default("text:reverse()", "abc").unwrap(), "cba");
    assert_eq!(
        run_default("local words = {}\nfor word in text:gmatch('%a+') do words[#words + 1] = word end\nreturn table.concat(words, '-')", "one two  three").unwrap(),
        "one-two-three"
    );
    // Of several returned values the first one is the text.
    assert_eq!(
        run_default("return text:gsub('%s+', ' ')", "a   b\n c").unwrap(),
        "a b c"
    );
}

#[test]
fn text_in_any_script_passes_through_untouched() {
    let text = "Привет, 世界! 🦀";
    assert_eq!(run_default("return text", text).unwrap(), text);
    assert_eq!(run_default("return utf8.len(text)", text).unwrap(), "13");
    assert_eq!(run_default("return #text", "héllo").unwrap(), "6");
    assert_eq!(run_default("return text .. text", "").unwrap(), "");
}

#[test]
fn a_number_is_a_text_and_anything_else_is_no_result() {
    assert_eq!(run_default("return 42", "").unwrap(), "42");
    assert_eq!(run_default("return 1.5", "").unwrap(), "1.5");
    assert_eq!(run_default("return math.floor(7 / 2)", "").unwrap(), "3");
    for source in [
        "return nil",
        "return",
        "local x = 1",
        "return {}",
        "return true",
        "return print",
    ] {
        assert_eq!(code_of(source, ""), "scriptNoResult", "{source}");
    }
}

#[test]
fn a_mistake_in_a_script_is_reported_with_its_line() {
    let error = run_default("local x = 1\nreturn text + x", "abc").unwrap_err();
    assert_eq!(error.code, "scriptError");
    let detail = &error.params["detail"];
    assert!(detail.starts_with("script:2:"), "{detail}");
    assert!(!detail.contains("traceback"), "{detail}");

    let error = run_default("error('my message')", "").unwrap_err();
    assert_eq!(error.code, "scriptError");
    assert!(error.params["detail"].contains("my message"));

    let error = run_default("return text:match('(x')", "x").unwrap_err();
    assert_eq!(error.code, "scriptError");
    assert!(error.params["detail"].contains("unfinished capture"));
}

#[test]
fn a_script_that_cannot_be_read_is_refused_before_it_runs() {
    assert!(check("return text:upper()").is_ok());
    assert!(check("while true do end").is_ok());
    let error = check("return text:upper(").unwrap_err();
    assert_eq!(error.code, "scriptError");
    assert!(error.params["detail"].contains("script:1:"), "{error}");
    assert_eq!(code_of("return ((", ""), "scriptError");
    // Compiled code is not a script.
    assert_eq!(check("\u{1b}Lua\u{54}\0").unwrap_err().code, "scriptError");
    assert_eq!(code_of("\u{1b}Lua\u{54}\0", ""), "scriptError");
}

#[test]
fn a_script_that_does_not_end_is_stopped() {
    for source in [
        "while true do end",
        "local n = 0\nrepeat n = n + 1 until false",
        // Catching the error does not buy more time.
        "while true do pcall(function() while true do end end) end",
        "local function again() return again() end\nreturn again()",
        // The library function that sorts calls back into the script.
        "local t = {}\nfor i = 1, 100 do t[i] = i end\nwhile true do table.sort(t, function(a, b) return a > b end) end",
    ] {
        let started = Instant::now();
        let error = run(source, "", quick()).unwrap_err();
        assert_eq!(error.code, "scriptTimeout", "{source}");
        assert!(started.elapsed() < Duration::from_secs(5), "{source}");
    }
}

#[test]
fn a_pattern_that_would_run_for_hours_is_stopped() {
    let input = "a".repeat(20_000);
    for source in [
        "return text:find('.-.-.-.-.-.-b')",
        "return text:match('(.-)(.-)(.-)(.-)(.-)b')",
        "return text:gsub('.-.-.-.-.-.-b', '')",
        "for found in text:gmatch('.-.-.-.-.-.-b') do end",
    ] {
        let started = Instant::now();
        let error = run(source, &input, quick()).unwrap_err();
        assert_eq!(error.code, "scriptTimeout", "{source}");
        assert!(started.elapsed() < Duration::from_secs(5), "{source}");
    }
}

#[test]
fn a_script_that_takes_too_much_memory_is_stopped() {
    let limits = Limits {
        memory_bytes: 4 * 1024 * 1024,
        time: Duration::from_secs(20),
    };
    for source in [
        "return string.rep('x', 1000000000)",
        "local t = {}\nfor i = 1, 100000000 do t[i] = tostring(i) end\nreturn #t",
        "local s = 'x'\nwhile true do s = s .. s end",
        // The result of a replacement grows outside the memory of Lua.
        "local big = string.rep('y', 100000)\nreturn (string.rep('x', 100000):gsub('x', big))",
    ] {
        let error = run(source, "", limits).unwrap_err();
        assert_eq!(error.code, "scriptMemory", "{source}");
    }
    // The limit is not in the way of honest work.
    let long = "word ".repeat(100_000);
    assert_eq!(
        run("return (text:gsub('word', 'w'))", &long, limits)
            .unwrap()
            .len(),
        200_000
    );
}

#[test]
fn a_script_cannot_reach_the_computer() {
    for name in [
        "io",
        "os",
        "package",
        "debug",
        "coroutine",
        "require",
        "load",
        "loadstring",
        "loadfile",
        "dofile",
        "print",
        "collectgarbage",
        "string.dump",
    ] {
        assert_eq!(
            run_default(&format!("return type({name})"), "").unwrap(),
            "nil",
            "{name}"
        );
    }
    // What a text transformation needs is there.
    for name in [
        "string.format",
        "string.rep",
        "string.sub",
        "table.concat",
        "table.sort",
        "math.floor",
        "utf8.char",
        "tostring",
        "tonumber",
        "pairs",
        "ipairs",
        "select",
        "pcall",
        "error",
        "type",
    ] {
        assert_eq!(
            run_default(&format!("return type({name})"), "").unwrap(),
            "function",
            "{name}"
        );
    }
    // The methods of a text are the functions of this module, not the ones of Lua.
    assert_eq!(
        run_default("return tostring(('x').find == string.find)", "").unwrap(),
        "true"
    );
}

#[test]
fn one_run_leaves_nothing_for_the_next() {
    assert_eq!(
        run_default("counter = (counter or 0) + 1\nreturn counter", "").unwrap(),
        "1"
    );
    assert_eq!(
        run_default("counter = (counter or 0) + 1\nreturn counter", "").unwrap(),
        "1"
    );
    assert_eq!(
        run_default("string.upper = nil\nreturn 'x'", "").unwrap(),
        "x"
    );
    assert_eq!(run_default("return text:upper()", "x").unwrap(), "X");
}

#[test]
fn find_answers_with_places_and_captures() {
    let call = |source: &str| run_default(source, "hello world").unwrap();
    assert_eq!(call("return table.concat({text:find('o w')}, ',')"), "5,7");
    assert_eq!(
        call("return table.concat({text:find('(o)( )')}, ',')"),
        "5,6,o, "
    );
    assert_eq!(call("return table.concat({text:find('l+')}, ',')"), "3,4");
    assert_eq!(call("return table.concat({text:find('o', 6)}, ',')"), "8,8");
    assert_eq!(
        call("return table.concat({text:find('o', -4)}, ',')"),
        "8,8"
    );
    assert_eq!(
        call("return table.concat({text:find('.', 1, true)}, ',')"),
        ""
    );
    assert_eq!(
        call("return table.concat({('a.b'):find('.', 1, true)}, ',')"),
        "2,2"
    );
    assert_eq!(call("return table.concat({text:find('')}, ',')"), "1,0");
    assert_eq!(call("return table.concat({text:find('', 100)}, ',')"), "");
    assert_eq!(call("return tostring(text:find('xyz'))"), "nil");
    assert_eq!(call("return table.concat({text:find('^world')}, ',')"), "");
    assert_eq!(
        call("return table.concat({text:find('()ll()')}, ',')"),
        "3,4,3,5"
    );
    // A number is searched as its text.
    assert_eq!(
        call("return table.concat({string.find(12345, 34)}, ',')"),
        "3,4"
    );
}

#[test]
fn match_answers_with_captures_or_the_whole_match() {
    let call = |source: &str| run_default(source, "key = value").unwrap();
    assert_eq!(call("return text:match('%w+')"), "key");
    assert_eq!(
        call("return table.concat({text:match('(%w+)%s*=%s*(%w+)')}, '|')"),
        "key|value"
    );
    assert_eq!(call("return text:match('%w+', 5)"), "value");
    assert_eq!(call("return tostring(text:match('%d'))"), "nil");
    assert_eq!(call("return text:match('()=')"), "5");
    assert_eq!(
        call("return ('  trim me  '):match('^%s*(.-)%s*$')"),
        "trim me"
    );
}

#[test]
fn gmatch_walks_through_every_match() {
    let call = |source: &str| run_default(source, "a=1, b=22, c=333").unwrap();
    assert_eq!(
        call("local out = {}\nfor key, value in text:gmatch('(%a)=(%d+)') do out[#out + 1] = key .. value end\nreturn table.concat(out, ' ')"),
        "a1 b22 c333"
    );
    assert_eq!(
        call("local n = 0\nfor _ in text:gmatch('%d') do n = n + 1 end\nreturn n"),
        "6"
    );
    // An empty match moves on instead of repeating itself.
    assert_eq!(
        call("local n = 0\nfor _ in ('abc'):gmatch('x*') do n = n + 1 end\nreturn n"),
        "4"
    );
    assert_eq!(
        call("local out = {}\nfor word in text:gmatch('%a', 5) do out[#out + 1] = word end\nreturn table.concat(out)"),
        "bc"
    );
}

#[test]
fn gsub_replaces_with_a_text_a_table_or_a_function() {
    let call = |source: &str| run_default(source, "hello world").unwrap();
    assert_eq!(call("return (text:gsub('o', '0'))"), "hell0 w0rld");
    assert_eq!(call("return select(2, text:gsub('o', '0'))"), "2");
    assert_eq!(call("return (text:gsub('o', '0', 1))"), "hell0 world");
    assert_eq!(
        call("return (text:gsub('(%w+) (%w+)', '%2 %1'))"),
        "world hello"
    );
    assert_eq!(call("return (text:gsub('%w+', '<%0>'))"), "<hello> <world>");
    assert_eq!(call("return (text:gsub('%w+', '%1%%'))"), "hello% world%");
    assert_eq!(
        call("return (text:gsub('%w+', string.upper))"),
        "HELLO WORLD"
    );
    assert_eq!(
        call("return (text:gsub('%w+', {hello = 'bye'}))"),
        "bye world"
    );
    assert_eq!(call("return (text:gsub('%w+', function(word) if word == 'world' then return false end return #word end))"), "5 world");
    assert_eq!(
        call("return (text:gsub('', '-'))"),
        "-h-e-l-l-o- -w-o-r-l-d-"
    );
    assert_eq!(call("return (text:gsub('^', '> '))"), "> hello world");
    assert_eq!(call("return (text:gsub('l', 7))"), "he77o wor7d");
    assert_eq!(call("return (text:gsub('()o', '%1'))"), "hell5 w8rld");
    for (source, words) in [
        (
            "return text:gsub('o', '%2')",
            "invalid capture index %2 in replacement string",
        ),
        (
            "return text:gsub('o', '%x')",
            "invalid use of '%' in replacement string",
        ),
        (
            "return text:gsub('o', function() return {} end)",
            "invalid replacement value (a table)",
        ),
        (
            "return text:gsub('o', true)",
            "string/function/table expected, got boolean",
        ),
    ] {
        let error = run_default(source, "hello").unwrap_err();
        assert_eq!(error.code, "scriptError", "{source}");
        assert!(error.params["detail"].contains(words), "{error}");
    }
}

/// Runs one chunk with the texts `s` and `p` in a Lua and gives what it returns.
fn evaluate(lua: &Lua, chunk: &str, text: &str, pattern: &str) -> String {
    lua.globals().set("s", text).unwrap();
    lua.globals().set("p", pattern).unwrap();
    lua.load(chunk).eval::<String>().unwrap()
}

/// Everything the four pattern functions answer for a text and a pattern,
/// written down as one line. A failure is written as a failure, without its
/// message: Lua adds the place of the call to it.
const PROBE: &str = r##"
local function show(ok, ...)
  if not ok then return "error" end
  local parts = {}
  for i = 1, select("#", ...) do parts[#parts + 1] = tostring((select(i, ...))) end
  return table.concat(parts, "\31")
end
local function all()
  local found = {}
  for a, b in string.gmatch(s, p) do found[#found + 1] = tostring(a) .. "\31" .. tostring(b) end
  return table.concat(found, "\29")
end
return table.concat({
  show(pcall(string.find, s, p)),
  show(pcall(string.find, s, p, 2)),
  show(pcall(string.match, s, p)),
  show(pcall(string.gsub, s, p, "<%0>")),
  show(pcall(string.gsub, s, p, "%1", 2)),
  show(pcall(all)),
}, "\30")
"##;

/// Pieces a pattern is put together from: every construct of the manual,
/// and a few that are wrong on their own.
const PIECES: [&str; 40] = [
    "a", "b", " ", "1", ".", "%a", "%d", "%s", "%w", "%A", "%p", "%%", "[ab]", "[^a]", "[a-b]",
    "[%d ]", "[]]", "[^%s]", "*", "+", "-", "?", "(", ")", "()", "%1", "%2", "%b()", "%bab",
    "%f[%a]", "%f[%s]", "^", "$", "%", "[", "]", "(a)", "(.-)", "%f", "%b",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// The functions of this module answer what the ones of Lua answer.
    #[test]
    fn patterns_mean_what_they_mean_in_lua(
        text in "[ab (1)]{0,10}",
        pieces in prop::collection::vec(prop::sample::select(PIECES.to_vec()), 1..7),
    ) {
        let pattern = pieces.concat();
        let budget = Rc::new(Budget::new(Instant::now() + Duration::from_secs(600)));
        let ours = sandbox(&budget, 64 * 1024 * 1024).unwrap();
        let theirs = Lua::new_with(StdLib::STRING | StdLib::TABLE, LuaOptions::default()).unwrap();
        prop_assert_eq!(
            evaluate(&ours, PROBE, &text, &pattern),
            evaluate(&theirs, PROBE, &text, &pattern),
            "text {:?}, pattern {:?}", text, pattern
        );
    }
}
