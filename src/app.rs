//! The zd-lore application shell: stage 1 of docs/IMPLEMENTATION.md
//! (skeleton). The window, menu bar, gutter, panes, status bar and
//! About dialog exist; the data model (stage 2), viewing (stage 3) and
//! editing (stage 4) follow per docs/IMPLEMENTATION.md.

use clap::Parser;
use eframe::egui::{self, CentralPanel, Modal, RichText, ScrollArea, ViewportCommand};
use std::path::PathBuf;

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

    /// Lorebook JSON file to open at startup (parsed from the data
    /// model stage onwards).
    pub file: Option<PathBuf>,
}

/// The application state. No book is loaded yet; stages 2+ add the
/// lorebook itself.
struct LoreApp {
    /// A file argument to open at startup, once the data model exists.
    cli_file: Option<PathBuf>,
    /// Set when the CLI file argument names a path that does not
    /// exist; shown as an error modal at startup.
    cli_error: Option<String>,
    /// Whether the modal About dialog is open.
    about_open: bool,
}

impl LoreApp {
    fn new(args: Cli) -> Self {
        let (cli_file, cli_error) = match &args.file {
            Some(path) if path.exists() => (args.file, None),
            Some(path) => (
                None,
                Some(format!("Cannot open file: {} not found", path.display())),
            ),
            None => (None, None),
        };
        LoreApp {
            cli_file,
            cli_error,
            about_open: false,
        }
    }

    /// The message shown in the status bar.
    fn status_message(&self) -> String {
        if let Some(error) = &self.cli_error {
            error.clone()
        } else if let Some(path) = &self.cli_file {
            format!(
                "file argument accepted: {} (parsing arrives in stage 2)",
                path.display()
            )
        } else {
            "ready".to_string()
        }
    }

    /// The gutter label: book type, dirty asterisk, book name and file
    /// path. Nothing to show until a book is loaded (stage 3).
    fn gutter_label(&self) -> String {
        String::new()
    }

    /// The error modal for a bad CLI file argument.
    fn cli_error_modal(&mut self, ui: &mut egui::Ui) {
        let Some(message) = self.cli_error.clone() else {
            return;
        };
        let response = Modal::new(ui.make_persistent_id("cli_error_modal")).show(ui.ctx(), |ui| {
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
            self.cli_error = None;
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

    /// The menu bar with the file and help menus. Items arrive with
    /// their stages; they are present but inert (greyed out) until
    /// then. Quit and About work from stage 1.
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add_enabled(false, egui::Button::new("New...")).clicked() {
                    ui.close();
                }
                if ui.add_enabled(false, egui::Button::new("Open")).clicked() {
                    ui.close();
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

    /// The status bar at the bottom of the window: status message on
    /// the left, application version on the right.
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
                ui.label(RichText::new(self.gutter_label()).weak());
            });
        });

        // Status bar at the bottom of the window (added before the
        // panes; panel order determines layout).
        self.status_bar(ui);

        // Left pane: entry names; right pane: detail fields of the
        // selected entry. Both empty until a book is loaded (stage 3).
        egui::Panel::left("entries")
            .resizable(true)
            .default_size(240.0)
            .show(ui, |ui| {
                ui.heading("Entries");
                ScrollArea::vertical().show(ui, |ui| {
                    ui.label(RichText::new("no book loaded").weak());
                });
            });

        CentralPanel::default().show(ui, |ui| {
            ui.label(RichText::new("select an entry to view its fields").weak());
        });

        // Modals last, so they sit above everything else.
        self.about_modal(ui);
        self.cli_error_modal(ui);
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
