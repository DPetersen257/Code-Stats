#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window

mod count;
mod langs;
mod scan;
mod table;

use count::Stats;
use eframe::egui::{self, Align, Color32, Layout, RichText};
use langs::LANGS;
use scan::{Options, Progress, Report};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;
use table::{Row, Table};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1480.0, 780.0])
            .with_min_inner_size([760.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("Code Stats", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Types,
    Folders,
    Files,
}

struct Running {
    progress: Arc<Progress>,
    result: Receiver<Option<Report>>,
}

struct App {
    folder: String,
    excludes: Vec<String>,
    new_exclude: String,
    use_gitignore: bool,
    with_comments: bool,

    running: Option<Running>,
    report: Option<Report>,
    total: Stats,
    message: Option<String>,

    tab: Tab,
    only_lang: Option<usize>,
    search: String,
    table: Table,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // The usual small text is hard to read.
        cc.egui_ctx.all_styles_mut(|style| {
            style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
        });
        let mut app = Self::from_saved(|key| cc.storage.and_then(|s| s.get_string(key)));
        // `code-stats.exe C:\some\folder` scans straight away.
        if let Some(folder) = std::env::args().nth(1) {
            app.folder = folder;
            app.start_scan(&cc.egui_ctx);
        }
        app
    }

    fn from_saved(saved: impl Fn(&str) -> Option<String>) -> Self {
        let excludes = match saved("excludes") {
            Some(text) => text.lines().map(str::to_owned).collect(),
            None => scan::DEFAULT_EXCLUDES.iter().map(|s| (*s).to_owned()).collect(),
        };
        Self {
            folder: saved("folder").unwrap_or_default(),
            excludes,
            new_exclude: String::new(),
            use_gitignore: saved("gitignore").as_deref() != Some("no"),
            with_comments: true,
            running: None,
            report: None,
            total: Stats::default(),
            message: None,
            tab: Tab::Types,
            only_lang: None,
            search: String::new(),
            table: Table::default(),
        }
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        self.stop_scan();
        self.message = None;
        let root = PathBuf::from(self.folder.trim().trim_matches('"'));
        if !root.is_dir() {
            self.message = Some(format!("Can't find the folder \"{}\".", root.display()));
            return;
        }
        let options = Options {
            root,
            excludes: self.excludes.clone(),
            use_gitignore: self.use_gitignore,
        };
        let progress = Arc::new(Progress::default());
        let (sender, result) = channel();
        let (their_progress, ctx) = (progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            sender.send(scan::scan(&options, &their_progress)).ok();
            ctx.request_repaint();
        });
        self.running = Some(Running { progress, result });
    }

    fn stop_scan(&mut self) {
        if let Some(r) = self.running.take() {
            r.progress.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn collect_result(&mut self, ctx: &egui::Context) {
        let Some(running) = &self.running else { return };
        match running.result.try_recv() {
            Ok(report) => {
                self.running = None;
                if let Some(report) = report {
                    self.total = Stats::default();
                    for f in &report.files {
                        self.total.add(&f.stats);
                    }
                    let gone = |l: usize| !report.files.iter().any(|f| f.lang == l);
                    if self.only_lang.is_some_and(gone) {
                        self.only_lang = None;
                    }
                    self.report = Some(report);
                    self.rebuild_rows();
                }
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            Err(TryRecvError::Disconnected) => {
                self.running = None;
                self.message = Some("The scan stopped because of an unexpected error.".to_owned());
            }
        }
    }

    fn rebuild_rows(&mut self) {
        let Some(report) = &self.report else { return };
        let search = self.search.to_lowercase();
        let mut rows: Vec<Row> = Vec::new();
        match self.tab {
            Tab::Files => {
                for f in &report.files {
                    if self.only_lang.is_none_or(|l| l == f.lang)
                        && (search.is_empty() || f.path.to_lowercase().contains(&search))
                    {
                        rows.push(Row { name: f.path.clone(), lang: Some(f.lang), stats: f.stats });
                    }
                }
            }
            Tab::Types => {
                let mut by_lang = vec![Stats::default(); LANGS.len()];
                for f in &report.files {
                    by_lang[f.lang].add(&f.stats);
                }
                for (lang, stats) in by_lang.into_iter().enumerate() {
                    if stats.files > 0 {
                        rows.push(Row { name: LANGS[lang].name.to_owned(), lang: Some(lang), stats });
                    }
                }
            }
            Tab::Folders => {
                let mut folders = std::collections::BTreeMap::<&str, Stats>::new();
                for f in &report.files {
                    let top = f.path.split_once('/').map_or("", |(top, _)| top);
                    folders.entry(top).or_default().add(&f.stats);
                }
                for (name, stats) in folders {
                    let name = if name.is_empty() { table::ROOT_FILES } else { name };
                    rows.push(Row { name: name.to_owned(), lang: None, stats });
                }
            }
        }
        self.table.set_rows(rows, self.tab, self.with_comments);
    }

    fn exclude(&mut self, pattern: &str, ctx: &egui::Context) {
        let pattern = scan::clean_pattern(pattern);
        if pattern.is_empty() || self.excludes.contains(&pattern) {
            return;
        }
        self.excludes.push(pattern);
        self.rescan(ctx);
    }

    fn rescan(&mut self, ctx: &egui::Context) {
        if self.report.is_some() || self.running.is_some() {
            self.start_scan(ctx);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Folder");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.running.is_some() {
                    if ui.button("Cancel").clicked() {
                        self.stop_scan();
                    }
                } else {
                    let scan = egui::Button::new(RichText::new("Scan").strong());
                    if ui.add_enabled(!self.folder.trim().is_empty(), scan).clicked() {
                        self.start_scan(ui.ctx());
                    }
                }
                if ui.button("Browse…").clicked() {
                    let mut dialog = rfd::FileDialog::new().set_title("Choose a folder to scan");
                    if PathBuf::from(self.folder.trim()).is_dir() {
                        dialog = dialog.set_directory(self.folder.trim());
                    }
                    if let Some(path) = dialog.pick_folder() {
                        self.folder = path.display().to_string();
                        self.start_scan(ui.ctx());
                    }
                }
                let edit = egui::TextEdit::singleline(&mut self.folder)
                    .hint_text("Choose a folder, or drop one on this window")
                    .desired_width(f32::INFINITY);
                let edited = ui.add(edit);
                if edited.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.start_scan(ui.ctx());
                }
            });
        });
        ui.add_space(6.0);
    }

    fn skip_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.strong("Skip these");
        ui.label(RichText::new("Folder or file names. * matches anything.").small().weak());
        ui.add_space(4.0);

        let ctx = ui.ctx().clone();
        let mut add = None;
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut self.new_exclude)
                .hint_text("e.g. tests or src/old")
                .desired_width(ui.available_width() - 48.0);
            let entered = ui.add(edit).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Add").clicked() || entered {
                add = Some(std::mem::take(&mut self.new_exclude));
            }
        });
        if ui.button("Choose a subfolder…").clicked() {
            let root = PathBuf::from(self.folder.trim());
            if let Some(path) = rfd::FileDialog::new().set_directory(&root).pick_folder() {
                match path.strip_prefix(&root) {
                    Ok(rel) if !rel.as_os_str().is_empty() => {
                        add = Some(format!("/{}", rel.display()));
                    },
                    _ => self.message = Some("Pick a folder inside the one being scanned.".to_owned()),
                }
            }
        }
        if let Some(pattern) = add {
            self.exclude(&pattern, &ctx);
        }
        if ui
            .checkbox(&mut self.use_gitignore, "Skip what Git ignores")
            .on_hover_text("Leaves out files listed in .gitignore")
            .changed()
        {
            self.rescan(&ctx);
        }
        ui.separator();

        let mut remove = None;
        let mut reset = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, pattern) in self.excludes.iter().enumerate().rev() {
                ui.horizontal(|ui| {
                    if ui.small_button("×").on_hover_text("Stop skipping this").clicked() {
                        remove = Some(i);
                    }
                    ui.label(pattern);
                });
            }
            ui.add_space(6.0);
            reset = ui.small_button("Reset to the usual list").clicked();
        });
        if let Some(i) = remove {
            self.excludes.remove(i);
            self.rescan(&ctx);
        }
        if reset {
            self.excludes = scan::DEFAULT_EXCLUDES.iter().map(|s| (*s).to_owned()).collect();
            self.rescan(&ctx);
        }
    }

    fn footer(&self, ui: &mut egui::Ui) {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            if let Some(r) = &self.running {
                ui.spinner();
                ui.label(format!("Scanning… {} files", table::number(r.progress.files.load(Ordering::Relaxed))));
            } else if let Some(r) = &self.report {
                let mut parts = vec![format!("Scanned in {:.2} s", r.took.as_secs_f32())];
                for (n, what) in [
                    (r.unknown_type, "files of other types not counted"),
                    (r.binary, "not text"),
                    (r.too_big, "over 50 MB"),
                    (r.unreadable, "could not be read"),
                ] {
                    if n > 0 {
                        parts.push(format!("{} {what}", table::number(n)));
                    }
                }
                ui.label(RichText::new(parts.join("  ·  ")).weak());
            } else {
                ui.label(RichText::new("Ready").weak());
            }
        });
        ui.add_space(3.0);
    }

    fn tiles(&self, ui: &mut egui::Ui) {
        let t = &self.total;
        let (lines, chars) = table::shown(t, self.with_comments);
        let of_lines = |n: u64| format!("{} of all lines", table::percent(n, t.lines));
        let tiles = [
            ("Files", table::number(t.files), String::new()),
            (
                "Lines",
                table::number(lines),
                (if self.with_comments { "" } else { "without comments" }).to_owned(),
            ),
            ("Code lines", table::number(t.code), of_lines(t.code)),
            ("Comment lines", table::number(t.comments), of_lines(t.comments)),
            ("Blank lines", table::number(t.blank), of_lines(t.blank)),
            ("Characters", table::number(chars), table::size(t.bytes) + " on disk"),
            ("TODO / FIXME", table::number(t.todos), "in comments".to_owned()),
        ];
        ui.columns(tiles.len(), |cols| {
            for (ui, (title, value, note)) in cols.iter_mut().zip(tiles) {
                ui.label(RichText::new(title).weak());
                ui.label(RichText::new(value).size(21.0).strong());
                ui.label(RichText::new(note).small().weak());
            }
        });
    }

    fn results(&mut self, ui: &mut egui::Ui) {
        self.tiles(ui);
        ui.add_space(4.0);
        ui.separator();

        let mut changed = false;
        ui.horizontal(|ui| {
            for (tab, name) in
                [(Tab::Types, "File types"), (Tab::Folders, "Folders"), (Tab::Files, "Files")]
            {
                changed |= ui.selectable_value(&mut self.tab, tab, name).changed();
            }
            ui.separator();
            changed |= ui
                .checkbox(&mut self.with_comments, "Include comments")
                .on_hover_text("Untick to leave comments out of the line and character counts")
                .changed();
            if self.tab == Tab::Files {
                ui.separator();
                let edit = egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Find a file")
                    .desired_width(160.0);
                changed |= ui.add(edit).changed();
                if let Some(lang) = self.only_lang
                    && ui.button(format!("{}  ×", LANGS[lang].name)).on_hover_text("Show all types").clicked()
                {
                    self.only_lang = None;
                    changed = true;
                }
            }
        });
        let hint = match self.tab {
            Tab::Types => "Click a type to list its files. Click a heading to sort.",
            Tab::Folders => "Right-click a folder to skip it. Click a heading to sort.",
            Tab::Files => "Right-click a file for more. Click a heading to sort.",
        };
        ui.label(RichText::new(hint).small().weak());
        if changed {
            self.rebuild_rows();
        }

        let total_lines = table::shown(&self.total, self.with_comments).0;
        match self.table.show(ui, self.tab, self.with_comments, total_lines) {
            Some(table::Action::ShowLang(lang)) => {
                self.only_lang = Some(lang);
                self.search.clear();
                self.tab = Tab::Files;
                self.rebuild_rows();
            }
            Some(table::Action::Exclude(name)) => self.exclude(&name, ui.ctx()),
            Some(table::Action::Reveal(name)) => {
                if let Some(report) = &self.report {
                    let path = report.root.join(name.replace('/', "\\"));
                    reveal(&path);
                }
            }
            None => {}
        }
    }
}

