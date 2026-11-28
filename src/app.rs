//! The zd-lore application: stage 3 of docs/IMPLEMENTATION.md
//! (viewing). Books open from the file menu or the command line, the
//! gutter identifies the loaded book, the left pane lists entries and
//! the right pane shows the selected entry's fields read-only,
//! grouped per docs/PLAN.md (right pane). Editing follows in stage 4.

use crate::book::{
    Book, BookType, CharacterExtensions, WorldEntry,
};
use clap::Parser;
use eframe::egui::{
    self, CentralPanel, Modal, RichText, ScrollArea, ViewportCommand,
};
use std::path::{Path, PathBuf};

use crate::version::Version;

/// Viewer and editor for SillyTavern and AICC lorebooks.
#[derive(Parser, Debug)]
#[command(
    name = "zd-lore",
    version, // sets the version string from Cargo.toml; the built-in
             // -V flag is disabled so a lowercase -v can be defined
             // below. The sync test in version.rs guarantees the
             // manifest matches version.rs.
    disable_version_flag = true,
    about = "Viewer and editor for SillyTavern and AICC lorebooks"
)]
pub struct Cli {
    /// Print version
    #[arg(short = 'v', long = "version", action = clap::ArgAction::Version)]
    version_flag: (),

    /// Lorebook JSON file to open at startup.
    pub file: Option<PathBuf>,
}

/// The application state: at most one loaded book (docs/PLAN.md,
/// visual layout).
struct LoreApp {
    /// The loaded lorebook, if any.
    book: Option<Book>,
    /// Where it came from; the gutter shows the full path.
    book_path: Option<PathBuf>,
    /// Which entry the left pane has selected (index into the display
    /// order).
    selected: Option<usize>,
    /// Whether the loaded book has unsaved changes (drives the gutter
    /// asterisk; only editing can set it, from stage 4 on).
    dirty: bool,
    /// Message for the error dialog (bad file argument, failed open,
    /// invalid JSON); docs/PLAN.md: raise dialog, don't crash.
    error: Option<String>,
    /// Whether the modal About dialog is open.
    about_open: bool,
    /// The current status bar message.
    status: String,
}

impl LoreApp {
    fn new(args: Cli) -> Self {
        let mut app = LoreApp {
            book: None,
            book_path: None,
            selected: None,
            dirty: false,
            error: None,
            about_open: false,
            status: "ready".to_string(),
        };
        if let Some(path) = args.file {
            app.open_path(&path);
        }
        app
    }

    /// Open a lorebook from disk, updating state and status. Failures
    /// raise the error dialog instead of crashing.
    fn open_path(&mut self, path: &Path) {
        match Book::from_path(path) {
            Ok(book) => {
                let count = book.entry_count();
                self.book = Some(book);
                self.book_path = Some(path.to_path_buf());
                self.selected = None;
                self.dirty = false;
                self.status = format!("opened {} ({} entries)", path.display(), count);
            }
            Err(error) => {
                self.error = Some(error.to_string());
                self.status = error.to_string();
            }
        }
    }

    /// The name shown in the gutter: the book's own name if the format
    /// stores one, otherwise the file name without extension.
    fn book_display_name(&self) -> String {
        if let Some(name) = self.book.as_ref().and_then(Book::book_name) {
            return name.to_string();
        }
        self.book_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_default()
    }

    /// The gutter label: book type, dirty asterisk (or blank space),
    /// book name, file path (docs/PLAN.md, visual layout).
    fn gutter_label(&self) -> String {
        let Some(book) = &self.book else {
            return String::new();
        };
        let type_word = match book.book_type() {
            BookType::World => "World",
            BookType::Character => "Character",
        };
        let asterisk = if self.dirty { "*" } else { " " };
        let path = self
            .book_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        format!(
            "{type_word}{asterisk} {}   {}",
            self.book_display_name(),
            path
        )
    }

    /// The status bar message.
    fn status_message(&self) -> String {
        self.status.clone()
    }

    /// Display order of left-pane entries: world books by
    /// `displayIndex`, character books in file (array) order
    /// (docs/PLAN.md, left pane).
    fn display_order(&self) -> Vec<usize> {
        let Some(book) = &self.book else {
            return Vec::new();
        };
        match book {
            Book::World(world) => {
                let mut order: Vec<usize> = (0..world.entries.len()).collect();
                order.sort_by_key(|&index| {
                    let entry = world.entries.values().nth(index).expect("index in range");
                    (entry.displayIndex, entry.uid)
                });
                order
            }
            Book::Character(character) => (0..character.entries.len()).collect(),
        }
    }

