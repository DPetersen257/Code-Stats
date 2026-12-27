//! Walks a folder on several threads and counts every file it recognises.

use crate::count::{Stats, count};
use crate::langs::{self, LANGS};
use ignore::{WalkBuilder, WalkState};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

pub const DEFAULT_EXCLUDES: &[&str] = &[
    ".git", ".svn", ".hg", ".idea", ".vs", ".vscode", "node_modules", "bower_components", "target",
    "bin", "obj", "build", "dist", "out", "vendor", ".venv", "venv", "__pycache__",
    ".gradle", ".next", "coverage", "package-lock.json", "*.min.js", "*.min.css",
];

#[derive(Clone)]
pub struct Options {
    pub root: PathBuf,
    /// Names such as `bin` or `*.min.js`, or paths from the root such as `src/old`.
    /// A leading slash, as in `/docs`, means only the one directly in the root.
    pub excludes: Vec<String>,
    pub use_gitignore: bool,
}

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub cancel: AtomicBool,
}

pub struct FileStat {
    /// Path from the scanned folder, with forward slashes.
    pub path: String,
    pub lang: usize,
    pub stats: Stats,
}

#[derive(Default)]
pub struct Report {
    pub root: PathBuf,
    pub files: Vec<FileStat>,
    pub unknown_type: u64,
    pub binary: u64,
    pub too_big: u64,
    pub unreadable: u64,
    pub took: Duration,
}

/// Matches a name against a pattern where `*` stands for anything. Ignores case.
pub fn wildcard(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => (0..=n.len()).any(|i| go(rest, &n[i..])),
            Some((c, rest)) => n.first() == Some(c) && go(rest, &n[1..]),
        }
    }
    let chars = |s: &str| s.to_lowercase().chars().collect::<Vec<_>>();
    go(&chars(pattern), &chars(name))
}

/// Tidies what the person typed: `.\src\old\` becomes `src/old`.
pub fn clean_pattern(text: &str) -> String {
    let text = text.trim().replace('\\', "/");
    let text = text.strip_prefix("./").unwrap_or(&text);
    text.trim_end_matches('/').to_owned()
}

pub fn relative(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

fn excluded(patterns: &[String], rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    patterns.iter().any(|p| match p.strip_prefix('/') {
        Some(from_root) => wildcard(from_root, rel),
        None => wildcard(p, if p.contains('/') { rel } else { name }),
    })
}

fn decode(bytes: Vec<u8>) -> Option<String> {
    let utf16 = |swap: bool| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| if swap { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return Some(utf16(false));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return Some(utf16(true));
    }
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return None; // not text
    }
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    Some(match text.strip_prefix('\u{FEFF}') {
        Some(rest) => rest.to_owned(),
        None => text,
    })
}

enum Outcome {
    Counted(FileStat),
    Unknown,
    Binary,
    TooBig,
    Unreadable,
}

fn read_file(root: &Path, path: &Path) -> Outcome {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let Some(lang) = langs::detect(&name) else {
        return Outcome::Unknown;
    };
    match std::fs::metadata(path) {
        Ok(m) if m.len() > MAX_FILE_BYTES => return Outcome::TooBig,
        Ok(_) => {}
        Err(_) => return Outcome::Unreadable,
    }
    let Ok(bytes) = std::fs::read(path) else {
        return Outcome::Unreadable;
    };
    let size = bytes.len() as u64;
    let Some(text) = decode(bytes) else {
        return Outcome::Binary;
    };
    let mut stats = count(&text, LANGS[lang].syntax);
    stats.bytes = size;
    Outcome::Counted(FileStat { path: relative(root, path), lang, stats })
}