/// Opens File Explorer with the file selected.
fn reveal(path: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .ok();
    }
    #[cfg(not(windows))]
    let _ = path;
}

impl App {
    fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.collect_result(&ctx);

        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            self.folder = path.display().to_string();
            self.start_scan(&ctx);
        }

        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("bottom").show(ui, |ui| self.footer(ui));
        egui::Panel::left("skip").default_size(215.0).min_size(170.0).show(ui, |ui| self.skip_panel(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(message) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, message);
                ui.add_space(4.0);
            }
            match &self.report {
                Some(r) if !r.files.is_empty() => self.results(ui),
                Some(_) => empty(ui, "No code files found here", "Check the list on the left. It may be skipping them."),
                None if self.running.is_some() => empty(ui, "Scanning…", ""),
                None => empty(ui, "Choose a folder to see its statistics", "Use Browse, or drop a folder on this window."),
            }
        });

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop"));
            let painter = ctx.layer_painter(layer);
            let area = ctx.content_rect();
            painter.rect_filled(area, 0.0, Color32::from_black_alpha(180));
            painter.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "Drop the folder to scan it",
                egui::FontId::proportional(24.0),
                Color32::WHITE,
            );
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("folder", self.folder.clone());
        storage.set_string("excludes", self.excludes.join("\n"));
        storage.set_string("gitignore", (if self.use_gitignore { "yes" } else { "no" }).to_owned());
    }
}

