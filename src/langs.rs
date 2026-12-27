//! The languages the app knows, and how comments and strings look in each.
//! To add a language, add a line to `LANGS`.

/// How a string literal opens and closes. Comment markers inside strings don't count.
pub struct Quote {
    pub open: &'static str,
    pub close: &'static str,
    pub escape: Option<u8>,
    pub multiline: bool,
}

const fn q(open: &'static str, close: &'static str, escape: Option<u8>, multiline: bool) -> Quote {
    Quote { open, close, escape, multiline }
}

/// Special cases that a list of markers can't describe.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Quirk {
    /// Holds script, style and PHP sections, each with its own comment style.
    Html,
    /// `'` can be a lifetime, and raw strings look like r#"..."#.
    Rust,
    /// Raw strings look like R"x(...)x", and ' can separate digits.
    Cpp,
    /// Regular expressions look like /.../.
    JsRegex,
    /// A triple-quoted string standing alone is documentation.
    Docstring,
    /// `<<WORD` starts text that runs until a line saying WORD.
    Heredoc,
    /// A line comment marker needs a space (or the line start) before it.
    SpaceBeforeComment,
    /// A line comment has to be the first thing on its line.
    CommentAtLineStart,
    /// `#[` is an attribute, not a comment.
    HashAttribute,
    /// Block comments can contain block comments.
    Nested,
}

pub struct Syntax {
    pub line: &'static [&'static str],
    pub block: &'static [(&'static str, &'static str)],
    pub quotes: &'static [Quote],
    pub quirks: &'static [Quirk],
}

impl Syntax {
    pub fn has(&self, quirk: Quirk) -> bool {
        self.quirks.contains(&quirk)
    }
}

const BS: Option<u8> = Some(b'\\');
const DQ: Quote = q("\"", "\"", BS, false);
const SQ: Quote = q("'", "'", BS, false);
const TDQ: Quote = q("\"\"\"", "\"\"\"", BS, true);
const TSQ: Quote = q("'''", "'''", BS, true);
const TICK: Quote = q("`", "`", BS, true);
const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];
const XML_BLOCK: &[(&str, &str)] = &[("<!--", "-->")];

const fn syn(
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    quotes: &'static [Quote],
    quirks: &'static [Quirk],
) -> Syntax {
    Syntax { line, block, quotes, quirks }
}

