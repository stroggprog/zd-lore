//! The zd-lore application: stage 4 of docs/IMPLEMENTATION.md
//! (editing). The right pane edits the selected entry (all fields
//! except the id; nullable fields get a "use global" state), the
//! asterisk tracks unsaved changes, Save/Save As write the book back
//! in its own format, and quitting, opening or creating over unsaved
//! changes prompts first. Viewing arrived in stage 3; new-book
//! creation follows in stage 5.

use crate::book::{
    Book, BookPosition, BookType, CharacterEntry, CharacterExtensions, WorldEntry,
};
use clap::Parser;
use eframe::egui::{
    self, CentralPanel, Label, Modal, RichText, ScrollArea, TextEdit, ViewportCommand,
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

/// An action awaiting confirmation while the book has unsaved changes
/// (docs/PLAN.md, abandoning edited lorebook).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingAction {
    Quit,
    Open,
}

/// The outcome of a tri-state row: no change, switched to "use
/// global" (cleared), or set to a concrete value.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Tri<T> {
    NoChange,
    Cleared,
    Set(T),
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
    /// Whether the loaded book has unsaved changes (gutter asterisk,
    /// save enablement, discard prompts).
    dirty: bool,
    /// Message for the error dialog (bad file argument, failed open,
    /// invalid JSON); docs/PLAN.md: raise dialog, don't crash.
    error: Option<String>,
    /// Whether the modal About dialog is open.
    about_open: bool,
    /// An action waiting for the unsaved-changes confirmation.
    pending: Option<PendingAction>,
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
            pending: None,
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

    /// The native open dialog; loading happens when the user picks a
    /// file.
    fn request_open_dialog(&mut self) {
        if let Some(path) =
            rfd::FileDialog::new().add_filter("Lorebook JSON", &["json"]).pick_file()
        {
            self.open_path(&path);
        }
    }

    /// Save to the book's current path. A loaded book always has a
    /// path in stage 4 (new books arrive in stage 5); for robustness a
    /// pathless save falls back to the Save As dialog.
    fn save_from_menu(&mut self) {
        if let Some(path) = self.book_path.clone() {
            self.save_to(&path);
        } else {
            self.save_as_flow();
        }
    }

    /// Save to a specific path, updating dirty state and status.
    fn save_to(&mut self, path: &Path) {
        let Some(book) = self.book.as_ref() else {
            return;
        };
        match book.save_to_path(path) {
            Ok(()) => {
                self.dirty = false;
                self.status =
                    format!("saved {} ({} entries)", path.display(), book.entry_count());
            }
            Err(error) => {
                self.error = Some(error.to_string());
                self.status = error.to_string();
            }
        }
    }

    /// The Save As dialog: pick a destination, then save there. The
    /// chosen path becomes the book's path. Returns whether the save
    /// happened (the user may refuse the dialog).
    fn save_as_flow(&mut self) -> bool {
        if self.book.is_none() {
            return false;
        }
        let suggested = format!("{}.json", self.book_display_name());
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Lorebook JSON", &["json"])
            .set_file_name(&suggested)
            .save_file()
        else {
            return false;
        };
        // Ensure a .json extension even if the user typed a bare name.
        let mut path = path;
        if path.extension().is_none() {
            path.set_extension("json");
        }
        self.book_path = Some(path.clone());
        self.save_to(&path);
        !self.dirty
    }

    /// Append a new entry with the next free id and the spec defaults
    /// (docs/book_world.md, docs/book_character.md), select it and
    /// mark the book dirty.
    fn add_entry(&mut self) {
        let Some(book) = &mut self.book else {
            return;
        };
        match book {
            Book::World(world) => {
                let next_uid = world.entries.keys().copied().max().map_or(0, |key| key + 1);
                let next_display = world
                    .entries
                    .values()
                    .map(|entry| entry.displayIndex)
                    .max()
                    .unwrap_or(-1)
                    + 1;
                let entry = WorldEntry {
                    uid: next_uid as i64,
                    addMemo: true,
                    order: 100,
                    probability: 100,
                    useProbability: true,
                    depth: 4,
                    groupWeight: 100,
                    displayIndex: next_display,
                    ..WorldEntry::default()
                };
                world.entries.insert(next_uid, entry);
                self.selected = Some(world.entries.len().saturating_sub(1));
                self.status = format!("added entry #{}", next_uid);
            }
            Book::Character(character) => {
                let next_id = character
                    .entries
                    .iter()
                    .filter_map(|entry| entry.id)
                    .max()
                    .map_or(0, |id| id + 1);
                let next_display = character
                    .entries
                    .iter()
                    .filter_map(|entry| {
                        entry.extensions.as_ref().and_then(|extensions| extensions.display_index)
                    })
                    .max()
                    .unwrap_or(-1)
                    + 1;
                character.entries.push(CharacterEntry {
                    id: Some(next_id),
                    enabled: true,
                    insertion_order: 100,
                    priority: Some(10),
                    use_regex: Some(true),
                    extensions: Some(CharacterExtensions {
                        display_index: Some(next_display),
                        probability: Some(100),
                        useProbability: Some(true),
                        ..CharacterExtensions::default()
                    }),
                    ..CharacterEntry::default()
                });
                self.selected = Some(character.entries.len().saturating_sub(1));
                self.status = format!("added entry #{}", next_id);
            }
        }
        self.dirty = true;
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

    /// The unsaved-changes confirmation: Save / Discard / Cancel
    /// (docs/PLAN.md, abandoning edited lorebook).
    fn confirm_modal(&mut self, ui: &mut egui::Ui) {
        let Some(pending) = self.pending else {
            return;
        };
        let mut proceed: Option<bool> = None; // Some(save?) before performing
        let response = Modal::new(ui.make_persistent_id("confirm_modal")).show(ui.ctx(), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.strong("zd-lore");
                ui.add_space(4.0);
                ui.label("The book has unsaved changes.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        proceed = Some(true);
                        ui.close();
                    }
                    if ui.button("Discard").clicked() {
                        proceed = Some(false);
                        ui.close();
                    }
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                });
                ui.add_space(4.0);
            });
        });
        if response.should_close() && proceed.is_none() {
            // Escape counts as Cancel: keep the book as-is and stay.
            self.pending = None;
            return;
        }
        let Some(save_first) = proceed else {
            return; // still showing
        };
        let saved = if save_first {
            if self.book_path.is_some() {
                self.save_from_menu();
                !self.dirty
            } else {
                self.save_as_flow()
            }
        } else {
            // Discard: abandon unsaved changes. The book stops being
            // dirty (the on-disk file is untouched), so the pending
            // action proceeds and the close-interceptor no longer
            // fights the quit.
            self.dirty = false;
            true
        };
        if saved {
            self.perform(ui, pending);
        } else {
            // Save failed or Save As was refused: stay with the book.
            self.pending = None;
        }
    }

    /// Perform a confirmed pending action.
    fn perform(&mut self, ui: &mut egui::Ui, action: PendingAction) {
        self.pending = None;
        match action {
            PendingAction::Quit => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
            PendingAction::Open => self.request_open_dialog(),
        }
    }

    /// The menu bar. Open, Save, Save As, Quit work; New and the
    /// convert items arrive with their stages (greyed out until then).
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add_enabled(false, egui::Button::new("New...")).clicked() {
                    ui.close();
                }
                if ui.button("Open").clicked() {
                    ui.close();
                    if self.dirty {
                        self.pending = Some(PendingAction::Open);
                    } else {
                        self.request_open_dialog();
                    }
                }
                if ui
                    .add_enabled(self.book.is_some() && self.dirty, egui::Button::new("Save"))
                    .clicked()
                {
                    ui.close();
                    self.save_from_menu();
                }
                if ui
                    .add_enabled(self.book.is_some(), egui::Button::new("Save As..."))
                    .clicked()
                {
                    ui.close();
                    self.save_as_flow();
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
                    if self.dirty {
                        self.pending = Some(PendingAction::Quit);
                    } else {
                        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                    }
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

    /// The left pane: the scrollable list of entry names, plus an
    /// add-entry button (docs/PLAN.md: ids are generated for new
    /// entries).
    fn entries_pane(&mut self, ui: &mut egui::Ui) {
        ui.heading("Entries");
        // Pre-compute display data so the render loop below does not
        // hold borrows across the add-entry mutation.
        let has_book = self.book.is_some();
        let names: Vec<(usize, String)> = self
            .display_order()
            .into_iter()
            .map(|position| (position, self.entry_name(position)))
            .collect();
        let empty = self.book.as_ref().is_some_and(|book| book.entry_count() == 0);
        ScrollArea::vertical().show(ui, |ui| {
            if !has_book {
                ui.label(RichText::new("no book loaded").weak());
                return;
            }
            if empty {
                ui.label(RichText::new("no entries").weak());
            }
            let row_width = ui.available_width();
            for (position, name) in &names {
                let row = ui
                    .allocate_ui_with_layout(
                        egui::vec2(row_width, ui.spacing().interact_size.y),
                        egui::Layout::top_down_justified(egui::Align::LEFT),
                        |ui| ui.selectable_label(self.selected == Some(*position), name),
                    )
                    .inner;
                if row.clicked() {
                    self.selected = Some(*position);
                }
            }
            ui.add_space(6.0);
            if ui.button("+ add entry").clicked() {
                self.add_entry();
            }
        });
    }

    /// The right pane: the selected entry's fields, editable except
    /// the id, grouped (docs/PLAN.md: core / trigger / placement /
    /// recursion / metadata).
    fn detail_pane(&mut self, ui: &mut egui::Ui) {
        let Some(selected) = self.selected else {
            ui.label(RichText::new("select an entry on the left to edit its fields").weak());
            return;
        };
        let Some(book) = &mut self.book else {
            ui.label(RichText::new("no book loaded").weak());
            return;
        };
        ScrollArea::vertical().show(ui, |ui| match book {
            Book::World(world) => {
                let key = world.entries.keys().nth(selected).copied();
                if let Some(key) = key {
                    if let Some(entry) = world.entries.get_mut(&key) {
                        world_editor(ui, entry, &mut self.dirty);
                    }
                } else {
                    ui.label(RichText::new("no entry selected").weak());
                }
            }
            Book::Character(character) => {
                if let Some(entry) = character.entries.get_mut(selected) {
                    character_editor(ui, entry, &mut self.dirty);
                } else {
                    ui.label(RichText::new("no entry selected").weak());
                }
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

// ---------------------------------------------------------------------
// shared row widgets (top-aligned, grouped into grids)
// ---------------------------------------------------------------------

/// A group heading plus a vertical stack of editor rows. Rows are
/// laid out manually (a fixed-width label column then the widget) to
/// keep value widgets top-aligned with their labels and free of
/// grid column-width quirks.
fn section(ui: &mut egui::Ui, title: &'static str, body: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(8.0);
    ui.strong(title);
    ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        body(ui);
    });
}

/// The row label: weak text, on a single line, top-aligned (see
/// detail_pane history: labels align with the first line of values).
fn row_label(ui: &mut egui::Ui, label: &str) {
    ui.add_sized(
        [150.0, ui.spacing().interact_size.y],
        Label::new(RichText::new(label).weak()).wrap_mode(egui::TextWrapMode::Extend),
    );
}

/// A single-line text row. Returns whether it changed.
fn text_row(ui: &mut egui::Ui, label: &'static str, value: &mut String) -> bool {
    let changed = ui
        .with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, label);
            ui.add(TextEdit::singleline(value).desired_width(320.0)).changed()
        })
        .inner;
    changed
}

