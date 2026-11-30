//! The zd-lore application. The right pane edits the selected entry
//! (all fields except the id), the asterisk tracks unsaved changes,
//! Save/Save As write the book back in its own format, and quitting,
//! opening or creating over unsaved changes prompts first. Built stage
//! by stage per docs/IMPLEMENTATION.md.

use crate::book::{
    Book, BookPosition, BookType, CharacterBook, CharacterEntry, CharacterExtensions, WorldBook,
    WorldEntry,
};
use clap::Parser;
use eframe::egui::{self, CentralPanel, Modal, RichText, ScrollArea, TextEdit, ViewportCommand};
use std::path::{Path, PathBuf};

use crate::version::Version;

/// The application theme: follows the OS, or forces light/dark
/// (docs/PLAN.md, theme menu).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    const ALL: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];

    fn label(self) -> &'static str {
        match self {
            Theme::System => "System",
            Theme::Light => "Light",
            Theme::Dark => "Dark",
        }
    }

    fn from_label(label: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|theme| theme.label() == label)
    }
}

/// Whether the OS is in dark mode, detected via `dark-light`
/// (docs/IMPLEMENTATION.md, stage 8). Undetectable: assume dark.
fn detect_system_dark() -> bool {
    dark_light::detect()
        .map(|mode| mode == dark_light::Mode::Dark)
        .unwrap_or(true)
}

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
    New,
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
    /// Whether the new-book choice dialog (world or character) is
    /// open.
    new_dialog_open: bool,
    /// The entry index the right pane last displayed; when it
    /// changes, the detail scroll area resets to the top.
    shown_entry: Option<usize>,
    /// A running update check (docs/PLAN.md, versioning): receives the
    /// outcome from the background thread.
    updater: Option<std::sync::mpsc::Receiver<(String, bool)>>,
    /// The last update-check outcome, shown in the About dialog.
    update_result: Option<(String, bool)>,
    /// The selected theme (docs/PLAN.md, theme menu).
    theme: Theme,
    /// Whether the OS is in dark mode, detected via `dark-light`
    /// (docs/IMPLEMENTATION.md, stage 8) and refreshed on window
    /// focus while following the system.
    system_dark: bool,
    /// The dark/light state currently applied to egui's visuals.
    applied_dark: Option<bool>,
    /// Whether the window has been focused at least once; the chrome
    /// command is deferred until then because a SetTheme sent in the
    /// very first frame is lost by the window manager.
    been_focused: bool,
    /// A chrome theme waiting to be applied once the window is
    /// focused.
    chrome_pending: Option<egui::SystemTheme>,
    /// The current status bar message.
    status: String,
}