static PLAIN: Syntax = syn(&[], &[], &[], &[]);
static C: Syntax = syn(&["//"], C_BLOCK, &[DQ, SQ], &[Quirk::Cpp]);
static JAVA: Syntax = syn(&["//"], C_BLOCK, &[TDQ, DQ, SQ], &[]);
static NESTED_C: Syntax = syn(&["//"], C_BLOCK, &[TDQ, DQ, SQ], &[Quirk::Nested]);
static CSHARP: Syntax = syn(
    &["//"],
    C_BLOCK,
    &[
        q("\"\"\"", "\"\"\"", None, true),
        q("@$\"", "\"", None, true),
        q("@\"", "\"", None, true),
        DQ,
        SQ,
    ],
    &[],
);
static RUST: Syntax = syn(
    &["//"],
    C_BLOCK,
    &[q("\"", "\"", BS, true)],
    &[Quirk::Rust, Quirk::Nested],
);
static GO: Syntax = syn(&["//"], C_BLOCK, &[q("`", "`", None, true), DQ, SQ], &[]);
pub static JS: Syntax = syn(&["//"], C_BLOCK, &[TICK, DQ, SQ], &[Quirk::JsRegex]);
pub static CSS: Syntax = syn(&[], C_BLOCK, &[DQ, SQ], &[]);
static SCSS: Syntax = syn(&["//"], C_BLOCK, &[DQ, SQ], &[Quirk::SpaceBeforeComment]);
pub static PHP: Syntax = syn(
    &["//", "#"],
    C_BLOCK,
    &[q("\"", "\"", BS, true), q("'", "'", BS, true)],
    &[Quirk::HashAttribute],
);
static JSON: Syntax = syn(&["//"], C_BLOCK, &[DQ], &[]);
static HTML: Syntax = syn(&[], XML_BLOCK, &[], &[Quirk::Html]);
static RAZOR: Syntax = syn(&[], &[("<!--", "-->"), ("@*", "*@")], &[], &[Quirk::Html]);
static XML: Syntax = syn(&[], XML_BLOCK, &[], &[]);
static PYTHON: Syntax = syn(&["#"], &[], &[TDQ, TSQ, DQ, SQ], &[Quirk::Docstring]);
static HASH: Syntax = syn(&["#"], &[], &[DQ, SQ], &[]);
static YAML: Syntax = syn(&["#"], &[], &[DQ], &[Quirk::SpaceBeforeComment]);
static TOML: Syntax = syn(
    &["#"],
    &[],
    &[TDQ, q("'''", "'''", None, true), DQ, q("'", "'", None, false)],
    &[],
);
static SHELL: Syntax = syn(
    &["#"],
    &[],
    &[q("\"", "\"", BS, true), q("'", "'", None, true)],
    &[Quirk::SpaceBeforeComment, Quirk::Heredoc],
);
static RUBY: Syntax = syn(
    &["#"],
    &[("=begin", "=end")],
    &[DQ, SQ],
    &[Quirk::SpaceBeforeComment, Quirk::Heredoc],
);
static PERL: Syntax = syn(
    &["#"],
    &[],
    &[DQ, SQ],
    &[Quirk::SpaceBeforeComment, Quirk::Heredoc],
);
static POWERSHELL: Syntax = syn(
    &["#"],
    &[("<#", "#>")],
    &[
        q("@\"", "\"@", None, true),
        q("@'", "'@", None, true),
        q("\"", "\"", Some(b'`'), true),
        q("'", "'", None, true),
    ],
    &[Quirk::SpaceBeforeComment],
);
static BATCH: Syntax = syn(&["rem", "@rem", "::"], &[], &[], &[Quirk::CommentAtLineStart]);
static INI: Syntax = syn(&[";", "#"], &[], &[], &[Quirk::CommentAtLineStart]);
static SQL: Syntax = syn(&["--"], C_BLOCK, &[q("'", "'", None, true), DQ], &[]);
static LUA: Syntax = syn(
    &["--"],
    &[("--[[", "]]")],
    &[q("[[", "]]", None, true), DQ, SQ],
    &[],
);
static HASKELL: Syntax = syn(&["--"], &[("{-", "-}")], &[DQ], &[Quirk::Nested]);
static FSHARP: Syntax = syn(&["//"], &[("(*", "*)")], &[TDQ, DQ], &[]);
static OCAML: Syntax = syn(&[], &[("(*", "*)")], &[DQ], &[Quirk::Nested]);
static VB: Syntax = syn(&["'"], &[], &[q("\"", "\"", None, false)], &[]);
static LISP: Syntax = syn(&[";"], &[], &[q("\"", "\"", BS, true)], &[]);
static JULIA: Syntax = syn(&["#"], &[("#=", "=#")], &[TDQ, DQ], &[]);
static PERCENT: Syntax = syn(&["%"], &[], &[], &[]);
static ZIG: Syntax = syn(&["//"], &[], &[DQ, SQ], &[]);
static PASCAL: Syntax = syn(
    &["//"],
    &[("{", "}"), ("(*", "*)")],
    &[q("'", "'", None, false)],
    &[],
);
static HCL: Syntax = syn(&["#", "//"], C_BLOCK, &[DQ], &[]);

pub struct Lang {
    pub name: &'static str,
    /// File extensions, or whole file names, in lower case.
    pub matches: &'static [&'static str],
    pub syntax: &'static Syntax,
}