/// A multi-line text row (entry content).
fn multiline_row(
    ui: &mut egui::Ui,
    label: &'static str,
    value: &mut String,
    rows: usize,
) -> bool {
    let changed = ui
        .with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, label);
            ui.add(
                TextEdit::multiline(value)
                    .desired_rows(rows)
                    .desired_width(500.0),
            )
            .changed()
        })
        .inner;
    changed
}

/// A keyword list row: one key per line in a single box. Returns
/// whether the list changed.
fn keys_row(ui: &mut egui::Ui, label: &'static str, keys: &mut Vec<String>) -> bool {
    let mut text = keys.join("\n");
    let changed = ui
        .with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, label);
            ui.add(
                TextEdit::multiline(&mut text)
                    .desired_rows(2)
                    .desired_width(320.0),
            )
            .changed()
        })
        .inner;
    if changed {
        *keys = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(String::from)
            .collect();
    }
    changed
}

/// A boolean row. Returns whether it changed.
fn flag_row(ui: &mut egui::Ui, label: &'static str, value: &mut bool) -> bool {
    let changed = ui
        .with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, label);
            ui.checkbox(value, "").changed()
        })
        .inner;
    changed
}

/// An integer row. Returns whether it changed.
fn int_row(ui: &mut egui::Ui, label: &'static str, value: &mut i64) -> bool {
    let changed = ui
        .with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, label);
            ui.add(egui::DragValue::new(value)).changed()
        })
        .inner;
    changed
}

