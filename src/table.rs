//! The sortable table of results.

use crate::Tab;
use crate::count::Stats;
use crate::langs::LANGS;
use eframe::egui::{self, Align, Layout, RichText, Sense};
use egui_extras::TableBuilder;
use std::cmp::Ordering;

pub const ROOT_FILES: &str = "(files in the main folder)";

pub struct Row {
    pub name: String,
    pub lang: Option<usize>,
    pub stats: Stats,
}

pub enum Action {
    ShowLang(usize),
    Exclude(String),
    Reveal(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Name,
    Type,
    Files,
    Lines,
    Share,
    Code,
    Comments,
    CommentShare,
    Blank,
    Chars,
    Size,
    Average,
    Largest,
    Longest,
    Todos,
}

use Column as C;

fn columns(tab: Tab, with_comments: bool) -> Vec<Column> {
    let all = [
        C::Name, C::Type, C::Files, C::Lines, C::Share, C::Code, C::Comments, C::CommentShare,
        C::Blank, C::Chars, C::Size, C::Average, C::Largest, C::Longest, C::Todos,
    ];
    all.into_iter()
        .filter(|c| match c {
            C::Type => tab == Tab::Files,
            C::Files | C::Average | C::Largest => tab != Tab::Files,
            C::Comments | C::CommentShare => with_comments,
            _ => true,
        })
        .collect()
}

impl Column {
    fn title(self, tab: Tab) -> &'static str {
        match self {
            C::Name => match tab {
                Tab::Types => "File type",
                Tab::Folders => "Folder",
                Tab::Files => "File",
            },
            C::Type => "Type",
            C::Files => "Files",
            C::Lines => "Lines",
            C::Share => "Share",
            C::Code => "Code",
            C::Comments => "Comments",
            C::CommentShare => "Comment %",
            C::Blank => "Blank",
            C::Chars => "Characters",
            C::Size => "Size",
            C::Average => "Avg file",
            C::Largest => "Largest file",
            C::Longest => "Longest line",
            C::Todos => "TODOs",
        }
    }

    fn help(self) -> &'static str {
        match self {
            C::Name | C::Type | C::Files => "",
            C::Lines => "Code, comment and blank lines together. Leaves comments out when they are switched off.",
            C::Share => "Share of all lines in the scan",
            C::Code => "Lines with any code on them, even if a comment follows",
            C::Comments => "Lines with only a comment",
            C::CommentShare => "Comment lines out of code and comment lines",
            C::Blank => "Empty lines",
            C::Chars => "Characters, not counting line endings",
            C::Size => "Size on disk, always with comments",
            C::Average => "Average lines per file",
            C::Largest => "Lines in the longest file, always with comments",
            C::Longest => "Characters in the longest line. Very long lines often mean generated code.",
            C::Todos => "Comment lines that say TODO or FIXME",
        }
    }

    fn value(self, s: &Stats, with_comments: bool) -> f64 {
        let (lines, chars) = shown(s, with_comments);
        let n = match self {
            C::Name | C::Type => 0,
            C::Files => s.files,
            C::Lines | C::Share => lines,
            C::Code => s.code,
            C::Comments => s.comments,
            C::CommentShare => return ratio(s.comments, s.code + s.comments),
            C::Blank => s.blank,
            C::Chars => chars,
            C::Size => s.bytes,
            C::Average => return ratio(lines, s.files),
            C::Largest => s.largest_file,
            C::Longest => s.longest_line,
            C::Todos => s.todos,
        };
        n as f64
    }

    fn text(self, row: &Row, with_comments: bool) -> String {
        let s = &row.stats;
        match self {
            C::Name => row.name.clone(),
            C::Type => row.lang.map_or(String::new(), |l| LANGS[l].name.to_owned()),
            C::Size => size(s.bytes),
            C::CommentShare => percent(s.comments, s.code + s.comments),
            _ => number(self.value(s, with_comments).round() as u64),
        }
    }

    fn is_text(self) -> bool {
        matches!(self, C::Name | C::Type)
    }
}

/// Lines and characters, with or without the comments.
pub fn shown(s: &Stats, with_comments: bool) -> (u64, u64) {
    if with_comments {
        (s.lines, s.chars)
    } else {
        (s.lines - s.comments, s.chars - s.comment_chars)
    }
}

fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 { 0.0 } else { part as f64 / whole as f64 }
}

pub fn percent(part: u64, whole: u64) -> String {
    format!("{:.1}%", 100.0 * ratio(part, whole))
}

/// 1234567 as 1,234,567
pub fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", b / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MB", b / 1_048_576.0),
        _ => format!("{:.1} GB", b / 1_073_741_824.0),
    }
}

pub struct Table {
    rows: Vec<Row>,
    sort: Column,
    descending: bool,
}

impl Default for Table {
    fn default() -> Self {
        Self { rows: Vec::new(), sort: Column::Lines, descending: true }
    }
}

impl Table {
    pub fn set_rows(&mut self, rows: Vec<Row>, tab: Tab, with_comments: bool) {
        self.rows = rows;
        if !columns(tab, with_comments).contains(&self.sort) {
            self.sort = Column::Lines;
            self.descending = true;
        }
        self.sort_rows(with_comments);
    }

