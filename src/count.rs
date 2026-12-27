//! Reads one file's text and sorts every line into code, comment or blank.

use crate::langs::{self, Quirk, Quote, Syntax};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Stats {
    pub files: u64,
    pub lines: u64,
    pub code: u64,
    pub comments: u64,
    pub blank: u64,
    /// Characters, not counting line endings.
    pub chars: u64,
    pub comment_chars: u64,
    pub bytes: u64,
    pub longest_line: u64,
    pub largest_file: u64,
    pub todos: u64,
}

impl Stats {
    pub fn add(&mut self, o: &Stats) {
        self.files += o.files;
        self.lines += o.lines;
        self.code += o.code;
        self.comments += o.comments;
        self.blank += o.blank;
        self.chars += o.chars;
        self.comment_chars += o.comment_chars;
        self.bytes += o.bytes;
        self.todos += o.todos;
        self.longest_line = self.longest_line.max(o.longest_line);
        self.largest_file = self.largest_file.max(o.largest_file);
    }
}

enum State {
    Code,
    LineComment,
    Block { close: &'static str, open: &'static str, depth: u32 },
    Str { close: Vec<u8>, escape: Option<u8>, multiline: bool, doc: bool },
    Heredoc { word: Vec<u8> },
}

/// A script, style or PHP section inside an HTML-like file.
struct Section {
    outer: &'static Syntax,
    end: &'static str,
}

#[derive(Default)]
struct Line {
    chars: u64,
    comment_chars: u64,
    has_code: bool,
    has_comment: bool,
    comment_text: Vec<u8>,
}

impl Line {
    fn take(&mut self, bytes: &[u8], is_comment: bool) {
        let chars = bytes.iter().filter(|b| (**b & 0xC0) != 0x80).count() as u64;
        self.chars += chars;
        let visible = bytes.iter().any(|b| !b.is_ascii_whitespace());
        if is_comment {
            self.comment_chars += chars;
            self.has_comment |= visible;
            self.comment_text.extend_from_slice(bytes);
        } else {
            self.has_code |= visible;
        }
    }