/// An integer choice row from `(value, label)` options. Returns
/// whether it changed.
fn choice_row(
    ui: &mut egui::Ui,
    label: &'static str,
    value: &mut i64,
    options: &[(i64, &str)],
) -> bool {
    let mut current = *value;
    ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
        row_label(ui, label);
        egui::ComboBox::from_id_salt(label)
            .selected_text(option_label(options, current))
            .show_ui(ui, |ui| {
                for (option, text) in options {
                    if ui.selectable_label(current == *option, *text).clicked() {
                        current = *option;
                    }
                }
            });
    });
    if current != *value {
        *value = current;
        true
    } else {
        false
    }
}

fn option_label(options: &[(i64, &str)], value: i64) -> String {
    options
        .iter()
        .find(|(option, _)| *option == value)
        .map(|(_, text)| text.to_string())
        .unwrap_or_else(|| value.to_string())
}

/// docs/book_world.md selectiveLogic: 0 AND ANY, 1 NOT ALL, 2 NOT ANY,
/// 3 AND ALL.
const SELECTIVE_LOGIC: [(i64, &str); 4] = [
    (0, "0 (AND ANY)"),
    (1, "1 (NOT ALL)"),
    (2, "2 (NOT ANY)"),
    (3, "3 (AND ALL)"),
];

/// docs/book_world.md position: 0-7.
const WORLD_POSITIONS: [(i64, &str); 8] = [
    (0, "0 (Before Char Defs)"),
    (1, "1 (After Char Defs)"),
    (2, "2 (Top of Author's Note)"),
    (3, "3 (Bottom of Author's Note)"),
    (4, "4 (@ Depth)"),
    (5, "5 (Top of Example Messages)"),
    (6, "6 (Bottom of Example Messages)"),
    (7, "7 (Outlet)"),
];

/// docs/book_world.md role: 0 System, 1 User, 2 Assistant (absent =
/// default).
const ROLES: [(i64, &str); 3] =
    [(0, "0 (System)"), (1, "1 (User)"), (2, "2 (Assistant)")];

/// A tri-state row: a "use global" checkbox plus the value widget.
/// `current.is_none()` means use-global; checking it off sets the
/// default; checking it on clears. Returns the requested change.
fn tri_row_bool(
    ui: &mut egui::Ui,
    label: &'static str,
    current: Option<bool>,
    default: bool,
    dirty: &mut bool,
) -> Tri<bool> {
    let mut result = Tri::NoChange;
    ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
        row_label(ui, label);
        let mut use_global = current.is_none();
        if ui.checkbox(&mut use_global, "use global").changed() {
            result = if use_global {
                Tri::Cleared
            } else {
                Tri::Set(default)
            };
            *dirty = true;
        }
        if let Some(mut value) = current {
            if ui.checkbox(&mut value, "").changed() {
                result = Tri::Set(value);
                *dirty = true;
            }
        } else {
            ui.label(RichText::new("(global)").weak());
        }
    });
    result
}