    fn sort_rows(&mut self, with_comments: bool) {
        let (sort, descending) = (self.sort, self.descending);
        self.rows.sort_by(|a, b| {
            let order = if sort.is_text() {
                let key = |r: &Row| sort.text(r, with_comments).to_lowercase();
                key(a).cmp(&key(b))
            } else {
                let key = |r: &Row| sort.value(&r.stats, with_comments);
                key(a).partial_cmp(&key(b)).unwrap_or(Ordering::Equal)
            };
            let order = if descending { order.reverse() } else { order };
            order.then_with(|| a.name.cmp(&b.name))
        });
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        tab: Tab,
        with_comments: bool,
        total_lines: u64,
    ) -> Option<Action> {
        let columns = columns(tab, with_comments);
        let mut action = None;
        let mut clicked = None;
        let row_height = ui.spacing().interact_size.y.max(20.0);

        egui::ScrollArea::horizontal().show(ui, |ui| {
            // Each tab keeps its own column widths.
            ui.push_id((tab as u8, with_comments), |ui| {
                let mut builder = TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .sense(Sense::click())
                    .auto_shrink([false, false])
                    .min_scrolled_height(0.0)
                    .cell_layout(Layout::left_to_right(Align::Center));
                for c in &columns {
                    let width = match c {
                        C::Name if tab == Tab::Files => 300.0,
                        C::Name => 150.0,
                        C::Type => 100.0,
                        C::Share => 85.0,
                        C::Blank | C::Size | C::Average => 66.0,
                        C::Chars | C::Longest | C::Largest => 88.0,
                        C::Files | C::Todos => 55.0,
                        _ => 76.0,
                    };
                    let spec = egui_extras::Column::initial(width).at_least(45.0).clip(true);
                    builder = builder.column(spec);
                }
                builder
                    .header(24.0, |mut header| {
                        for c in &columns {
                            header.col(|ui| {
                                let mut title = c.title(tab).to_owned();
                                if *c == self.sort {
                                    title += if self.descending { " ⏷" } else { " ⏶" };
                                }
                                let label = egui::Label::new(RichText::new(title).strong())
                                    .selectable(false)
                                    .sense(Sense::click())
                                    .truncate();
                                let mut response = aligned(ui, *c, |ui| ui.add(label));
                                if !c.help().is_empty() {
                                    response = response.on_hover_text(c.help());
                                }
                                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    clicked = Some(*c);
                                }
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(row_height, self.rows.len(), |mut table_row| {
                            let row = &self.rows[table_row.index()];
                            for c in &columns {
                                table_row.col(|ui| {
                                    if *c == C::Share {
                                        let lines = shown(&row.stats, with_comments).0;
                                        share_bar(ui, ratio(lines, total_lines) as f32);
                                        return;
                                    }
                                    let label = egui::Label::new(c.text(row, with_comments))
                                        .selectable(false)
                                        .truncate();
                                    aligned(ui, *c, |ui| ui.add(label));
                                });
                            }
                            let response = table_row.response();
                            match tab {
                                Tab::Types => {
                                    if response.clicked() {
                                        action = row.lang.map(Action::ShowLang);
                                    }
                                }
                                Tab::Folders if row.name == ROOT_FILES => {}
                                Tab::Folders | Tab::Files => {
                                    response.context_menu(|ui| {
                                        if ui.button("Show in File Explorer").clicked() {
                                            action = Some(Action::Reveal(row.name.clone()));
                                        }
                                        let what = if tab == Tab::Files { "file" } else { "folder" };
                                        if ui.button(format!("Skip this {what}")).clicked() {
                                            action = Some(Action::Exclude(format!("/{}", row.name)));
                                        }
                                    });
                                }
                            }
                        });
                    });
            });
        });

        if let Some(c) = clicked {
            // Names read best from A to Z, numbers from the biggest down.
            self.descending = if c == self.sort { !self.descending } else { !c.is_text() };
            self.sort = c;
            self.sort_rows(with_comments);
        }
        action
    }
}

fn aligned<R>(ui: &mut egui::Ui, c: Column, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if c.is_text() {
        add(ui)
    } else {
        ui.with_layout(Layout::right_to_left(Align::Center), add).inner
    }
}

fn share_bar(ui: &mut egui::Ui, share: f32) {
    let (area, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let mut bar = area.shrink2(egui::vec2(2.0, 4.0));
    let fill = ui.visuals().selection.bg_fill;
    ui.painter().rect_filled(bar, 2.0, ui.visuals().faint_bg_color);
    bar.set_width(bar.width() * share.clamp(0.0, 1.0));
    ui.painter().rect_filled(bar, 2.0, fill);
    ui.painter().text(
        area.right_center() - egui::vec2(6.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        format!("{:.1}%", share * 100.0),
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().strong_text_color(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(number(0), "0");
        assert_eq!(number(999), "999");
        assert_eq!(number(1234567), "1,234,567");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(percent(1, 0), "0.0%");
    }
}
