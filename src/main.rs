//! zd-lore: a cross-platform desktop viewer and editor for SillyTavern
//! and AICC lorebooks (docs/PLAN.md).

// The json! test fixtures in book.rs are large nested literals.
#![recursion_limit = "256"]

#[allow(dead_code)] // wired into the GUI in stage 3
mod book;
mod app;
mod convert;
mod update;
mod version;

fn main() -> eframe::Result {
    app::run()
}