/// Tri-state integer row (see `tri_row_bool`).
fn tri_row_int(
    ui: &mut egui::Ui,
    label: &'static str,
    current: Option<i64>,
    default: i64,
    dirty: &mut bool,
) -> Tri<i64> {
    let mut result = Tri::NoChange;
    ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
        row_label(ui, label);
        let mut use_global = current.is_none();
        if ui.checkbox(&mut use_global, "use global").changed() {
            result = if use_global {
                Tri::Cleared
            } else {
                Tri::Set(default)
            };
            *dirty = true;
        }
        if let Some(mut value) = current {
            if ui.add(egui::DragValue::new(&mut value)).changed() {
                result = Tri::Set(value);
                *dirty = true;
            }
        } else {
            ui.label(RichText::new("(global)").weak());
        }
    });
    result
}

/// Tri-state choice row (see `tri_row_bool`).
fn tri_row_choice(
    ui: &mut egui::Ui,
    label: &'static str,
    current: Option<i64>,
    options: &[(i64, &str)],
    default: i64,
    dirty: &mut bool,
) -> Tri<i64> {
    let mut result = Tri::NoChange;
    ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
        row_label(ui, label);
        let mut use_global = current.is_none();
        if ui.checkbox(&mut use_global, "use global").changed() {
            result = if use_global {
                Tri::Cleared
            } else {
                Tri::Set(default)
            };
            *dirty = true;
        }
        if let Some(current) = current {
            let mut new_value = current;
            egui::ComboBox::from_id_salt(label)
                .selected_text(option_label(options, current))
                .show_ui(ui, |ui| {
                    for (option, text) in options {
                        if ui.selectable_label(current == *option, *text).clicked() {
                            new_value = *option;
                        }
                    }
                });
            if new_value != current {
                result = Tri::Set(new_value);
                *dirty = true;
            }
        } else {
            ui.label(RichText::new("(global)").weak());
        }
    });
    result
}

/// Tri-state text row (see `tri_row_bool`).
fn tri_row_text(
    ui: &mut egui::Ui,
    label: &'static str,
    current: Option<String>,
    default: &str,
    dirty: &mut bool,
) -> Tri<String> {
    let mut result = Tri::NoChange;
    ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
        row_label(ui, label);
        let mut use_global = current.is_none();
        if ui.checkbox(&mut use_global, "use global").changed() {
            result = if use_global {
                Tri::Cleared
            } else {
                Tri::Set(default.to_string())
            };
            *dirty = true;
        }
        if let Some(mut value) = current {
            if ui.add(TextEdit::singleline(&mut value).desired_width(320.0)).changed() {
                result = Tri::Set(value);
                *dirty = true;
            }
        } else {
            ui.label(RichText::new("(global)").weak());
        }
    });
    result
}

// ---------------------------------------------------------------------
// character extension helpers
// ---------------------------------------------------------------------

/// Reads an extension value that may be stored under several spellings
/// (typed field first, then the extra map).
fn ext_int_or(
    extensions: &CharacterExtensions,
    get: fn(&CharacterExtensions) -> Option<i64>,
    names: &[&str],
) -> Option<i64> {
    if let Some(value) = get(extensions) {
        return Some(value);
    }
    names.iter().find_map(|name| {
        extensions.extra.get(*name).and_then(serde_json::Value::as_i64)
    })
}

fn ext_bool_or(
    extensions: &CharacterExtensions,
    get: fn(&CharacterExtensions) -> Option<bool>,
    names: &[&str],
) -> Option<bool> {
    if let Some(value) = get(extensions) {
        return Some(value);
    }
    names.iter().find_map(|name| {
        extensions.extra.get(*name).and_then(serde_json::Value::as_bool)
    })
}

fn ext_str_or(
    extensions: &CharacterExtensions,
    get: fn(&CharacterExtensions) -> Option<&String>,
    names: &[&str],
) -> Option<String> {
    if let Some(value) = get(extensions) {
        return Some(value.clone());
    }
    names.iter().find_map(|name| {
        extensions
            .extra
            .get(*name)
            .and_then(serde_json::Value::as_str)
            .map(String::from)
    })
}

/// Removes the alternate spellings of a field from the extra map, so
/// an edit does not leave stale duplicates behind.
fn drop_ext_extra(extensions: &mut CharacterExtensions, names: &[&str]) {
    for name in names {
        extensions.extra.remove(*name);
    }
}

/// Applies a tri-state result to a typed extension field, cleaning up
/// alternate spellings either way.
fn apply_tri_bool(
    extensions: &mut CharacterExtensions,
    set: impl FnOnce(&mut CharacterExtensions, Option<bool>),
    tri: Tri<bool>,
    names: &[&str],
) {
    match tri {
        Tri::NoChange => {}
        Tri::Cleared => {
            set(extensions, None);
            drop_ext_extra(extensions, names);
        }
        Tri::Set(value) => {
            set(extensions, Some(value));
            drop_ext_extra(extensions, names);
        }
    }
}

