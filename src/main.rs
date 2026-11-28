//! zd-lore: a cross-platform desktop viewer and editor for SillyTavern
//! and AICC lorebooks (docs/PLAN.md).

mod app;
mod version;

fn main() -> eframe::Result {
    app::run()
}