    /// The name shown for an entry in the left pane: the UI title
    /// where the format has one (world: `comment`; character: `name`
    /// or `comment`), falling back to the first key or the id.
    fn entry_name(&self, index: usize) -> String {
        let Some(book) = &self.book else {
            return String::new();
        };
        match book {
            Book::World(world) => {
                let entry = world.entries.values().nth(index).expect("index in range");
                title_or(
                    Some(entry.comment.as_str()),
                    entry.key.first(),
                    entry.uid,
                )
            }
            Book::Character(character) => {
                let entry = &character.entries[index];
                let title = entry
                    .name
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .or_else(|| {
                        entry
                            .comment
                            .as_deref()
                            .filter(|comment| !comment.is_empty())
                    });
                title_or(title, entry.keys.first(), entry.id.unwrap_or(0))
            }
        }
    }

    /// The error dialog (docs/PLAN.md: error handling).
    fn error_modal(&mut self, ui: &mut egui::Ui) {
        let Some(message) = self.error.clone() else {
            return;
        };
        let response = Modal::new(ui.make_persistent_id("error_modal")).show(ui.ctx(), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.strong("zd-lore");
                ui.add_space(4.0);
                let warn = ui.visuals().warn_fg_color;
                ui.colored_label(warn, message);
                ui.add_space(8.0);
                if ui.button("OK").clicked() {
                    ui.close();
                }
                ui.add_space(4.0);
            });
        });
        if response.should_close() {
            self.error = None;
        }
    }

    /// The modal About dialog (name and version; the update check is
    /// stage 7).
    fn about_modal(&mut self, ui: &mut egui::Ui) {
        if !self.about_open {
            return;
        }
        let response = Modal::new(ui.make_persistent_id("about_modal")).show(ui.ctx(), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.heading("zd-lore");
                ui.add_space(4.0);
                ui.label(format!("Version {}", Version::CURRENT.as_string()));
                ui.weak("A cross-platform viewer and editor for SillyTavern and AICC lorebooks");
                ui.add_space(8.0);
                if ui.button("Close").clicked() {
                    ui.close();
                }
                ui.add_space(4.0);
            });
        });
        if response.should_close() {
            self.about_open = false;
        }
    }

    /// The menu bar. Open works from stage 3; the remaining items
    /// arrive with their stages (greyed out until then).
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add_enabled(false, egui::Button::new("New...")).clicked() {
                    ui.close();
                }
                if ui.button("Open").clicked() {
                    ui.close();
                    // The dialog blocks until the user picks a file or
                    // cancels; the result is applied immediately.
                    if let Some(path) =
                        rfd::FileDialog::new().add_filter("Lorebook JSON", &["json"]).pick_file()
                    {
                        self.open_path(&path);
                    }
                }
                if ui.add_enabled(false, egui::Button::new("Save")).clicked() {
                    ui.close();
                }
                if ui.add_enabled(false, egui::Button::new("Save As...")).clicked() {
                    ui.close();
                }
                ui.separator();
                if ui
                    .add_enabled(false, egui::Button::new("Convert to world book\u{2026}"))
                    .clicked()
                {
                    ui.close();
                }
                if ui
                    .add_enabled(false, egui::Button::new("Convert to character book\u{2026}"))
                    .clicked()
                {
                    ui.close();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.close();
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("About").clicked() {
                    self.about_open = true;
                    ui.close();
                }
            });
        });
    }

    /// The left pane: the scrollable list of entry names; selecting an
    /// entry shows its fields in the right pane.
    fn entries_pane(&mut self, ui: &mut egui::Ui) {
        ui.heading("Entries");
        ScrollArea::vertical().show(ui, |ui| {
            let Some(book) = &self.book else {
                ui.label(RichText::new("no book loaded").weak());
                return;
            };
            if book.entry_count() == 0 {
                ui.label(RichText::new("no entries").weak());
                return;
            }
            let row_width = ui.available_width();
            for position in self.display_order() {
                let name = self.entry_name(position);
                let row = ui
                    .allocate_ui_with_layout(
                        egui::vec2(row_width, ui.spacing().interact_size.y),
                        egui::Layout::top_down_justified(egui::Align::LEFT),
                        |ui| ui.selectable_label(self.selected == Some(position), name),
                    )
                    .inner;
                if row.clicked() {
                    self.selected = Some(position);
                }
            }
        });
    }

    /// The right pane: the selected entry's fields, read-only,
    /// grouped (docs/PLAN.md: core / trigger / placement / recursion /
    /// metadata).
    fn detail_pane(&mut self, ui: &mut egui::Ui) {
        let Some(book) = &self.book else {
            ui.label(RichText::new("select an entry to view its fields").weak());
            return;
        };
        let Some(selected) = self.selected else {
            ui.label(RichText::new("select an entry on the left to view its fields").weak());
            return;
        };
        ScrollArea::vertical().show(ui, |ui| {
            let groups = match book {
                Book::World(world) => {
                    let entry = world.entries.values().nth(selected).expect("index in range");
                    world_entry_groups(entry)
                }
                Book::Character(character) => {
                    let entry = &character.entries[selected];
                    character_entry_groups(entry)
                }
            };
            for (group, rows) in groups {
                ui.add_space(8.0);
                ui.strong(group);
                egui::Grid::new(group)
                    .num_columns(2)
                    .spacing([12.0, 2.0])
                    .show(ui, |ui| {
                        for (label, value) in rows {
                            // Vertical-align-top cells: horizontal
                            // layout anchored to the top of the row,
                            // so labels line up with the first line
                            // of multi-line values (e.g. wrapped
                            // content).
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(label).weak())
                                        .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            });
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                                ui.add(egui::Label::new(value).wrap_mode(egui::TextWrapMode::Wrap));
                            });
                            ui.end_row();
                        }
                    });
            }
        });
    }

    /// The status bar: status message on the left, version on the
    /// right.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(self.status_message());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(Version::CURRENT.as_string()).weak());
                });
            });
        });
    }
}