fn apply_tri_int(
    extensions: &mut CharacterExtensions,
    set: impl FnOnce(&mut CharacterExtensions, Option<i64>),
    tri: Tri<i64>,
    names: &[&str],
) {
    match tri {
        Tri::NoChange => {}
        Tri::Cleared => {
            set(extensions, None);
            drop_ext_extra(extensions, names);
        }
        Tri::Set(value) => {
            set(extensions, Some(value));
            drop_ext_extra(extensions, names);
        }
    }
}

fn apply_tri_text(
    extensions: &mut CharacterExtensions,
    set: impl FnOnce(&mut CharacterExtensions, Option<String>),
    tri: Tri<String>,
    names: &[&str],
) {
    match tri {
        Tri::NoChange => {}
        Tri::Cleared => {
            set(extensions, None);
            drop_ext_extra(extensions, names);
        }
        Tri::Set(value) => {
            set(extensions, Some(value));
            drop_ext_extra(extensions, names);
        }
    }
}

// ---------------------------------------------------------------------
// editors
// ---------------------------------------------------------------------

/// The world book entry editor: every field except `uid` is editable
/// (docs/PLAN.md, right pane). Defaults come from docs/book_world.md.
fn world_editor(ui: &mut egui::Ui, entry: &mut WorldEntry, dirty: &mut bool) {
    section(ui, "core", |ui| {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, "uid");
            ui.label(entry.uid.to_string());
        });
        if text_row(ui, "comment", &mut entry.comment) {
            *dirty = true;
        }
        if multiline_row(ui, "content", &mut entry.content, 6) {
            *dirty = true;
        }
        if keys_row(ui, "key", &mut entry.key) {
            *dirty = true;
        }
    });
    section(ui, "trigger", |ui| {
        if keys_row(ui, "keysecondary", &mut entry.keysecondary) {
            *dirty = true;
        }
        if flag_row(ui, "selective", &mut entry.selective) {
            *dirty = true;
        }
        if choice_row(ui, "selectiveLogic", &mut entry.selectiveLogic, &SELECTIVE_LOGIC) {
            *dirty = true;
        }
        if flag_row(ui, "constant", &mut entry.constant) {
            *dirty = true;
        }
        if flag_row(ui, "vectorized", &mut entry.vectorized) {
            *dirty = true;
        }
        if flag_row(ui, "disable", &mut entry.disable) {
            *dirty = true;
        }
        if int_row(ui, "probability", &mut entry.probability) {
            *dirty = true;
        }
        if flag_row(ui, "useProbability", &mut entry.useProbability) {
            *dirty = true;
        }
        let tri = tri_row_int(ui, "scanDepth", entry.scanDepth, 4, dirty);
        entry.scanDepth = match tri {
            Tri::NoChange => entry.scanDepth,
            Tri::Cleared => None,
            Tri::Set(value) => Some(value),
        };
        let tri = tri_row_bool(ui, "caseSensitive", entry.caseSensitive, false, dirty);
        entry.caseSensitive = match tri {
            Tri::NoChange => entry.caseSensitive,
            Tri::Cleared => None,
            Tri::Set(value) => Some(value),
        };
        let tri = tri_row_bool(ui, "matchWholeWords", entry.matchWholeWords, false, dirty);
        entry.matchWholeWords = match tri {
            Tri::NoChange => entry.matchWholeWords,
            Tri::Cleared => None,
            Tri::Set(value) => Some(value),
        };
    });
    section(ui, "placement", |ui| {
        if int_row(ui, "order", &mut entry.order) {
            *dirty = true;
        }
        if choice_row(ui, "position", &mut entry.position, &WORLD_POSITIONS) {
            *dirty = true;
        }
        if int_row(ui, "depth", &mut entry.depth) {
            *dirty = true;
        }
        let tri = tri_row_choice(ui, "role", entry.role, &ROLES, 0, dirty);
        entry.role = match tri {
            Tri::NoChange => entry.role,
            Tri::Cleared => None,
            Tri::Set(value) => Some(value),
        };
    });
    section(ui, "recursion", |ui| {
        if flag_row(ui, "excludeRecursion", &mut entry.excludeRecursion) {
            *dirty = true;
        }
        if flag_row(ui, "preventRecursion", &mut entry.preventRecursion) {
            *dirty = true;
        }
        if flag_row(ui, "delayUntilRecursion", &mut entry.delayUntilRecursion) {
            *dirty = true;
        }
    });
    section(ui, "metadata", |ui| {
        if text_row(ui, "group", &mut entry.group) {
            *dirty = true;
        }
        if flag_row(ui, "groupOverride", &mut entry.groupOverride) {
            *dirty = true;
        }
        if int_row(ui, "groupWeight", &mut entry.groupWeight) {
            *dirty = true;
        }
        let tri = tri_row_bool(ui, "useGroupScoring", entry.useGroupScoring, false, dirty);
        entry.useGroupScoring = match tri {
            Tri::NoChange => entry.useGroupScoring,
            Tri::Cleared => None,
            Tri::Set(value) => Some(value),
        };
        if int_row(ui, "sticky", &mut entry.sticky) {
            *dirty = true;
        }
        if int_row(ui, "cooldown", &mut entry.cooldown) {
            *dirty = true;
        }
        if int_row(ui, "delay", &mut entry.delay) {
            *dirty = true;
        }
        if flag_row(ui, "addMemo", &mut entry.addMemo) {
            *dirty = true;
        }
        if int_row(ui, "displayIndex", &mut entry.displayIndex) {
            *dirty = true;
        }
        if text_row(ui, "automationId", &mut entry.automationId) {
            *dirty = true;
        }
    });
}