fn empty(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.35);
        ui.heading(title);
        ui.label(RichText::new(note).weak());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable as _};
    use std::fs;

    fn finish_scan(h: &mut Harness<'_, App>) {
        for _ in 0..500 {
            h.step();
            if h.state().running.is_none() {
                h.run();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the scan never finished");
    }

    #[test]
    fn clicking_through_the_window() {
        let root = std::env::temp_dir().join(format!("code-stats-window-{}", std::process::id()));
        fs::create_dir_all(root.join("lib/docs")).unwrap();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("lib/a.py"), "x = 1\n# note\n").unwrap();
        fs::write(root.join("lib/docs/b.py"), "x = 1\n").unwrap();
        fs::write(root.join("docs/c.js"), "// one\n// two\nx = 1;\n").unwrap();

        let folder = root.display().to_string();
        let app = App::from_saved(|key| (key == "folder").then(|| folder.clone()));
        let mut h = Harness::builder()
            .with_size([1400.0, 700.0])
            .build_ui_state(|ui, app: &mut App| app.show(ui), app);
        h.get_by_label("Scan").click();
        finish_scan(&mut h);
        assert_eq!((h.state().total.files, h.state().total.lines), (3, 6));

        // Leaving comments out changes the counts shown.
        h.get_by_label("Include comments").click();
        h.run();
        assert!(!h.state().with_comments);
        assert!(h.query_by_label("Comment %").is_none());
        h.get_by_label("Include comments").click();
        h.run();
        h.get_by_label("Comment %");

        // A click on a type lists its files.
        h.get_by_label("JavaScript").click();
        h.run();
        assert!(h.state().tab == Tab::Files && h.state().only_lang.is_some());
        h.get_by_label("docs/c.js");
        assert!(h.query_by_label("lib/a.py").is_none());

        // Skipping a folder from its menu leaves out only that one.
        h.get_by_label("Folders").click();
        h.run();
        h.get_by_label("docs").click_secondary();
        h.run();
        h.get_by_label("Skip this folder").click();
        h.step();
        finish_scan(&mut h);
        let paths: Vec<_> = h.state().report.as_ref().unwrap().files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["lib/a.py", "lib/docs/b.py"]);
        fs::remove_dir_all(&root).unwrap();
    }
}