/// Left-pane title helper: the title if non-empty, else the first
/// key, else `#id`.
fn title_or(title: Option<&str>, first_key: Option<&String>, id: i64) -> String {
    if let Some(title) = title.filter(|title| !title.is_empty()) {
        return title.to_string();
    }
    if let Some(key) = first_key.filter(|key| !key.is_empty()) {
        return key.clone();
    }
    format!("#{id}")
}

/// Formats `Some` values, rendering `None` as an em dash (the
/// nullable fields use "use global" semantics; a plain dash keeps the
/// read-only view honest until the stage 4 tri-state widget).
fn opt<T: std::fmt::Display>(value: Option<T>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "\u{2014}".to_string(),
    }
}

/// Formats a string list the way the left pane and detail view expect.
fn keys(value: &[String]) -> String {
    if value.is_empty() {
        "\u{2014}".to_string()
    } else {
        value.join(", ")
    }
}

/// Boolean as lowercase text ("true"/"false"), not Rust's
/// "true"/"false" with a leading capital from Display of bool — bool
/// Display already is lowercase, but this keeps the intent explicit.
fn flag(value: bool) -> String {
    if value {
        "true".to_string()
    } else {
        "false".to_string()
    }
}

/// docs/book_world.md selectiveLogic: 0 AND ANY, 1 NOT ALL, 2 NOT ANY,
/// 3 AND ALL.
fn selective_logic(value: i64) -> String {
    match value {
        0 => "0 (AND ANY)".to_string(),
        1 => "1 (NOT ALL)".to_string(),
        2 => "2 (NOT ANY)".to_string(),
        3 => "3 (AND ALL)".to_string(),
        other => format!("{other}"),
    }
}

/// docs/book_world.md position: 0-7.
fn world_position(value: i64) -> String {
    let name = match value {
        0 => "Before Char Defs",
        1 => "After Char Defs",
        2 => "Top of Author's Note",
        3 => "Bottom of Author's Note",
        4 => "@ Depth",
        5 => "Top of Example Messages",
        6 => "Bottom of Example Messages",
        7 => "Outlet",
        _ => return format!("{value}"),
    };
    format!("{value} ({name})")
}

/// docs/book_world.md role: 0 System, 1 User, 2 Assistant, null
/// default.
fn role(value: Option<i64>) -> String {
    match value {
        Some(0) => "0 (System)".to_string(),
        Some(1) => "1 (User)".to_string(),
        Some(2) => "2 (Assistant)".to_string(),
        Some(other) => format!("{other}"),
        None => "\u{2014} (default)".to_string(),
    }
}