/// The character book entry editor: every field except `id` is
/// editable. Extension fields use the tri-state "use global" widget
/// (absent = use global), with alternate spellings cleaned up on
/// change so edits never leave stale duplicates.
fn character_editor(ui: &mut egui::Ui, entry: &mut CharacterEntry, dirty: &mut bool) {
    // Extension rows need their own mutable borrow; take it once and
    // default to an empty set of extensions when absent.
    let mut own_extensions = entry.extensions.take();
    let extensions = own_extensions.get_or_insert_with(CharacterExtensions::default);

    section(ui, "core", |ui| {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, "id");
            ui.label(opt(entry.id));
        });
        let tri = tri_row_text(ui, "name", entry.name.clone(), "", dirty);
        if let Tri::Cleared | Tri::Set(_) = tri {
            entry.name = match tri {
                Tri::Cleared => None,
                Tri::Set(value) => Some(value),
                Tri::NoChange => unreachable!(),
            };
        }
        let tri = tri_row_text(ui, "comment", entry.comment.clone(), "", dirty);
        if let Tri::Cleared | Tri::Set(_) = tri {
            entry.comment = match tri {
                Tri::Cleared => None,
                Tri::Set(value) => Some(value),
                Tri::NoChange => unreachable!(),
            };
        }
        if multiline_row(ui, "content", &mut entry.content, 6) {
            *dirty = true;
        }
        if keys_row(ui, "keys", &mut entry.keys) {
            *dirty = true;
        }
    });
    section(ui, "trigger", |ui| {
        if keys_row(
            ui,
            "secondary_keys",
            entry.secondary_keys.get_or_insert_with(Vec::new),
        ) {
            *dirty = true;
        }
        if flag_row(ui, "selective", &mut entry.selective) {
            *dirty = true;
        }
        if flag_row(ui, "constant", &mut entry.constant) {
            *dirty = true;
        }
        if flag_row(ui, "enabled", &mut entry.enabled) {
            *dirty = true;
        }
        let tri = tri_row_bool(ui, "use_regex", entry.use_regex, true, dirty);
        entry.use_regex = match tri {
            Tri::NoChange => entry.use_regex,
            Tri::Cleared => None,
            Tri::Set(value) => Some(value),
        };
        let tri = tri_row_bool(ui, "case_sensitive", entry.case_sensitive, false, dirty);
        entry.case_sensitive = match tri {
            Tri::NoChange => entry.case_sensitive,
            Tri::Cleared => None,
            Tri::Set(value) => Some(value),
        };
        let tri = tri_row_int(ui, "priority", entry.priority, 10, dirty);
        entry.priority = match tri {
            Tri::NoChange => entry.priority,
            Tri::Cleared => None,
            Tri::Set(value) => Some(value),
        };
        // SillyTavern also stores these at entry root on export; the
        // extension values are the editable ones.
        let current = ext_int_or(extensions, |e| e.selectiveLogic, &["selectiveLogic"]);
        let tri = tri_row_choice(ui, "selectiveLogic", current, &SELECTIVE_LOGIC, 0, dirty);
        apply_tri_int(
            extensions,
            |e, value| e.selectiveLogic = value,
            tri,
            &["selectiveLogic"],
        );
        let current = ext_int_or(extensions, |e| e.probability, &["probability"]);
        let tri = tri_row_int(ui, "probability", current, 100, dirty);
        apply_tri_int(
            extensions,
            |e, value| e.probability = value,
            tri,
            &["probability"],
        );
        let current = ext_bool_or(extensions, |e| e.useProbability, &["useProbability"]);
        let tri = tri_row_bool(ui, "useProbability", current, true, dirty);
        apply_tri_bool(
            extensions,
            |e, value| e.useProbability = value,
            tri,
            &["useProbability"],
        );
    });
    section(ui, "placement", |ui| {
        if int_row(ui, "insertion_order", &mut entry.insertion_order) {
            *dirty = true;
        }
        // Root position: the V2/V3 spec string form, edited via the
        // standard two choices; exotic raw values (ints, empty
        // strings) are shown as-is and clearable.
        ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, "position");
            let mut use_global = entry.position.is_none();
            if ui.checkbox(&mut use_global, "use global").changed() {
                entry.position = if use_global {
                    None
                } else {
                    Some(BookPosition::Str("before_char".to_string()))
                };
                *dirty = true;
            }
            match entry.position.as_mut() {
                Some(BookPosition::Str(text))
                    if text == "before_char" || text == "after_char" =>
                {
                    let mut chosen = text.clone();
                    egui::ComboBox::from_id_salt("root position")
                        .selected_text(text.as_str())
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(text != "before_char", "before_char").clicked() {
                                chosen = "before_char".to_string();
                            }
                            if ui.selectable_label(text != "after_char", "after_char").clicked() {
                                chosen = "after_char".to_string();
                            }
                        });
                    if chosen != *text {
                        *text = chosen;
                        *dirty = true;
                    }
                }
                Some(other) => {
                    let raw = match other {
                        BookPosition::Int(value) => format!("{value}"),
                        BookPosition::Str(text) => format!("\"{text}\""),
                    };
                    ui.label(RichText::new(format!("kept as-is: {raw}")).weak());
                }
                None => {
                    ui.label(RichText::new("(global)").weak());
                }
            }
        });
        let current = ext_int_or(extensions, |e| e.position, &["position"]);
        let tri = tri_row_int(ui, "extensions.position", current, 0, dirty);
        apply_tri_int(extensions, |e, value| e.position = value, tri, &["position"]);
        let current = ext_int_or(extensions, |e| e.depth, &["depth"]);
        let tri = tri_row_int(ui, "extensions.depth", current, 4, dirty);
        apply_tri_int(extensions, |e, value| e.depth = value, tri, &["depth"]);
        let current = ext_int_or(extensions, |e| e.role, &["role"]);
        let tri = tri_row_choice(ui, "extensions.role", current, &ROLES, 0, dirty);
        apply_tri_int(extensions, |e, value| e.role = value, tri, &["role"]);
    });
    section(ui, "recursion", |ui| {
        let current =
            ext_bool_or(extensions, |e| e.exclude_recursion, &["exclude_recursion", "excludeRecursion"]);
        let tri = tri_row_bool(ui, "exclude_recursion", current, false, dirty);
        apply_tri_bool(
            extensions,
            |e, value| e.exclude_recursion = value,
            tri,
            &["exclude_recursion", "excludeRecursion"],
        );
        let current = ext_bool_or(
            extensions,
            |e| e.prevent_recursion,
            &["prevent_recursion", "preventRecursion"],
        );
        let tri = tri_row_bool(ui, "prevent_recursion", current, false, dirty);
        apply_tri_bool(
            extensions,
            |e, value| e.prevent_recursion = value,
            tri,
            &["prevent_recursion", "preventRecursion"],
        );
        let current = ext_bool_or(
            extensions,
            |e| e.delay_until_recursion,
            &["delay_until_recursion", "delayUntilRecursion"],
        );
        let tri = tri_row_bool(ui, "delay_until_recursion", current, false, dirty);
        apply_tri_bool(
            extensions,
            |e, value| e.delay_until_recursion = value,
            tri,
            &["delay_until_recursion", "delayUntilRecursion"],
        );
    });
    section(ui, "metadata", |ui| {
        let current = ext_str_or(extensions, |e| e.group.as_ref(), &["group"]);
        let tri = tri_row_text(ui, "group", current, "", dirty);
        apply_tri_text(extensions, |e, value| e.group = value, tri, &["group"]);
        let current = ext_bool_or(
            extensions,
            |e| e.group_override,
            &["group_override", "groupOverride"],
        );
        let tri = tri_row_bool(ui, "group_override", current, false, dirty);
        apply_tri_bool(
            extensions,
            |e, value| e.group_override = value,
            tri,
            &["group_override", "groupOverride"],
        );
        let current = ext_int_or(
            extensions,
            |e| e.group_weight,
            &["group_weight", "groupWeight"],
        );
        let tri = tri_row_int(ui, "group_weight", current, 100, dirty);
        apply_tri_int(
            extensions,
            |e, value| e.group_weight = value,
            tri,
            &["group_weight", "groupWeight"],
        );
        let current = ext_bool_or(
            extensions,
            |e| e.use_group_scoring,
            &["use_group_scoring", "useGroupScoring"],
        );
        let tri = tri_row_bool(ui, "use_group_scoring", current, false, dirty);
        apply_tri_bool(
            extensions,
            |e, value| e.use_group_scoring = value,
            tri,
            &["use_group_scoring", "useGroupScoring"],
        );
        let current = ext_int_or(extensions, |e| e.scan_depth, &["scan_depth", "scanDepth"]);
        let tri = tri_row_int(ui, "scan_depth", current, 4, dirty);
        apply_tri_int(
            extensions,
            |e, value| e.scan_depth = value,
            tri,
            &["scan_depth", "scanDepth"],
        );
        let current = ext_bool_or(
            extensions,
            |e| e.match_whole_words,
            &["match_whole_words", "matchWholeWords"],
        );
        let tri = tri_row_bool(ui, "match_whole_words", current, false, dirty);
        apply_tri_bool(
            extensions,
            |e, value| e.match_whole_words = value,
            tri,
            &["match_whole_words", "matchWholeWords"],
        );
        let current =
            ext_bool_or(extensions, |e| e.case_sensitive, &["case_sensitive", "caseSensitive"]);
        let tri = tri_row_bool(ui, "extensions.case_sensitive", current, false, dirty);
        apply_tri_bool(
            extensions,
            |e, value| e.case_sensitive = value,
            tri,
            &["case_sensitive", "caseSensitive"],
        );
        let current = ext_bool_or(extensions, |e| e.vectorized, &["vectorized"]);
        let tri = tri_row_bool(ui, "vectorized", current, false, dirty);
        apply_tri_bool(extensions, |e, value| e.vectorized = value, tri, &["vectorized"]);
        let current = ext_int_or(extensions, |e| e.sticky, &["sticky"]);
        let tri = tri_row_int(ui, "sticky", current, 0, dirty);
        apply_tri_int(extensions, |e, value| e.sticky = value, tri, &["sticky"]);
        let current = ext_int_or(extensions, |e| e.cooldown, &["cooldown"]);
        let tri = tri_row_int(ui, "cooldown", current, 0, dirty);
        apply_tri_int(extensions, |e, value| e.cooldown = value, tri, &["cooldown"]);
        let current = ext_int_or(extensions, |e| e.delay, &["delay"]);
        let tri = tri_row_int(ui, "delay", current, 0, dirty);
        apply_tri_int(extensions, |e, value| e.delay = value, tri, &["delay"]);
        let current =
            ext_int_or(extensions, |e| e.display_index, &["display_index", "displayIndex"]);
        let tri = tri_row_int(ui, "display_index", current, 0, dirty);
        apply_tri_int(
            extensions,
            |e, value| e.display_index = value,
            tri,
            &["display_index", "displayIndex"],
        );
        let current = ext_str_or(extensions, |e| e.automation_id.as_ref(), &["automation_id", "automationId"]);
        let tri = tri_row_text(ui, "automation_id", current, "", dirty);
        apply_tri_text(
            extensions,
            |e, value| e.automation_id = value,
            tri,
            &["automation_id", "automationId"],
        );
    });

    // Drop the extensions object entirely when every field is unset
    // and the extra map is empty, to avoid writing `{}` noise.
    entry.extensions = own_extensions.filter(|extensions| {
        !extensions.extra.is_empty()
            || extensions != &CharacterExtensions::default()
    });
}