const fn l(name: &'static str, matches: &'static [&'static str], syntax: &'static Syntax) -> Lang {
    Lang { name, matches, syntax }
}

pub static LANGS: &[Lang] = &[
    l("Python", &["py", "pyw", "pyi"], &PYTHON),
    l("Java", &["java"], &JAVA),
    l("Rust", &["rs"], &RUST),
    l("C#", &["cs", "csx"], &CSHARP),
    l("HTML", &["html", "htm", "xhtml"], &HTML),
    l("CSS", &["css"], &CSS),
    l("Sass / Less", &["scss", "less"], &SCSS),
    l("JavaScript", &["js", "mjs", "cjs", "jsx"], &JS),
    l("TypeScript", &["ts", "mts", "cts", "tsx"], &JS),
    l("Vue", &["vue"], &HTML),
    l("Svelte", &["svelte"], &HTML),
    l("Astro", &["astro"], &HTML),
    l("PHP", &["php", "phtml"], &HTML),
    l("Razor", &["cshtml", "razor"], &RAZOR),
    l("C", &["c"], &C),
    l("C / C++ header", &["h", "hpp", "hh", "hxx"], &C),
    l("C++", &["cpp", "cc", "cxx", "ino"], &C),
    l("Objective-C", &["m", "mm"], &C),
    l("Shader", &["glsl", "vert", "frag", "hlsl", "wgsl", "shader"], &C),
    l("Go", &["go"], &GO),
    l("Kotlin", &["kt", "kts"], &NESTED_C),
    l("Swift", &["swift"], &NESTED_C),
    l("Scala", &["scala", "sc"], &NESTED_C),
    l("Dart", &["dart"], &NESTED_C),
    l("Groovy / Gradle", &["groovy", "gradle"], &JAVA),
    l("Protobuf", &["proto"], &JAVA),
    l("Zig", &["zig"], &ZIG),
    l("Ruby", &["rb", "rake", "gemspec", "gemfile", "rakefile"], &RUBY),
    l("Perl", &["pl", "pm"], &PERL),
    l("Lua", &["lua"], &LUA),
    l("R", &["r"], &HASH),
    l("Julia", &["jl"], &JULIA),
    l("Elixir", &["ex", "exs"], &HASH),
    l("Erlang", &["erl", "hrl"], &PERCENT),
    l("Haskell", &["hs"], &HASKELL),
    l("F#", &["fs", "fsx", "fsi"], &FSHARP),
    l("OCaml", &["ml", "mli"], &OCAML),
    l("Clojure / Lisp", &["clj", "cljs", "cljc", "lisp", "el", "scm"], &LISP),
    l("Visual Basic", &["vb", "vbs", "bas"], &VB),
    l("Pascal / Delphi", &["pas", "dpr"], &PASCAL),
    l("SQL", &["sql"], &SQL),
    l("Shell script", &["sh", "bash", "zsh"], &SHELL),
    l("PowerShell", &["ps1", "psm1", "psd1"], &POWERSHELL),
    l("Batch file", &["bat", "cmd"], &BATCH),
    l("Dockerfile", &["dockerfile"], &YAML),
    l("Makefile", &["makefile", "gnumakefile", "mk"], &YAML),
    l("CMake", &["cmakelists.txt", "cmake"], &HASH),
    l("Terraform", &["tf", "tfvars"], &HCL),
    l("GraphQL", &["graphql", "gql"], &HASH),
    l("JSON", &["json", "jsonc", "json5"], &JSON),
    l("YAML", &["yaml", "yml"], &YAML),
    l("TOML", &["toml"], &TOML),
    l("INI / config", &["ini", "cfg", "conf", "properties", ".editorconfig"], &INI),
    l("XML", &["xml", "xsd", "xsl", "xslt", "resx", "config"], &XML),
    l("XAML", &["xaml", "axaml"], &XML),
    l(".NET project", &["csproj", "vbproj", "fsproj", "props", "targets"], &XML),
    l("SVG", &["svg"], &XML),
    l("LaTeX", &["tex"], &PERCENT),
    l("Markdown", &["md", "markdown", "mdx"], &XML),
    l("Plain text", &["txt", "rst"], &PLAIN),
];

/// Finds the language for a file name. Whole names win over extensions,
/// so CMakeLists.txt is CMake and not plain text.
pub fn detect(file_name: &str) -> Option<usize> {
    let name = file_name.to_lowercase();
    let find = |key: &str| LANGS.iter().position(|l| l.matches.contains(&key));
    // A bare word such as "c" or "r" is a file name, not an extension.
    let whole = if name.len() > 3 { find(&name) } else { None };
    whole.or_else(|| name.rsplit_once('.').and_then(|(_, ext)| find(ext)))
}