/// The grouped, read-only rows for a world book entry.
fn world_entry_groups(entry: &WorldEntry) -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    vec![
        (
            "core",
            vec![
                ("uid", entry.uid.to_string()),
                ("comment", opt(Some(entry.comment.clone()))),
                ("content", entry.content.clone()),
                ("key", keys(&entry.key)),
            ],
        ),
        (
            "trigger",
            vec![
                ("keysecondary", keys(&entry.keysecondary)),
                ("selective", flag(entry.selective)),
                ("selectiveLogic", selective_logic(entry.selectiveLogic)),
                ("constant", flag(entry.constant)),
                ("vectorized", flag(entry.vectorized)),
                ("disable", flag(entry.disable)),
                ("probability", entry.probability.to_string()),
                ("useProbability", flag(entry.useProbability)),
                ("scanDepth", opt(entry.scanDepth)),
                ("caseSensitive", opt(entry.caseSensitive)),
                ("matchWholeWords", opt(entry.matchWholeWords)),
            ],
        ),
        (
            "placement",
            vec![
                ("order", entry.order.to_string()),
                ("position", world_position(entry.position)),
                ("depth", entry.depth.to_string()),
                ("role", role(entry.role)),
            ],
        ),
        (
            "recursion",
            vec![
                ("excludeRecursion", flag(entry.excludeRecursion)),
                ("preventRecursion", flag(entry.preventRecursion)),
                ("delayUntilRecursion", flag(entry.delayUntilRecursion)),
            ],
        ),
        (
            "metadata",
            vec![
                ("group", opt(Some(entry.group.clone()))),
                ("groupOverride", flag(entry.groupOverride)),
                ("groupWeight", entry.groupWeight.to_string()),
                ("useGroupScoring", opt(entry.useGroupScoring)),
                ("sticky", entry.sticky.to_string()),
                ("cooldown", entry.cooldown.to_string()),
                ("delay", entry.delay.to_string()),
                ("addMemo", flag(entry.addMemo)),
                ("displayIndex", entry.displayIndex.to_string()),
                ("automationId", opt(Some(entry.automationId.clone()))),
            ],
        ),
    ]
}

/// Reads an extension field that may be stored under several spellings
/// (typed field first, then the extra map). Returns a display string.
fn ext_pick<F, T>(
    extensions: &CharacterExtensions,
    typed: F,
    names: &[&str],
    format: fn(T) -> String,
) -> String
where
    F: Fn(&CharacterExtensions) -> Option<T>,
    T: serde::de::DeserializeOwned + 'static,
{
    if let Some(value) = typed(extensions) {
        return format(value);
    }
    for name in names {
        if let Some(value) = extensions.extra.get(*name) {
            if let Ok(value) = serde_json::from_value::<T>(value.clone()) {
                return format(value);
            }
        }
    }
    "\u{2014}".to_string()
}