/// Formats `Some` values, rendering `None` as an em dash.
fn opt<T: std::fmt::Display>(value: Option<T>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "\u{2014}".to_string(),
    }
}

impl eframe::App for LoreApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Intercept the OS close button (the X) while the book has
        // unsaved changes: cancel the close and ask first
        // (docs/PLAN.md, abandoning edited lorebook).
        let close_requested = ui.input(|input| input.viewport().close_requested());
        if close_requested && self.dirty && self.pending.is_none() {
            ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
            self.pending = Some(PendingAction::Quit);
        }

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
        self.confirm_modal(ui);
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
        LoreApp {
            book: Some(book),
            book_path: Some(PathBuf::from("/tmp/book.json")),
            selected: None,
            dirty: false,
            error: None,
            about_open: false,
            pending: None,
            status: String::new(),
        }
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
        assert_eq!(app.display_order(), vec![0, 1]);
        assert_eq!(app.entry_name(0), "alpha");
        assert_eq!(app.entry_name(1), "Second");
    }

    #[test]
    fn character_books_keep_array_order() {
        let app = app_with(Book::Character(sample_character()));
        assert_eq!(app.display_order(), vec![0, 1]);
        assert_eq!(app.entry_name(0), "First");
        assert_eq!(app.entry_name(1), "#1");
    }

    #[test]
    fn gutter_shows_type_name_path_and_asterisk() {
        let mut app = app_with(Book::Character(sample_character()));
        assert_eq!(
            app.gutter_label(),
            "Character  Sample   /tmp/book.json"
        );
        app.dirty = true;
        assert_eq!(
            app.gutter_label(),
            "Character* Sample   /tmp/book.json"
        );
        let app = app_with(Book::World(sample_world()));
        // A world book has no name field; the file stem is used.
        assert_eq!(app.gutter_label(), "World  book   /tmp/book.json");
    }

    #[test]
    fn add_entry_generates_ids_and_dirties() {
        let mut app = app_with(Book::World(sample_world()));
        app.add_entry();
        assert!(app.dirty);
        match &app.book {
            Some(Book::World(world)) => {
                let entry = world.entries.get(&8).expect("uid 8 = max 7 + 1");
                assert_eq!(entry.uid, 8);
                // Spec defaults from docs/book_world.md.
                assert!(entry.addMemo);
                assert_eq!(entry.order, 100);
                assert_eq!(entry.probability, 100);
                assert!(entry.useProbability);
                assert_eq!(entry.depth, 4);
                // Lands last in the display order.
                assert_eq!(app.selected, Some(2));
            }
            _ => panic!(),
        }

        let mut app = app_with(Book::Character(sample_character()));
        app.add_entry();
        assert!(app.dirty);
        match &app.book {
            Some(Book::Character(character)) => {
                let entry = character.entries.last().expect("entry appended");
                assert_eq!(entry.id, Some(2));
                assert!(entry.enabled);
                assert_eq!(entry.insertion_order, 100);
                assert_eq!(entry.priority, Some(10));
                assert_eq!(app.selected, Some(2));
            }
            _ => panic!(),
        }
    }

    #[test]
    fn save_writes_and_clears_dirty() {
        let mut app = app_with(Book::Character(sample_character()));
        app.add_entry();
        let path = std::env::temp_dir().join("zd-lore-test-save.json");
        app.save_to(&path);
        assert!(!app.dirty);
        // Reload and compare.
        let reloaded = Book::from_path(&path).expect("reload");
        assert_eq!(reloaded.entry_count(), 3);
        std::fs::remove_file(&path).ok();
    }
}