impl LoreApp {
    fn new(args: Cli, theme: Theme, system_dark: bool) -> Self {
        let mut app = LoreApp {
            book: None,
            book_path: None,
            selected: None,
            dirty: false,
            error: None,
            about_open: false,
            pending: None,
            new_dialog_open: false,
            shown_entry: None,
            updater: None,
            update_result: None,
            theme,
            system_dark,
            applied_dark: None,
            been_focused: false,
            chrome_pending: None,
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

    /// Save to a specific path, updating dirty state and status. A
    /// plain save enforces the `.<type>.json` name convention
    /// (docs/PLAN.md): the path is adjusted — switching the type
    /// segment after a conversion, never duplicating an existing
    /// suffix — and the book's path becomes the adjusted one.
    fn save_to(&mut self, path: &Path) {
        let Some(book) = self.book.as_ref() else {
            return;
        };
        let path = enforce_path_type(path, book.book_type());
        self.write_book(&path);
    }

    /// Write the book to an exact path (no name adjustment); used by
    /// both Save (after enforcing the name) and Save As (where the
    /// user's dialogue choice is authoritative).
    fn write_book(&mut self, path: &Path) {
        let Some(book) = self.book.as_ref() else {
            return;
        };
        match book.save_to_path(path) {
            Ok(()) => {
                self.book_path = Some(path.to_path_buf());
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

    /// Create a new empty book of the chosen type with its seed entry
    /// (id 0) and the specification defaults. The book is dirty from
    /// the start and has no path until Save As (docs/PLAN.md, file
    /// menu: New...).
    fn create_new_book(&mut self, book_type: BookType) {
        let book = match book_type {
            BookType::World => Book::World(WorldBook {
                entries: std::collections::BTreeMap::from([(
                    0,
                    WorldEntry {
                        uid: 0,
                        addMemo: true,
                        order: 100,
                        probability: 100,
                        useProbability: true,
                        depth: 4,
                        groupWeight: 100,
                        displayIndex: 0,
                        ..WorldEntry::default()
                    },
                )]),
                ..WorldBook::default()
            }),
            BookType::Character => Book::Character(CharacterBook {
                name: None,
                entries: vec![CharacterEntry {
                    id: Some(0),
                    enabled: true,
                    insertion_order: 100,
                    priority: Some(10),
                    use_regex: Some(true),
                    extensions: Some(CharacterExtensions {
                        display_index: Some(0),
                        probability: Some(100),
                        useProbability: Some(true),
                        ..CharacterExtensions::default()
                    }),
                    ..CharacterEntry::default()
                }],
                ..Default::default()
            }),
        };
        let count = book.entry_count();
        self.book = Some(book);
        self.book_path = None;
        self.selected = Some(0);
        self.shown_entry = None;
        self.dirty = true;
        self.new_dialog_open = false;
        let type_word = match book_type {
            BookType::World => "world",
            BookType::Character => "character",
        };
        self.status = format!("new {} book ({} entry, unsaved)", type_word, count);
    }

    /// The suggested file name for Save As: the book name with the
    /// `.<type>` suffix appended (an existing type segment is not
    /// duplicated) — docs/PLAN.md.
    fn save_suggested_name(&self) -> String {
        let Some(book) = self.book.as_ref() else {
            return "new book".to_string();
        };
        let name = match self.book_display_name() {
            name if name.is_empty() => "new book".to_string(),
            name => name,
        };
        format!(
            "{}.{}",
            strip_type_suffix(&name),
            type_suffix(book.book_type())
        )
    }

    /// Convert the loaded book to the other format (docs/PLAN.md,
    /// conversion): the converted book replaces the in-memory one
    /// (asterisk set if not already), the saved file name's type
    /// segment is switched, and a Save As dialogue is offered which
    /// the user can refuse.
    fn convert_to(&mut self, target: BookType) {
        self.convert_in_memory(target);
        // Offer Save As; refusing keeps the converted book in memory.
        self.save_as_flow();
    }

    /// The in-memory part of a conversion, without the Save As offer
    /// (kept separate so headless tests never open a dialog).
    fn convert_in_memory(&mut self, target: BookType) {
        let Some(book) = self.book.as_ref() else {
            return;
        };
        let converted = crate::convert::convert(book, target);
        let count = converted.entry_count();
        self.book = Some(converted);
        self.selected = None;
        self.shown_entry = None;
        self.dirty = true;
        let type_word = match target {
            BookType::World => "world",
            BookType::Character => "character",
        };
        self.status = format!("converted to {} book ({} entries)", type_word, count);
        // The saved file name follows the type: switch an existing
        // `.<type>.json` segment (docs/PLAN.md).
        if let Some(path) = self.book_path.clone() {
            self.book_path = Some(enforce_path_type(&path, target));
        }
    }

    /// The Save As dialog: pick a destination, then save there. The
    fn save_as_flow(&mut self) -> bool {
        if self.book.is_none() {
            return false;
        }
        let suggested = format!("{}.json", self.save_suggested_name());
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
        self.write_book(&path);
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
    /// stores one, otherwise the file name without extension. Any
    /// `.<type>` suffix is trimmed — the gutter's first field already
    /// displays the type (docs/PLAN.md, visual layout).
    fn book_display_name(&self) -> String {
        let name = match self.book.as_ref().and_then(Book::book_name) {
            Some(name) => name.to_string(),
            None => self
                .book_path
                .as_ref()
                .and_then(|path| path.file_stem())
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_default(),
        };
        strip_type_suffix(&name)
    }

    /// Apply the light/dark visuals matching the selected theme and
    /// make the window chrome follow it (docs/PLAN.md, theme menu);
    /// applied when the effective state changes.
    ///
    /// For System the chrome is left entirely to the system default —
    /// no variant property is set, so e.g. Cinnamon's mixed themes
    /// keep their own dark titlebars. A variant forced by a previous
    /// Light/Dark selection cannot be cleared through winit (its
    /// X11 backend pins `set_theme(None)` to the dark variant); it
    /// reverts on the next launch, when a fresh window starts without
    /// the property.
    ///
    /// The chrome command itself is deferred until the window has
    /// been focused once: a SetTheme sent in the very first frame is
    /// applied before the window is mapped and lost by the window
    /// manager.
    fn apply_theme(&mut self, ctx: &egui::Context) {
        let dark = self.effective_dark();
        if self.applied_dark != Some(dark) {
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            // System: the chrome stays with the system default.
            self.chrome_pending = match self.theme {
                Theme::System => None,
                Theme::Light => Some(egui::SystemTheme::Light),
                Theme::Dark => Some(egui::SystemTheme::Dark),
            };
            self.applied_dark = Some(dark);
        }
    }

    /// Send a pending chrome command once the window is focused, or
    /// shortly after startup as a fallback (an unfocused window would
    /// otherwise keep the stale chrome until first focus).
    fn flush_chrome(&mut self, ctx: &egui::Context, focused: bool) {
        if focused {
            self.been_focused = true;
        }
        let fallback = ctx.input(|input| input.time) > 2.0;
        if (self.been_focused || fallback) && self.chrome_pending.is_some() {
            if let Some(chrome) = self.chrome_pending.take() {
                ctx.send_viewport_cmd(ViewportCommand::SetTheme(chrome));
            }
        }
    }

    /// The effective dark state for the selected theme.
    fn effective_dark(&self) -> bool {
        match self.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => self.system_dark,
        }
    }

    /// The gutter's three fields: book type (with dirty asterisk),
    /// book name, and file path. All empty when no book is loaded
    /// (docs/PLAN.md, visual layout). A new book has no name or file
    /// yet.
    fn gutter_parts(&self) -> (String, String, String) {
        let Some(book) = &self.book else {
            return (String::new(), String::new(), String::new());
        };
        let type_word = match book.book_type() {
            BookType::World => "World",
            BookType::Character => "Character",
        };
        let asterisk = if self.dirty { "*" } else { " " };
        let name = match self.book_display_name() {
            name if name.is_empty() => "new book".to_string(),
            name => name,
        };
        let path = self
            .book_path
            .as_ref()
            .map(|path| shorten_path(&path.display().to_string(), 80))
            .unwrap_or_else(|| "(unsaved)".to_string());
        (
            format!("{type_word}{asterisk}"),
            name,
            path,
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

    /// The modal About dialog (name and version, plus the update
    /// check; docs/PLAN.md, versioning).
    fn about_modal(&mut self, ui: &mut egui::Ui) {
        if !self.about_open {
            return;
        }
        let checking = self.updater.is_some();
        let result = self.update_result.clone();
        let warn = ui.visuals().warn_fg_color;
        let mut start_check = false;
        let response = Modal::new(ui.make_persistent_id("about_modal")).show(ui.ctx(), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.heading("zd-lore");
                ui.add_space(4.0);
                ui.label(format!("Version {}", Version::CURRENT.as_string()));
                ui.weak("A cross-platform viewer and editor for SillyTavern and AICC lorebooks");
                ui.add_space(4.0);
                ui.hyperlink(crate::update::REPO_URL);
                ui.add_space(8.0);
                let check_button = ui.add_enabled_ui(!checking, |ui| {
                    ui.button("Check 4 Update").on_hover_text(
                        "Compare this build with the version in the repository's Cargo.toml",
                    )
                });
                if check_button.inner.clicked() {
                    start_check = true;
                }
                if checking {
                    ui.spinner();
                    ui.weak("Checking\u{2026}");
                }
                if let Some((message, is_error)) = &result {
                    ui.add_space(4.0);
                    if *is_error {
                        ui.colored_label(warn, message);
                    } else {
                        ui.label(message);
                    }
                }
                ui.add_space(8.0);
                if ui.button("Close").clicked() {
                    ui.close();
                }
                ui.add_space(4.0);
            });
        });
        if start_check {
            self.start_update_check(ui);
        }
        if response.should_close() {
            self.about_open = false;
        }
    }

    /// Start a background update check; a re-check while one is
    /// running is ignored (docs/PLAN.md, versioning).
    fn start_update_check(&mut self, ui: &mut egui::Ui) {
        if self.updater.is_some() {
            return;
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let outcome = crate::update::check_outcome();
            let _ = sender.send(outcome);
            ctx.request_repaint();
        });
        self.updater = Some(receiver);
        self.update_result = None;
        ui.ctx().request_repaint();
    }

    /// Poll the running update check; the outcome is mirrored to the
    /// status bar so it survives closing the About dialog
    /// (docs/PLAN.md, versioning).
    fn poll_update(&mut self) {
        let Some(receiver) = &self.updater else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.updater = None;
                self.status = result.0.clone();
                self.update_result = Some(result);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.updater = None;
            }
        }
    }

    /// The new-book choice dialog: world or character
    /// (docs/PLAN.md, file menu: New...).
    fn new_book_modal(&mut self, ui: &mut egui::Ui) {
        if !self.new_dialog_open {
            return;
        }
        enum Choice {
            World,
            Character,
            Cancel,
        }
        let mut choice: Option<Choice> = None;
        let response =
            Modal::new(ui.make_persistent_id("new_book_modal")).show(ui.ctx(), |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(4.0);
                    ui.strong("New book");
                    ui.label("Create a new world book or character book?");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("World book").clicked() {
                            choice = Some(Choice::World);
                            ui.close();
                        }
                        if ui.button("Character book").clicked() {
                            choice = Some(Choice::Character);
                            ui.close();
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(Choice::Cancel);
                            ui.close();
                        }
                    });
                    ui.add_space(4.0);
                });
            });
        if response.should_close() && choice.is_none() {
            // Escape or backdrop click counts as Cancel.
            self.new_dialog_open = false;
            return;
        }
        match choice {
            Some(Choice::World) => self.create_new_book(BookType::World),
            Some(Choice::Character) => self.create_new_book(BookType::Character),
            Some(Choice::Cancel) => self.new_dialog_open = false,
            // Nothing clicked yet: keep the dialog open.
            None => {}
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
            PendingAction::New => self.new_dialog_open = true,
        }
    }

    /// The menu bar. Open, Save, Save As, Quit work; New and the
    /// convert items arrive with their stages (greyed out until then).
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New...").clicked() {
                    ui.close();
                    if self.dirty {
                        self.pending = Some(PendingAction::New);
                    } else {
                        self.new_dialog_open = true;
                    }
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
                    .add_enabled(
                        self.book
                            .as_ref()
                            .is_some_and(|book| book.book_type() == BookType::Character),
                        egui::Button::new("Convert to world book\u{2026}"),
                    )
                    .clicked()
                {
                    ui.close();
                    self.convert_to(BookType::World);
                }
                if ui
                    .add_enabled(
                        self.book
                            .as_ref()
                            .is_some_and(|book| book.book_type() == BookType::World),
                        egui::Button::new("Convert to character book\u{2026}"),
                    )
                    .clicked()
                {
                    ui.close();
                    self.convert_to(BookType::Character);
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
            ui.menu_button("Theme", |ui| {
                for theme in Theme::ALL {
                    let selected = self.theme == theme;
                    if ui.selectable_label(selected, theme.label()).clicked() {
                        self.theme = theme;
                        self.applied_dark = None; // re-apply
                        ui.close();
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
            self.shown_entry = None;
            ui.label(RichText::new("select an entry on the left to edit its fields").weak());
            return;
        };
        // When a different entry is displayed, start scrolled to the
        // top (docs/PLAN.md: right pane).
        let entry_changed = self.shown_entry != Some(selected);
        self.shown_entry = Some(selected);
        let Some(book) = &mut self.book else {
            ui.label(RichText::new("no book loaded").weak());
            return;
        };
        let mut area = ScrollArea::vertical();
        if entry_changed {
            area = area.vertical_scroll_offset(0.0);
        }
        area.show(ui, |ui| match book {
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

/// Shortens a long path for the gutter display: keeps whole leading
/// and trailing segments around an ellipsis
/// (docs/IMPLEMENTATION.md, stage 8).
fn shorten_path(path: &str, max: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max {
        return path.to_string();
    }
    let head_len = (max / 2).max(1);
    // Cut the head back to the last '/' so it keeps whole segments.
    let mut head_end = head_len.min(chars.len() - 1);
    while head_end > 0 && chars[head_end] != '/' {
        head_end -= 1;
    }
    if head_end == 0 {
        head_end = head_len;
    } else {
        head_end += 1; // include the '/'
    }
    let tail_len = (max - head_end - 1).max(1); // one char for the ellipsis
    // Start the tail at the first '/' after the cut so segments stay
    // whole.
    let mut tail_start = chars.len() - tail_len;
    while tail_start < chars.len() && chars[tail_start] != '/' {
        tail_start += 1;
    }
    if tail_start >= chars.len() {
        tail_start = chars.len() - tail_len;
    }
    let head: String = chars[..head_end].iter().collect();
    let tail: String = chars[tail_start..].iter().collect();
    format!("{head}\u{2026}{tail}")
}

/// The file-name type suffix: 'world' for world books, 'chara' for
/// character books (docs/PLAN.md).
fn type_suffix(book_type: BookType) -> &'static str {
    match book_type {
        BookType::World => "world",
        BookType::Character => "chara",
    }
}

/// Strips an existing `.<type>` segment (either kind,
/// case-insensitive) from a file name or book name, so the suffix is
/// never duplicated.
fn strip_type_suffix(name: &str) -> String {
    let lower = name.to_lowercase();
    for suffix in [".world", ".chara"] {
        if lower.ends_with(suffix) {
            return name[..name.len() - suffix.len()].to_string();
        }
    }
    name.to_string()
}

/// Ensures a save path ends with `.<type>.json` (docs/PLAN.md):
/// existing type segments are switched (e.g. after a conversion),
/// never duplicated.
fn enforce_path_type(path: &Path, book_type: BookType) -> PathBuf {
    let mut stem = path
        .file_stem()
        .map(|stem| strip_type_suffix(&stem.to_string_lossy()))
        .unwrap_or_default();
    if stem.is_empty() {
        stem = "book".to_string();
    }
    // Build the full file name in one go: set_extension would REPLACE
    // an existing `.world`/`.chara` segment rather than append the
    // `.json` after it.
    let file_name = format!("{stem}.{}.json", type_suffix(book_type));
    path.with_file_name(file_name)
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

/// The row label: weak text, right-aligned in a fixed-width column so
/// the values start on a clean vertical line.
fn row_label(ui: &mut egui::Ui, label: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(150.0, ui.spacing().interact_size.y),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.label(RichText::new(label).weak());
        },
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

/// character_book root `position`: 0 = before char, 1 = after char
/// (docs/book_character.md; SillyTavern and AICC also accept the
/// integer form). Only 0, 1, "before_char" and "after_char" are
/// recognised; anything else is treated as the default (0).
const CHAR_POSITIONS: [(i64, &str); 2] = [(0, "before char"), (1, "after char")];

/// The dropdown value for a stored character_book root `position`:
/// 0 = before char, 1 = after char. Absent values and anything
/// unrecognised show the default (0).
fn char_position_value(stored: Option<&BookPosition>) -> i64 {
    match stored {
        Some(BookPosition::Int(1)) => 1,
        Some(BookPosition::Str(text)) if text == "after_char" => 1,
        _ => 0,
    }
}

/// The value written when the dropdown changes: the integer form
/// (0 = before char, 1 = after char), which SillyTavern and AICC both
/// accept, and which keeps large files smaller.
fn char_position_write(value: i64) -> BookPosition {
    BookPosition::Int(value)
}

/// An optional extension field row: shows the value stored in the
/// data, or the specification default when absent (docs/PLAN.md).
/// Editing writes the value back explicitly and cleans up alternate
/// spellings, so an edit never leaves stale duplicates.
fn ext_flag_row(
    ui: &mut egui::Ui,
    label: &'static str,
    extensions: &mut CharacterExtensions,
    get: fn(&CharacterExtensions) -> Option<bool>,
    set: impl FnOnce(&mut CharacterExtensions, Option<bool>),
    names: &[&str],
    default: bool,
    dirty: &mut bool,
) {
    let mut value = ext_bool_or(extensions, get, names).unwrap_or(default);
    if flag_row(ui, label, &mut value) {
        set(extensions, Some(value));
        drop_ext_extra(extensions, names);
        *dirty = true;
    }
}

/// Optional extension integer row (see `ext_flag_row`).
fn ext_int_row(
    ui: &mut egui::Ui,
    label: &'static str,
    extensions: &mut CharacterExtensions,
    get: fn(&CharacterExtensions) -> Option<i64>,
    set: impl FnOnce(&mut CharacterExtensions, Option<i64>),
    names: &[&str],
    default: i64,
    dirty: &mut bool,
) {
    let mut value = ext_int_or(extensions, get, names).unwrap_or(default);
    if int_row(ui, label, &mut value) {
        set(extensions, Some(value));
        drop_ext_extra(extensions, names);
        *dirty = true;
    }
}

/// An optional text row without a "use global" checkbox: an empty box
/// means the field is absent. Returns `Some(new_value)` when it
/// changed (an empty value clears the field), `None` otherwise.
fn opt_text_row(
    ui: &mut egui::Ui,
    label: &'static str,
    current: Option<String>,
) -> Option<String> {
    let mut text = current.unwrap_or_default();
    let changed = ui
        .with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            row_label(ui, label);
            ui.add(TextEdit::singleline(&mut text).desired_width(320.0)).changed()
        })
        .inner;
    if changed {
        Some(if text.is_empty() { String::new() } else { text })
    } else {
        None
    }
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
        // Optional fields show the stored value or the spec default
        // (docs/book_world.md); editing writes it back explicitly.
        let mut value = entry.scanDepth.unwrap_or(4);
        if int_row(ui, "scanDepth", &mut value) {
            entry.scanDepth = Some(value);
            *dirty = true;
        }
        let mut value = entry.caseSensitive.unwrap_or(false);
        if flag_row(ui, "caseSensitive", &mut value) {
            entry.caseSensitive = Some(value);
            *dirty = true;
        }
        let mut value = entry.matchWholeWords.unwrap_or(false);
        if flag_row(ui, "matchWholeWords", &mut value) {
            entry.matchWholeWords = Some(value);
            *dirty = true;
        }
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
        let mut value = entry.role.unwrap_or(0);
        if choice_row(ui, "role", &mut value, &ROLES) {
            entry.role = Some(value);
            *dirty = true;
        }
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
        let mut value = entry.useGroupScoring.unwrap_or(false);
        if flag_row(ui, "useGroupScoring", &mut value) {
            entry.useGroupScoring = Some(value);
            *dirty = true;
        }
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
        if let Some(value) = opt_text_row(ui, "name", entry.name.clone()) {
            entry.name = if value.is_empty() { None } else { Some(value) };
            *dirty = true;
        }
        if let Some(value) = opt_text_row(ui, "comment", entry.comment.clone()) {
            entry.comment = if value.is_empty() { None } else { Some(value) };
            *dirty = true;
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
        let mut value = entry.use_regex.unwrap_or(true);
        if flag_row(ui, "use_regex", &mut value) {
            entry.use_regex = Some(value);
            *dirty = true;
        }
        let mut value = entry.case_sensitive.unwrap_or(false);
        if flag_row(ui, "case_sensitive", &mut value) {
            entry.case_sensitive = Some(value);
            *dirty = true;
        }
        let mut value = entry.priority.unwrap_or(10);
        if int_row(ui, "priority", &mut value) {
            entry.priority = Some(value);
            *dirty = true;
        }
        // SillyTavern also stores these at entry root on export; the
        // extension values are the editable ones.
        let current = ext_int_or(extensions, |e| e.selectiveLogic, &["selectiveLogic"]);
        let mut value = current.unwrap_or(0);
        if choice_row(ui, "selectiveLogic", &mut value, &SELECTIVE_LOGIC) {
            extensions.selectiveLogic = Some(value);
            drop_ext_extra(extensions, &["selectiveLogic"]);
            *dirty = true;
        }
        let current = ext_int_or(extensions, |e| e.probability, &["probability"]);
        let mut value = current.unwrap_or(100);
        if int_row(ui, "probability", &mut value) {
            extensions.probability = Some(value);
            drop_ext_extra(extensions, &["probability"]);
            *dirty = true;
        }
        let current = ext_bool_or(extensions, |e| e.useProbability, &["useProbability"]);
        let mut value = current.unwrap_or(true);
        if flag_row(ui, "useProbability", &mut value) {
            extensions.useProbability = Some(value);
            drop_ext_extra(extensions, &["useProbability"]);
            *dirty = true;
        }
    });
    section(ui, "placement", |ui| {
        if int_row(ui, "insertion_order", &mut entry.insertion_order) {
            *dirty = true;
        }
        // Root position: a two-value dropdown. Both SillyTavern and
        // AICC accept the integer form (0 = before char, 1 = after
        // char); only 0, 1 and the spec strings are recognised, so
        // anything else is treated as the default and is editable as
        // such. Saving writes the specification string form, and
        // setting the position also sets the numerical
        // extensions.position accordingly (docs/book_differences.md,
        // placement handling) — extensions.position itself is not
        // displayed, since it means the same thing.
        ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
            let mut value = char_position_value(entry.position.as_ref());
            if choice_row(ui, "position", &mut value, &CHAR_POSITIONS) {
                entry.position = Some(char_position_write(value));
                extensions.position = Some(value);
                drop_ext_extra(extensions, &["position"]);
                *dirty = true;
            }
        });
        let mut value = ext_int_or(extensions, |e| e.depth, &["depth"]).unwrap_or(4);
        if int_row(ui, "extensions.depth", &mut value) {
            extensions.depth = Some(value);
            drop_ext_extra(extensions, &["depth"]);
            *dirty = true;
        }
        let mut value = ext_int_or(extensions, |e| e.role, &["role"]).unwrap_or(0);
        if choice_row(ui, "extensions.role", &mut value, &ROLES) {
            extensions.role = Some(value);
            drop_ext_extra(extensions, &["role"]);
            *dirty = true;
        }
    });
    section(ui, "recursion", |ui| {
        ext_flag_row(
            ui,
            "exclude_recursion",
            extensions,
            |e| e.exclude_recursion,
            |e, value| e.exclude_recursion = value,
            &["exclude_recursion", "excludeRecursion"],
            false,
            dirty,
        );
        ext_flag_row(
            ui,
            "prevent_recursion",
            extensions,
            |e| e.prevent_recursion,
            |e, value| e.prevent_recursion = value,
            &["prevent_recursion", "preventRecursion"],
            false,
            dirty,
        );
        ext_flag_row(
            ui,
            "delay_until_recursion",
            extensions,
            |e| e.delay_until_recursion,
            |e, value| e.delay_until_recursion = value,
            &["delay_until_recursion", "delayUntilRecursion"],
            false,
            dirty,
        );
    });
    section(ui, "metadata", |ui| {
        let current = ext_str_or(extensions, |e| e.group.as_ref(), &["group"]);
        if let Some(value) = opt_text_row(ui, "group", current) {
            if value.is_empty() {
                extensions.group = None;
            } else {
                extensions.group = Some(value);
            }
            drop_ext_extra(extensions, &["group"]);
            *dirty = true;
        }
        ext_flag_row(
            ui,
            "group_override",
            extensions,
            |e| e.group_override,
            |e, value| e.group_override = value,
            &["group_override", "groupOverride"],
            false,
            dirty,
        );
        ext_int_row(
            ui,
            "group_weight",
            extensions,
            |e| e.group_weight,
            |e, value| e.group_weight = value,
            &["group_weight", "groupWeight"],
            100,
            dirty,
        );
        ext_flag_row(
            ui,
            "use_group_scoring",
            extensions,
            |e| e.use_group_scoring,
            |e, value| e.use_group_scoring = value,
            &["use_group_scoring", "useGroupScoring"],
            false,
            dirty,
        );
        ext_int_row(
            ui,
            "scan_depth",
            extensions,
            |e| e.scan_depth,
            |e, value| e.scan_depth = value,
            &["scan_depth", "scanDepth"],
            4,
            dirty,
        );
        ext_flag_row(
            ui,
            "match_whole_words",
            extensions,
            |e| e.match_whole_words,
            |e, value| e.match_whole_words = value,
            &["match_whole_words", "matchWholeWords"],
            false,
            dirty,
        );
        ext_flag_row(
            ui,
            "extensions.case_sensitive",
            extensions,
            |e| e.case_sensitive,
            |e, value| e.case_sensitive = value,
            &["case_sensitive", "caseSensitive"],
            false,
            dirty,
        );
        ext_flag_row(
            ui,
            "vectorized",
            extensions,
            |e| e.vectorized,
            |e, value| e.vectorized = value,
            &["vectorized"],
            false,
            dirty,
        );
        ext_int_row(
            ui,
            "sticky",
            extensions,
            |e| e.sticky,
            |e, value| e.sticky = value,
            &["sticky"],
            0,
            dirty,
        );
        ext_int_row(
            ui,
            "cooldown",
            extensions,
            |e| e.cooldown,
            |e, value| e.cooldown = value,
            &["cooldown"],
            0,
            dirty,
        );
        ext_int_row(
            ui,
            "delay",
            extensions,
            |e| e.delay,
            |e, value| e.delay = value,
            &["delay"],
            0,
            dirty,
        );
        ext_int_row(
            ui,
            "display_index",
            extensions,
            |e| e.display_index,
            |e, value| e.display_index = value,
            &["display_index", "displayIndex"],
            0,
            dirty,
        );
        let current =
            ext_str_or(extensions, |e| e.automation_id.as_ref(), &["automation_id", "automationId"]);
        if let Some(value) = opt_text_row(ui, "automation_id", current) {
            if value.is_empty() {
                extensions.automation_id = None;
            } else {
                extensions.automation_id = Some(value);
            }
            drop_ext_extra(extensions, &["automation_id", "automationId"]);
            *dirty = true;
        }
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
    /// Persist the selected theme (docs/PLAN.md, theme menu).
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "theme", &self.theme.label().to_string());
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Poll a running update check (docs/PLAN.md, versioning).
        self.poll_update();
        // Refresh the OS theme when the window regains focus while
        // following the system (docs/PLAN.md, theme menu).
        if self.theme == Theme::System
            && ui.input(|input| input.viewport().focused).unwrap_or(false)
        {
            self.system_dark = detect_system_dark();
        }
        // Light/dark visuals and window chrome follow the selected
        // theme; the chrome command waits for focus.
        self.apply_theme(ui.ctx());
        self.flush_chrome(ui.ctx(), ui.input(|input| input.viewport().focused).unwrap_or(false));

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
        // book name, file path, separated by vertical rules
        // (docs/PLAN.md, visual layout).
        egui::Panel::top("gutter").show(ui, |ui| {
            ui.set_min_height(ui.spacing().interact_size.y);
            let (type_field, name, path) = self.gutter_parts();
            if type_field.is_empty() {
                return;
            }
            ui.horizontal(|ui| {
                ui.label(type_field);
                ui.separator();
                ui.label(name);
                ui.separator();
                ui.label(path);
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
        self.new_book_modal(ui);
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
        Box::new(move |cc| {
            // The persisted theme (docs/PLAN.md, theme menu).
            let theme = cc
                .storage
                .and_then(|storage| eframe::get_value::<String>(storage, "theme"))
                .and_then(|label| Theme::from_label(&label))
                .unwrap_or(Theme::System);
            Ok(Box::new(LoreApp::new(args, theme, detect_system_dark())))
        }),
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
            new_dialog_open: false,
            shown_entry: None,
            updater: None,
            update_result: None,
            theme: Theme::System,
            system_dark: true,
            applied_dark: None,
            been_focused: false,
            chrome_pending: None,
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
            app.gutter_parts(),
            (
                "Character ".to_string(),
                "Sample".to_string(),
                "/tmp/book.json".to_string()
            )
        );
        app.dirty = true;
        assert_eq!(
            app.gutter_parts(),
            (
                "Character*".to_string(),
                "Sample".to_string(),
                "/tmp/book.json".to_string()
            )
        );
        let app = app_with(Book::World(sample_world()));
        // A world book has no name field; the file stem is used.
        assert_eq!(
            app.gutter_parts(),
            (
                "World ".to_string(),
                "book".to_string(),
                "/tmp/book.json".to_string()
            )
        );
        // A type suffix in the file name is trimmed from the display
        // (the gutter's first field shows the type).
        let mut app = app_with(Book::World(sample_world()));
        app.book_path = Some(PathBuf::from("/tmp/lore.world.json"));
        assert_eq!(
            app.gutter_parts(),
            (
                "World ".to_string(),
                "lore".to_string(),
                "/tmp/lore.world.json".to_string()
            )
        );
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
        // Reload and compare: save_to enforces the '.<type>.json'
        // name, so the book path is the adjusted one.
        let saved_path = app.book_path.clone().expect("path set by save");
        assert_eq!(
            saved_path,
            std::env::temp_dir().join("zd-lore-test-save.chara.json")
        );
        let reloaded = Book::from_path(&saved_path).expect("reload");
        assert_eq!(reloaded.entry_count(), 3);
        std::fs::remove_file(&saved_path).ok();
    }

    #[test]
    fn new_book_has_seed_entry_and_is_dirty() {
        // World book: seed entry with uid 0 and the spec defaults.
        let mut app = LoreApp {
            book: None,
            book_path: None,
            selected: None,
            dirty: false,
            error: None,
            about_open: false,
            pending: None,
            new_dialog_open: false,
            shown_entry: None,
            updater: None,
            update_result: None,
            theme: Theme::System,
            system_dark: true,
            applied_dark: None,
            been_focused: false,
            chrome_pending: None,
            status: String::new(),
        };
        app.create_new_book(BookType::World);
        assert!(app.dirty);
        assert!(app.book_path.is_none());
        assert_eq!(app.selected, Some(0));
        match &app.book {
            Some(Book::World(world)) => {
                let entry = world.entries.get(&0).expect("seed entry uid 0");
                assert_eq!(entry.uid, 0);
                assert!(entry.addMemo);
                assert_eq!(entry.order, 100);
                assert_eq!(entry.probability, 100);
                assert_eq!(entry.depth, 4);
            }
            _ => panic!("expected world book"),
        }
        // The gutter marks it unsaved.
        assert_eq!(
            app.gutter_parts(),
            (
                "World*".to_string(),
                "new book".to_string(),
                "(unsaved)".to_string()
            )
        );

        // Character book: seed entry with id 0.
        app.create_new_book(BookType::Character);
        assert!(app.dirty);
        match &app.book {
            Some(Book::Character(character)) => {
                let entry = character.entries.first().expect("seed entry");
                assert_eq!(entry.id, Some(0));
                assert!(entry.enabled);
                assert_eq!(entry.insertion_order, 100);
                assert_eq!(entry.priority, Some(10));
                assert_eq!(entry.use_regex, Some(true));
            }
            _ => panic!("expected character book"),
        }
        assert_eq!(
            app.gutter_parts(),
            (
                "Character*".to_string(),
                "new book".to_string(),
                "(unsaved)".to_string()
            )
        );

        // Save As (no dialog involved here) puts it on disk; save_to
        // enforces the '.<type>.json' name (docs/PLAN.md), so the book
        // path becomes the adjusted name. Reload keeps the seed entry
        // and the format.
        let path = std::env::temp_dir().join("zd-lore-test-new.json");
        app.save_to(&path);
        assert!(!app.dirty);
        let saved_path = app.book_path.clone().expect("path set by save");
        assert_eq!(
            saved_path,
            std::env::temp_dir().join("zd-lore-test-new.chara.json")
        );
        let reloaded = Book::from_path(&saved_path).expect("reload");
        assert_eq!(reloaded.book_type(), BookType::Character);
        assert_eq!(reloaded.entry_count(), 1);
        std::fs::remove_file(&saved_path).ok();
    }

    #[test]
    fn save_name_type_suffix_rules() {
        use std::path::Path;
        // A plain name gains the type segment.
        assert_eq!(
            enforce_path_type(Path::new("/tmp/foo.json"), BookType::World),
            PathBuf::from("/tmp/foo.world.json")
        );
        assert_eq!(
            enforce_path_type(Path::new("/tmp/foo.json"), BookType::Character),
            PathBuf::from("/tmp/foo.chara.json")
        );
        // An existing matching segment is not duplicated.
        assert_eq!(
            enforce_path_type(Path::new("/tmp/foo.world.json"), BookType::World),
            PathBuf::from("/tmp/foo.world.json")
        );
        // A conversion switches the segment.
        assert_eq!(
            enforce_path_type(Path::new("/tmp/foo.chara.json"), BookType::World),
            PathBuf::from("/tmp/foo.world.json")
        );
        assert_eq!(
            enforce_path_type(Path::new("/tmp/foo.world.json"), BookType::Character),
            PathBuf::from("/tmp/foo.chara.json")
        );
        // Case-insensitive on the existing segment.
        assert_eq!(
            enforce_path_type(Path::new("/tmp/Foo.WORLD.json"), BookType::World),
            PathBuf::from("/tmp/Foo.world.json")
        );
        // Missing .json and bare names are handled.
        assert_eq!(
            enforce_path_type(Path::new("/tmp/foo.chara"), BookType::Character),
            PathBuf::from("/tmp/foo.chara.json")
        );
        assert_eq!(
            enforce_path_type(Path::new("/tmp/foo"), BookType::World),
            PathBuf::from("/tmp/foo.world.json")
        );
        // Book names: suffix not duplicated, switched after conversion.
        assert_eq!(strip_type_suffix("My Book.world"), "My Book");
        assert_eq!(strip_type_suffix("My Book.chara"), "My Book");
        assert_eq!(strip_type_suffix("My Book"), "My Book");

        // The Save As suggestion carries the book's own type.
        let mut app = app_with(Book::World(sample_world()));
        assert_eq!(app.save_suggested_name(), "book.world");
        // Convert in memory (no dialog) — the path's type segment
        // switches and the suggestion follows the new type.
        app.convert_in_memory(BookType::Character);
        assert_eq!(app.save_suggested_name(), "book.chara");
        assert_eq!(
            app.book_path.as_deref(),
            Some(Path::new("/tmp/book.chara.json"))
        );
        // A later plain Save uses the switched path.
        app.save_to(Path::new("/tmp/book.json"));
        assert_eq!(
            app.book_path.as_deref(),
            Some(Path::new("/tmp/book.chara.json"))
        );
        std::fs::remove_file("/tmp/book.chara.json").ok();
    }

    #[test]
    fn long_paths_are_shortened_for_the_gutter() {
        // Short paths pass through unchanged.
        assert_eq!(shorten_path("/tmp/book.json", 80), "/tmp/book.json");
        // Long paths keep whole leading segments, an ellipsis, and the
        // tail, within a sane bound.
        let long = "/home/phil/SillyTavern/data/default-user/worlds/a-very-long-lorebook-name.world.json";
        let short = shorten_path(long, 60);
        assert!(short.chars().count() <= 80, "{short}");
        assert!(short.starts_with("/home/"));
        assert!(short.contains('\u{2026}'));
        assert!(short.ends_with(".world.json"));
        // The gutter uses the same shortening for its path field.
        let mut app = app_with(Book::World(sample_world()));
        app.book_path = Some(PathBuf::from(long));
        let (type_field, _name, path) = app.gutter_parts();
        assert_eq!(type_field, "World ");
        assert_eq!(path, shorten_path(long, 80));
    }

    #[test]
    fn theme_labels_round_trip_and_effective_dark() {
        for theme in Theme::ALL {
            assert_eq!(Theme::from_label(theme.label()), Some(theme));
        }
        assert_eq!(Theme::from_label("bogus"), None);
        // Effective dark per theme, given the OS reports dark.
        let mut app = app_with(Book::World(sample_world()));
        app.system_dark = true;
        app.theme = Theme::Light;
        assert!(!app.effective_dark());
        app.theme = Theme::Dark;
        assert!(app.effective_dark());
        app.theme = Theme::System;
        assert!(app.effective_dark());
        app.system_dark = false;
        assert!(!app.effective_dark());
    }

    #[test]
    fn root_position_dropdown_mapping() {
        use crate::book::BookPosition;
        // The integer form both ST and AICC accept.
        assert_eq!(char_position_value(Some(&BookPosition::Int(0))), 0);
        assert_eq!(char_position_value(Some(&BookPosition::Int(1))), 1);
        // The spec string form means the same.
        assert_eq!(char_position_value(Some(&BookPosition::Str("before_char".into()))), 0);
        assert_eq!(char_position_value(Some(&BookPosition::Str("after_char".into()))), 1);
        // Absent and anything unrecognised show the default (0) and
        // stay editable.
        assert_eq!(char_position_value(None), 0);
        assert_eq!(char_position_value(Some(&BookPosition::Str(String::new()))), 0);
        assert_eq!(char_position_value(Some(&BookPosition::Int(7))), 0);
        assert_eq!(char_position_value(Some(&BookPosition::Str("odd".into()))), 0);
        // Saving writes the integer form (smaller files; accepted by
        // SillyTavern and AICC alike).
        assert_eq!(char_position_write(0), BookPosition::Int(0));
        assert_eq!(char_position_write(1), BookPosition::Int(1));
    }
}