/// The grouped, read-only rows for a character book entry.
fn character_entry_groups(
    entry: &crate::book::CharacterEntry,
) -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    let empty = CharacterExtensions::default();
    let extensions = entry.extensions.as_ref().unwrap_or(&empty);
    let position_root = entry.position.as_ref().map(|position| match position {
        crate::book::BookPosition::Int(value) => world_position(*value),
        crate::book::BookPosition::Str(text) if text.is_empty() => "\u{2014}".to_string(),
        crate::book::BookPosition::Str(text) => text.clone(),
    });
    vec![
        (
            "core",
            vec![
                ("id", opt(entry.id)),
                ("name", opt(entry.name.clone())),
                ("comment", opt(entry.comment.clone())),
                ("content", entry.content.clone()),
                ("keys", keys(&entry.keys)),
            ],
        ),
        (
            "trigger",
            vec![
                ("secondary_keys", keys(entry.secondary_keys.as_deref().unwrap_or(&[]))),
                ("selective", flag(entry.selective)),
                ("constant", flag(entry.constant)),
                ("enabled", flag(entry.enabled)),
                ("use_regex", opt(entry.use_regex)),
                ("case_sensitive", opt(entry.case_sensitive)),
                ("priority", opt(entry.priority)),
                (
                    "selectiveLogic",
                    ext_pick(extensions, |e| e.selectiveLogic, &["selectiveLogic"], selective_logic),
                ),
                (
                    "probability",
                    ext_pick(extensions, |e| e.probability, &["probability"], |value| value
                        .to_string()),
                ),
                (
                    "useProbability",
                    ext_pick(extensions, |e| e.useProbability, &["useProbability"], flag),
                ),
            ],
        ),
        (
            "placement",
            vec![
                ("insertion_order", entry.insertion_order.to_string()),
                ("position", opt(position_root)),
                (
                    "extensions.position",
                    ext_pick(extensions, |e| e.position, &["position"], |value| value.to_string()),
                ),
                (
                    "extensions.depth",
                    ext_pick(extensions, |e| e.depth, &["depth"], |value| value.to_string()),
                ),
                (
                    "extensions.role",
                    ext_pick(extensions, |e| e.role, &["role"], |value| value.to_string()),
                ),
            ],
        ),
        (
            "recursion",
            vec![
                (
                    "exclude_recursion",
                    ext_pick(
                        extensions,
                        |e| e.exclude_recursion,
                        &["exclude_recursion", "excludeRecursion"],
                        flag,
                    ),
                ),
                (
                    "prevent_recursion",
                    ext_pick(
                        extensions,
                        |e| e.prevent_recursion,
                        &["prevent_recursion", "preventRecursion"],
                        flag,
                    ),
                ),
                (
                    "delay_until_recursion",
                    ext_pick(
                        extensions,
                        |e| e.delay_until_recursion,
                        &["delay_until_recursion", "delayUntilRecursion"],
                        flag,
                    ),
                ),
            ],
        ),
        (
            "metadata",
            vec![
                (
                    "group",
                    ext_pick(extensions, |e| e.group.clone(), &["group"], |value| value),
                ),
                (
                    "group_override",
                    ext_pick(
                        extensions,
                        |e| e.group_override,
                        &["group_override", "groupOverride"],
                        flag,
                    ),
                ),
                (
                    "group_weight",
                    ext_pick(
                        extensions,
                        |e| e.group_weight,
                        &["group_weight", "groupWeight"],
                        |value| value.to_string(),
                    ),
                ),
                (
                    "use_group_scoring",
                    ext_pick(
                        extensions,
                        |e| e.use_group_scoring,
                        &["use_group_scoring", "useGroupScoring"],
                        |value| value.to_string(),
                    ),
                ),
                (
                    "scan_depth",
                    ext_pick(
                        extensions,
                        |e| e.scan_depth,
                        &["scan_depth", "scanDepth"],
                        |value| value.to_string(),
                    ),
                ),
                (
                    "vectorized",
                    ext_pick(extensions, |e| e.vectorized, &["vectorized"], flag),
                ),
                (
                    "sticky",
                    ext_pick(extensions, |e| e.sticky, &["sticky"], |value| value.to_string()),
                ),
                (
                    "cooldown",
                    ext_pick(extensions, |e| e.cooldown, &["cooldown"], |value| value
                        .to_string()),
                ),
                (
                    "delay",
                    ext_pick(extensions, |e| e.delay, &["delay"], |value| value.to_string()),
                ),
                (
                    "display_index",
                    ext_pick(
                        extensions,
                        |e| e.display_index,
                        &["display_index", "displayIndex"],
                        |value| value.to_string(),
                    ),
                ),
                (
                    "automation_id",
                    ext_pick(
                        extensions,
                        |e| e.automation_id.clone(),
                        &["automation_id", "automationId"],
                        |value| value,
                    ),
                ),
            ],
        ),
    ]
}

impl eframe::App for LoreApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Menu bar at the very top.
        egui::Panel::top("menu_bar").show(ui, |ui| {
            self.menu_bar(ui);
        });

        // Gutter beneath the menu bar: book type, dirty asterisk,
        // book name, file path (docs/PLAN.md, visual layout).
        egui::Panel::top("gutter").show(ui, |ui| {
            ui.set_min_height(ui.spacing().interact_size.y);
            ui.horizontal(|ui| {
                ui.label(self.gutter_label());
            });
        });

        // Status bar at the bottom of the window (added before the
        // panes; panel order determines layout).
        self.status_bar(ui);

        // Left pane: entry names; right pane: detail fields of the
        // selected entry.
        egui::Panel::left("entries")
            .resizable(true)
            .min_size(180.0)
            .default_size(260.0)
            .show(ui, |ui| {
                self.entries_pane(ui);
            });

        CentralPanel::default().show(ui, |ui| {
            self.detail_pane(ui);
        });

        // Modals last, so they sit above everything else.
        self.about_modal(ui);
        self.error_modal(ui);
    }
}