/// Returns None if the scan was cancelled.
pub fn scan(options: &Options, progress: &Progress) -> Option<Report> {
    let start = Instant::now();
    let report = Mutex::new(Report { root: options.root.clone(), ..Default::default() });
    let root = options.root.clone();
    let patterns: Vec<String> = options
        .excludes
        .iter()
        .map(|p| clean_pattern(p))
        .filter(|p| !p.is_empty())
        .collect();

    let walker = WalkBuilder::new(&options.root)
        .hidden(false)
        .ignore(false)
        .git_global(false)
        .git_ignore(options.use_gitignore)
        .git_exclude(options.use_gitignore)
        .parents(options.use_gitignore)
        .require_git(false)
        .filter_entry(move |e| e.depth() == 0 || !excluded(&patterns, &relative(&root, e.path())))
        .build_parallel();

    walker.run(|| {
        Box::new(|entry| {
            if progress.cancel.load(Ordering::Relaxed) {
                return WalkState::Quit;
            }
            let outcome = match entry {
                Ok(e) if e.file_type().is_some_and(|t| t.is_file()) => {
                    progress.files.fetch_add(1, Ordering::Relaxed);
                    read_file(&options.root, e.path())
                }
                Ok(_) => return WalkState::Continue,
                Err(_) => Outcome::Unreadable,
            };
            let mut r = report.lock().unwrap();
            match outcome {
                Outcome::Counted(f) => r.files.push(f),
                Outcome::Unknown => r.unknown_type += 1,
                Outcome::Binary => r.binary += 1,
                Outcome::TooBig => r.too_big += 1,
                Outcome::Unreadable => r.unreadable += 1,
            }
            WalkState::Continue
        })
    });

    if progress.cancel.load(Ordering::Relaxed) {
        return None;
    }
    let mut report = report.into_inner().unwrap();
    report.files.sort_by(|a, b| a.path.cmp(&b.path));
    report.took = start.elapsed();
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn patterns() {
        assert!(wildcard("*.min.js", "App.MIN.js"));
        assert!(!wildcard("bin", "cabin"));
        assert_eq!(clean_pattern(r" .\src\old\ "), "src/old");
        let p = vec!["bin".to_owned(), "src/old".to_owned()];
        assert!(excluded(&p, "a/bin"));
        assert!(excluded(&p, "src/old"));
        assert!(!excluded(&p, "lib/src/old"));
        let p = vec![clean_pattern("/docs/")];
        assert!(excluded(&p, "docs"));
        assert!(!excluded(&p, "a/docs"));
    }

    #[test]
    fn scans_a_folder() {
        let root = std::env::temp_dir().join(format!("code-stats-test-{}", std::process::id()));
        for dir in ["src/old", "bin", "ignored"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("src/a.py"), "x = 1\n# c\n").unwrap();
        fs::write(root.join("src/old/b.py"), "x = 1\n").unwrap();
        fs::write(root.join("bin/c.py"), "x = 1\n").unwrap();
        fs::write(root.join("ignored/d.py"), "x = 1\n").unwrap();
        fs::write(root.join("photo.png"), "x").unwrap();
        fs::write(root.join("data.txt"), b"a\0b").unwrap();
        let utf16: Vec<u8> = "\u{FEFF}x = 1\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        fs::write(root.join("wide.py"), utf16).unwrap();
        fs::write(root.join(".gitignore"), "ignored/\n").unwrap();

        let mut options = Options {
            root: root.clone(),
            excludes: vec!["bin".into(), r"src\old".into()],
            use_gitignore: true,
        };
        let paths = |r: &Report| r.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
        let r = scan(&options, &Progress::default()).unwrap();
        assert_eq!(paths(&r), ["src/a.py", "wide.py"]);
        assert_eq!(r.files[1].stats.code, 1);
        assert_eq!((r.binary, r.unreadable), (1, 0));

        options.use_gitignore = false;
        options.excludes.clear();
        let r = scan(&options, &Progress::default()).unwrap();
        assert_eq!(r.files.len(), 5);
        fs::remove_dir_all(&root).unwrap();
    }

    /// Prints every file's counts, to compare with another tool:
    /// `CODE_STATS_DIR=... cargo test --release dump -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dump() {
        let root = PathBuf::from(std::env::var("CODE_STATS_DIR").unwrap());
        let options = Options { root, excludes: vec![], use_gitignore: false };
        let r = scan(&options, &Progress::default()).unwrap();
        for f in &r.files {
            let s = &f.stats;
            println!("ROW\t{}\t{}\t{}\t{}\t{}\t{}", LANGS[f.lang].name, f.path, s.lines, s.code, s.comments, s.blank);
        }
        println!("TOOK {:?} for {} files", r.took, r.files.len());
    }
}