    fn finish(&mut self, s: &mut Stats) {
        s.lines += 1;
        s.chars += self.chars;
        s.longest_line = s.longest_line.max(self.chars);
        if self.has_code {
            s.code += 1;
            s.comment_chars += self.comment_chars;
        } else if self.has_comment {
            s.comments += 1;
            s.comment_chars += self.chars; // the indentation goes with the comment
        } else {
            s.blank += 1;
        }
        if has_todo(&self.comment_text) {
            s.todos += 1;
        }
        self.chars = 0;
        self.comment_chars = 0;
        self.has_code = false;
        self.has_comment = false;
        self.comment_text.clear();
    }
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn has_todo(text: &[u8]) -> bool {
    [&b"TODO"[..], b"FIXME"].iter().any(|word| {
        text.windows(word.len()).enumerate().any(|(i, w)| {
            w == *word
                && (i == 0 || !is_word(text[i - 1]))
                && !text.get(i + word.len()).copied().is_some_and(is_word)
        })
    })
}

fn starts_with_any_case(text: &[u8], prefix: &str) -> bool {
    text.len() >= prefix.len() && text[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// Marks the bytes that could start something other than plain code,
/// so that all other bytes can be skipped quickly.
fn hot_bytes(syn: &Syntax, inside_section: bool) -> [bool; 256] {
    let mut hot = [false; 256];
    let markers = syn.line.iter().chain(syn.block.iter().map(|(open, _)| open));
    for m in markers.chain(syn.quotes.iter().map(|q| &q.open)) {
        let b = m.as_bytes()[0];
        hot[b.to_ascii_lowercase() as usize] = true;
        hot[b.to_ascii_uppercase() as usize] = true;
    }
    for b in b"([{)]}\r\n" {
        hot[*b as usize] = true;
    }
    if syn.has(Quirk::Html) || syn.has(Quirk::Heredoc) || inside_section {
        hot[b'<' as usize] = true;
    }
    hot[b'>' as usize] |= syn.has(Quirk::Html);
    hot[b'?' as usize] |= inside_section;
    if syn.has(Quirk::Rust) {
        hot[b'r' as usize] = true;
        hot[b'\'' as usize] = true;
    }
    hot[b'R' as usize] |= syn.has(Quirk::Cpp);
    hot
}

/// If a raw string starts here, returns the length of its opening and its closing text.
fn raw_string(syn: &Syntax, rest: &[u8], prev: u8) -> Option<(usize, Vec<u8>)> {
    if syn.has(Quirk::Rust) && rest[0] == b'r' && (!is_word(prev) || matches!(prev, b'b' | b'c')) {
        let hashes = rest[1..].iter().take_while(|b| **b == b'#').count();
        if rest.get(1 + hashes) == Some(&b'"') {
            let mut close = vec![b'"'];
            close.resize(1 + hashes, b'#');
            return Some((2 + hashes, close));
        }
    }
    if syn.has(Quirk::Cpp) && rest.starts_with(b"R\"") {
        let name_len = rest[2..].iter().take(17).position(|b| *b == b'(')?;
        let name = &rest[2..2 + name_len];
        if name.iter().any(|b| b.is_ascii_whitespace() || *b == b'"') {
            return None;
        }
        let close = [b")", name, b"\""].concat();
        return Some((3 + name_len, close));
    }
    None
}

/// Length of a Rust character literal such as 'a' or '\n', or None for a lifetime.
fn rust_char(rest: &[u8]) -> Option<usize> {
    let end = if rest.get(1) == Some(&b'\\') {
        3 + rest.get(3..)?.iter().take(10).position(|b| *b == b'\'')?
    } else {
        2 + rest.get(2..)?.iter().take(4).position(|b| *b == b'\'')?
    };
    let inside = std::str::from_utf8(&rest[1..end]).ok()?;
    let ok = !inside.contains('\n') && (inside.starts_with('\\') || inside.chars().count() == 1);
    ok.then_some(end + 1)
}

/// Length of a JavaScript regular expression starting at `rest`, if there is one.
fn js_regex(rest: &[u8], last_code: u8) -> Option<usize> {
    if !(last_code == 0 || b"(,=:[!&|?{};+>".contains(&last_code)) {
        return None;
    }
    let mut in_class = false;
    let mut i = 1;
    while i < rest.len() {
        match rest[i] {
            b'\n' => return None,
            b'\\' => i += 1,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'/' if !in_class => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// The word that ends a heredoc opened at `rest` (which starts with `<<`).
fn heredoc_word(rest: &[u8]) -> Option<Vec<u8>> {
    let mut i = 2;
    if matches!(rest.get(i), Some(b'-' | b'~')) {
        i += 1;
    }
    if matches!(rest.get(i), Some(b'"' | b'\'')) {
        i += 1;
    }
    let word: Vec<u8> = rest[i..].iter().copied().take_while(|b| is_word(*b)).collect();
    let good = word.first().is_some_and(|b| b.is_ascii_uppercase() || *b == b'_');
    good.then_some(word)
}

fn line_comment_here(syn: &Syntax, b: &[u8], i: usize, line_has_code: bool) -> bool {
    let rest = &b[i..];
    let prev = if i == 0 { b'\n' } else { b[i - 1] };
    syn.line.iter().any(|marker| {
        if !starts_with_any_case(rest, marker) {
            return false;
        }
        let next = rest.get(marker.len()).copied().unwrap_or(b'\n');
        if marker.ends_with("rem") && is_word(next) {
            return false;
        }
        if syn.has(Quirk::CommentAtLineStart) && line_has_code {
            return false;
        }
        if syn.has(Quirk::SpaceBeforeComment)
            && !(prev.is_ascii_whitespace() || matches!(prev, b';' | b'{' | b'}') && *marker == "//")
        {
            return false;
        }
        if syn.has(Quirk::HashAttribute) && *marker == "#" && next == b'[' {
            return false;
        }
        !(*marker == "%" && prev == b'\\')
    })
}

pub fn count(text: &str, syntax: &'static Syntax) -> Stats {
    let b = text.as_bytes();
    let mut syn = syntax;
    let mut hot = hot_bytes(syn, false);
    let mut stats = Stats::default();
    let mut line = Line::default();
    let mut state = State::Code;
    let mut section: Option<Section> = None;
    let mut upcoming: Option<(&'static Syntax, &'static str)> = None;
    let mut heredoc: Option<Vec<u8>> = None;
    let mut brackets: i32 = 0;
    let mut last_code: u8 = 0; // last visible code byte, to tell a regex from a division
    let mut i = 0;

    while i < b.len() {
        if b[i] == b'\n' || (b[i] == b'\r' && b.get(i + 1) == Some(&b'\n')) {
            i += if b[i] == b'\r' { 2 } else { 1 };
            line.finish(&mut stats);
            match &state {
                State::LineComment => state = State::Code,
                State::Str { multiline: false, .. } => state = State::Code,
                _ => {}
            }
            if let Some(word) = heredoc.take() {
                state = State::Heredoc { word };
            }
            continue;
        }
        let rest = &b[i..];

        // Does a script, style or PHP section end here?
        if let Some(s) = &section {
            let php = s.end == "?>";
            let allowed = !php || matches!(state, State::Code | State::LineComment);
            if allowed && starts_with_any_case(rest, s.end) {
                syn = s.outer;
                hot = hot_bytes(syn, false);
                section = None;
                state = State::Code;
                if php {
                    line.take(&rest[..2], false);
                    i += 2;
                }
                continue;
            }
        }

        let mut comment = false;
        let len = match &mut state {
            State::LineComment => {
                comment = true;
                1
            }
            State::Heredoc { word } => {
                let end = rest.iter().position(|c| *c == b'\n').unwrap_or(rest.len());
                let whole = &rest[..end];
                let done = whole.trim_ascii() == word.as_slice();
                let len = whole.strip_suffix(b"\r").unwrap_or(whole).len();
                if done {
                    state = State::Code;
                }
                len.max(1)
            }
            State::Block { close, open, depth } => {
                comment = true;
                if rest.starts_with(close.as_bytes()) {
                    let len = close.len();
                    *depth -= 1;
                    if *depth == 0 {
                        state = State::Code;
                    }
                    len
                } else if syn.has(Quirk::Nested) && rest.starts_with(open.as_bytes()) {
                    *depth += 1;
                    open.len()
                } else {
                    1
                }
            }
            State::Str { close, escape, multiline, doc } => {
                comment = *doc;
                if Some(rest[0]) == *escape {
                    match rest.get(1) {
                        // A backslash at the end of the line carries the string onto the next one.
                        Some(b'\n' | b'\r') => {
                            line.take(&rest[..1], comment);
                            i += if rest[1] == b'\r' && rest.get(2) == Some(&b'\n') { 3 } else { 2 };
                            line.finish(&mut stats);
                            continue;
                        }
                        Some(_) => 2,
                        None => 1,
                    }
                } else if rest.starts_with(close) {
                    let len = close.len();
                    last_code = b'"';
                    state = State::Code;
                    len
                } else {
                    let _ = multiline;
                    1
                }
            }
            State::Code => {
                if !hot[rest[0] as usize] {
                    let len = rest.iter().position(|c| hot[*c as usize]).unwrap_or(rest.len());
                    if let Some(c) = rest[..len].iter().rev().find(|c| !c.is_ascii_whitespace()) {
                        last_code = *c;
                    }
                    line.take(&rest[..len], false);
                    i += len;
                    continue;
                }
                let prev = if i == 0 { b'\n' } else { b[i - 1] };
                let block = syn.block.iter().find(|(open, _)| {
                    rest.starts_with(open.as_bytes()) && (*open != "=begin" || prev == b'\n')
                });
                if let Some((open, close)) = block {
                    comment = true;
                    state = State::Block { close, open, depth: 1 };
                    open.len()
                } else if line_comment_here(syn, b, i, line.has_code) {
                    comment = true;
                    state = State::LineComment;
                    1
                } else if let Some((len, close)) = raw_string(syn, rest, prev) {
                    state = State::Str { close, escape: None, multiline: true, doc: false };
                    len
                } else if syn.has(Quirk::Rust) && rest[0] == b'\'' {
                    rust_char(rest).unwrap_or(1)
                } else if let Some(quote) = quote_here(syn, rest, prev) {
                    let doc = syn.has(Quirk::Docstring)
                        && quote.open.len() == 3
                        && !line.has_code
                        && brackets <= 0;
                    comment = doc;
                    state = State::Str {
                        close: quote.close.as_bytes().to_vec(),
                        escape: quote.escape,
                        multiline: quote.multiline,
                        doc,
                    };
                    quote.open.len()
                } else if let Some(len) =
                    (syn.has(Quirk::JsRegex) && rest[0] == b'/').then(|| js_regex(rest, last_code)).flatten()
                {
                    last_code = b'/';
                    len
                } else if syn.has(Quirk::Html) && matches!(rest[0], b'<' | b'>') {
                    let tag = |name: &str| {
                        starts_with_any_case(rest, name)
                            && !rest.get(name.len()).copied().is_some_and(is_word)
                    };
                    if tag("<?php") || rest.starts_with(b"<?=") {
                        section = Some(Section { outer: syn, end: "?>" });
                        syn = &langs::PHP;
                        hot = hot_bytes(syn, true);
                        if rest.starts_with(b"<?=") { 3 } else { 5 }
                    } else {
                        if tag("<script") {
                            upcoming = Some((&langs::JS, "</script"));
                        } else if tag("<style") {
                            upcoming = Some((&langs::CSS, "</style"));
                        } else if rest[0] == b'>'
                            && let Some((inner, end)) = upcoming.take()
                            && prev != b'/'
                        {
                            section = Some(Section { outer: syn, end });
                            syn = inner;
                            hot = hot_bytes(syn, true);
                            last_code = 0;
                        }
                        1
                    }
                } else if syn.has(Quirk::Heredoc) && rest.starts_with(b"<<") {
                    if rest.get(2) == Some(&b'<') {
                        3
                    } else {
                        heredoc = heredoc_word(rest);
                        2
                    }
                } else {
                    match rest[0] {
                        b'(' | b'[' | b'{' => brackets += 1,
                        b')' | b']' | b'}' => brackets -= 1,
                        _ => {}
                    }
                    last_code = rest[0];
                    1
                }
            }
        };
        line.take(&rest[..len], comment);
        i += len;
    }
    if line.chars > 0 {
        line.finish(&mut stats);
    }
    stats.files = 1;
    stats.largest_file = stats.lines;
    stats
}

fn quote_here(syn: &Syntax, rest: &[u8], prev: u8) -> Option<&'static Quote> {
    // In C++ the ' in 1'000'000 only separates digits.
    if syn.has(Quirk::Cpp)
        && rest[0] == b'\''
        && prev.is_ascii_hexdigit()
        && rest.get(1).is_some_and(u8::is_ascii_hexdigit)
    {
        return None;
    }
    syn.quotes.iter().find(|q| rest.starts_with(q.open.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts as (code, comments, blank).
    fn check(file: &str, text: &str) -> (u64, u64, u64) {
        let lang = langs::detect(file).expect("known language");
        let s = count(text, langs::LANGS[lang].syntax);
        assert_eq!(s.lines, s.code + s.comments + s.blank);
        assert_eq!(s.lines, text.lines().count() as u64);
        assert_eq!(s.chars, text.lines().map(|l| l.chars().count() as u64).sum::<u64>());
        assert!(s.comment_chars <= s.chars);
        (s.code, s.comments, s.blank)
    }

    #[test]
    fn java() {
        let t = "/** Doc\n *\n * more */\nclass A {\n\n  String u = \"http://x\"; // note\n  // only\n  int a; /* x */ int b;\n}\n";
        assert_eq!(check("A.java", t), (4, 4, 1));
        assert_eq!(check("A.java", "String s = \"\"\"\n // not\n /* no\n\"\"\";\n// yes\n"), (4, 1, 0));
    }

    #[test]
    fn python() {
        let t = "\"\"\"Module\n\ndoc\"\"\"\n# hi\ndef f():\n    '''doc'''\n    x = \"\"\"\n# in string\n\"\"\"\n    return '#'\n";
        assert_eq!(check("a.py", t), (5, 4, 1));
        assert_eq!(check("a.py", "run(\n    \"\"\"\n    select\n    \"\"\"\n)\n"), (5, 0, 0));
    }

    #[test]
    fn rust() {
        let t = "fn f<'a>(x: &'a str) {} // c\nlet c = '\"'; // c\nlet r = r#\"\n// no \" /*\n\"#;\n/* a /* b */\nstill */\nlet s = '\\'';\n// end\n";
        assert_eq!(check("a.rs", t), (6, 3, 0));
    }

    #[test]
    fn csharp() {
        let t = "var p = @\"C:\\\"; // path\n/// <summary>\n#region x\nvar q = $@\"\n// no\n\";\n";
        assert_eq!(check("a.cs", t), (5, 1, 0));
    }

    #[test]
    fn html_with_script_and_style() {
        let t = "<!-- a\nb -->\n<a href=\"http://x\">it's</a>\n<style>\n/* c */\na{}\n</style>\n<script>\n// js\nlet x = 1;\n</script>\n// text\n<script src=\"//x\"></script>\n<!-- end -->\n";
        assert_eq!(check("a.html", t), (9, 5, 0));
    }

    #[test]
    fn php() {
        let t = "<p>http://x # y</p>\n<?php\n# c\n// d ?>\n<b>x</b>\n<?php\n#[Attr]\n/* e */\n";
        assert_eq!(check("a.php", t), (6, 2, 0));
    }

    #[test]
    fn javascript() {
        let t = "const r = /\\/*[/*]/; // c\nconst t = `\n// no\n`;\nlet d = a / b; /* c\n*/\n";
        assert_eq!(check("a.js", t), (5, 1, 0));
    }

    #[test]
    fn cpp() {
        let t = "int n = 1'000'000; // c\nauto s = R\"x(\n// no )\"\n)x\";\n// yes\n";
        assert_eq!(check("a.cpp", t), (4, 1, 0));
    }

    #[test]
    fn scripts() {
        let t = "#!/bin/sh\necho $# ${a#b}\ncat <<EOF\ndon't\n# no\nEOF\n# yes\n";
        assert_eq!(check("a.sh", t), (5, 2, 0));
        assert_eq!(check("a.ps1", "<#\nx\n#>\n$a = \"`\"# no\" # c\n# d\n"), (1, 4, 0));
        assert_eq!(check("a.bat", "@REM hi\n:: x\nremove y\necho rem\n"), (2, 2, 0));
    }

    #[test]
    fn others() {
        assert_eq!(check("a.sql", "-- c\nselect '--x'; /* y */\n"), (1, 1, 0));
        assert_eq!(check("a.lua", "--[[ a\nb ]]\nx = 1 -- c\n"), (1, 2, 0));
        assert_eq!(check("a.yml", "a: b#c\n# d\nurl: http://x\n"), (2, 1, 0));
        assert_eq!(check("a.scss", "a { b: url(http://x); }\n// c\n"), (1, 1, 0));
    }

    #[test]
    fn line_endings_and_characters() {
        assert_eq!(check("a.py", "x = 1\r\n\r\n# é\r\n"), (1, 1, 1));
        let s = count("  # é\nab # c", langs::LANGS[0].syntax);
        assert_eq!((s.chars, s.comment_chars, s.longest_line), (11, 8, 6));
        assert_eq!(count("", langs::LANGS[0].syntax).lines, 0);
        assert_eq!(count("a\n", langs::LANGS[0].syntax).lines, 1);
    }

    #[test]
    fn todos_only_in_comments() {
        let s = count("TODO = 1\n# TODO: x\n# TODOS\n# FIXME\n", langs::LANGS[0].syntax);
        assert_eq!(s.todos, 2);
    }

    #[test]
    fn detects_names() {
        let name = |f| langs::detect(f).map(|i| langs::LANGS[i].name);
        assert_eq!(name("CMakeLists.txt"), Some("CMake"));
        assert_eq!(name("Dockerfile"), Some("Dockerfile"));
        assert_eq!(name("Program.CS"), Some("C#"));
        assert_eq!(name("photo.png"), None);
        assert_eq!(name("r"), None);
    }
}