pub fn run() -> eframe::Result {
    let args = Cli::parse();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("zd-lore")
            .with_app_id("zd-lore")
            .with_inner_size([1000.0, 650.0]),
        ..Default::default()
    };
    eframe::run_native(
        "zd-lore",
        options,
        Box::new(move |_cc| Ok(Box::new(LoreApp::new(args)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{CharacterBook, WorldBook};

    fn app_with(book: Book) -> LoreApp {
        let mut app = LoreApp {
            book: Some(book),
            book_path: Some(PathBuf::from("/tmp/book.json")),
            selected: None,
            dirty: false,
            error: None,
            about_open: false,
            status: String::new(),
        };
        app.status = app.gutter_label();
        app
    }

    fn sample_world() -> WorldBook {
        let text = r#"{
            "entries": {
                "7": { "uid": 7, "key": ["zeta"], "content": "z",
                       "comment": "Second", "displayIndex": 1 },
                "3": { "uid": 3, "key": ["alpha"], "content": "a",
                       "comment": "", "displayIndex": 0 }
            }
        }"#;
        match Book::from_str(text).expect("parse") {
            Book::World(world) => world,
            _ => panic!("expected world book"),
        }
    }

    fn sample_character() -> CharacterBook {
        let text = r#"{
            "name": "Sample",
            "entries": [
                { "id": 0, "keys": ["k"], "content": "c", "enabled": true,
                  "insertion_order": 100, "name": "First" },
                { "id": 1, "keys": [], "content": "c", "enabled": true,
                  "insertion_order": 100 }
            ]
        }"#;
        match Book::from_str(text).expect("parse") {
            Book::Character(character) => character,
            _ => panic!("expected character book"),
        }
    }

    #[test]
    fn world_books_order_by_display_index() {
        let app = app_with(Book::World(sample_world()));
        // displayIndex 0 (uid 3) before displayIndex 1 (uid 7),
        // regardless of dictionary order.
        assert_eq!(app.display_order(), vec![0, 1]);
        assert_eq!(app.entry_name(0), "alpha");
        assert_eq!(app.entry_name(1), "Second");
        // The untitled entry falls back to its first key.
    }

    #[test]
    fn world_books_order_survives_dictionary_order() {
        // Same book with the dictionary written in reverse key order:
        // the display order must not change.
        let text = r#"{
            "entries": {
                "7": { "uid": 7, "key": ["zeta"], "content": "z",
                       "comment": "Second", "displayIndex": 1 },
                "3": { "uid": 3, "key": ["alpha"], "content": "a",
                       "comment": "", "displayIndex": 0 }
            }
        }"#;
        let app = app_with(Book::from_str(text).expect("parse"));
        let order = app.display_order();
        let names: Vec<String> = order.iter().map(|&i| app.entry_name(i)).collect();
        assert_eq!(names, vec!["alpha", "Second"]);
    }

    #[test]
    fn character_books_keep_array_order() {
        let app = app_with(Book::Character(sample_character()));
        assert_eq!(app.display_order(), vec![0, 1]);
        assert_eq!(app.entry_name(0), "First");
        // The untitled entry falls back to its id.
        assert_eq!(app.entry_name(1), "#1");
    }

    #[test]
    fn gutter_shows_type_name_and_path() {
        let app = app_with(Book::Character(sample_character()));
        assert_eq!(
            app.gutter_label(),
            "Character  Sample   /tmp/book.json"
        );
        let app = app_with(Book::World(sample_world()));
        // A world book has no name field; the file stem is used.
        assert_eq!(app.gutter_label(), "World  book   /tmp/book.json");
    }

    #[test]
    fn detail_groups_cover_both_formats() {
        let app = app_with(Book::World(sample_world()));
        let groups = match &app.book {
            Some(Book::World(world)) => {
                world_entry_groups(world.entries.values().next().expect("entry"))
            }
            _ => panic!(),
        };
        assert_eq!(groups.len(), 5);
        let names: Vec<&str> = groups.iter().map(|(group, _)| *group).collect();
        assert_eq!(
            names,
            vec!["core", "trigger", "placement", "recursion", "metadata"]
        );

        let app = app_with(Book::Character(sample_character()));
        let groups = match &app.book {
            Some(Book::Character(character)) => {
                character_entry_groups(&character.entries[0])
            }
            _ => panic!(),
        };
        assert_eq!(groups.len(), 5);
    }
}
