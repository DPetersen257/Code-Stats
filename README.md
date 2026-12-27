# Code Stats

A small Windows app that counts the lines, characters and comments in a folder of code.

It handles about 60 file types, including Python, Java, Rust, C#, HTML, JavaScript and SQL.

## Getting it

Download `code-stats.exe` from the [latest release](https://github.com/DPetersen257/Code-Stats/releases/latest). It is one file with nothing to install, so put it wherever you like.

The first time you run it, Windows may warn that it doesn't recognize the app, because the file isn't signed. Choose **More info**, then **Run anyway**.

## Using it

Start the app, then choose a folder or drop one on the window.
You can also give it a folder to scan: `code-stats.exe C:\path\to\folder`

- **File types, Folders, Files** are three views of the same scan. Click a heading to sort, or click a file type to list its files.
- **Include comments** switches the line and character counts between with and without comments.
- **Skip these** lists what is left out. `bin` skips everything with that name, `src/old` or `/docs` skips only that one, and `*` matches anything. You can also right-click a folder or file to skip it.

The app remembers the folder and the skip list. It only reads files and never changes them.

## How lines are counted

- A line with any code on it is a code line, even if a comment follows.
- A line with only a comment is a comment line, and an empty line is always blank.
- Python docstrings count as comments.
- "Without comments" also leaves out the characters of comments that follow code.
- Files of unknown types, files that aren't text and files over 50 MB are not counted. The bottom of the window says how many there were.

## Changing it

You need [Rust](https://rustup.rs) and Microsoft's C++ build tools, which the Rust installer offers to add. In this folder:

- `cargo run` builds and starts the app.
- `cargo test` runs the checks.
- `cargo build --release` makes the fast version, `target\release\code-stats.exe`.

| File | What it does |
| --- | --- |
| `src/langs.rs` | The languages and their comment styles. Add a language here. |
| `src/count.rs` | Sorts the lines of one file into code, comments and blank. |
| `src/scan.rs` | Walks the folder and applies the skip list. |
| `src/table.rs` | The table and its columns. |
| `src/main.rs` | The window. |

To publish a new version, change `version` in `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, and commit both. Then push a matching tag, such as `v0.2.0`. GitHub builds the app and adds it to the Releases page.

## License

Free for noncommercial use under the [PolyForm Noncommercial License 1.0.0](LICENSE.md). Commercial use is not allowed. The libraries inside the app have their own licenses, listed in `third-party-licenses.txt` next to each download.
