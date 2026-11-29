# zd-lore

zd-lore is a cross-platform desktop application that allows the user to view
and edit the contents of a SillyTavern or AICC lorebook, stored on disk as
JSON files.

## technology

Rust with egui/eframe. Deliberate choices:

- `eframe`/`egui` for the GUI (pure Rust, built-in menu bar and light/dark
  visuals, persisted application state).
- `clap` for CLI argument parsing, `rfd` for native file dialogs,
  `dark-light` for OS theme detection, `ureq` for the update check.

## general concept

- the program will be able to recognise the difference between a character_book
  and a world_book
- the program will be able to convert a world_book to a character_book
- the program will be able to convert a character_book to a world_book

## command line

- `zd-lore` with no arguments starts with no book loaded
  (use file > open)
- `zd-lore path/to/book.json` opens the lorebook at startup
- `zd-lore --version` or `-v` prints the application version and quits
- `zd-lore --help` or `-h` prints usage information and quits

## visual layout

- There will be a menu bar with 'File', 'Theme' and 'Help' options
  - the 'Theme' menu offers System / Light / Dark, and the choice is
    persisted across runs. Light and Dark force the window chrome to
    match; System leaves the chrome to the system default (no theme
    variant is set). Limitation: winit's X11 backend cannot clear a
    variant it previously set (`set_theme(None)` pins the dark
    variant), so a mid-session switch back to System reverts the
    chrome only on the next launch
- beneath the menu bar will be a gutter with a label which will display:
  - 'World' or 'Character' depending on the type of book loaded
  - either an asterisk '*' (when the book is changed) or a blank space
  - the name of the book
  - the name of the file (including path)
- beneath the gutter will be two panes
  - left pane contains the names of the entries in the book
  - right pane contains the detail fields for the selected entry
- at the bottom of the window, a status bar

### left pane

- this is a scrollable list of names of entries in the lore book.
  Selecting an entry will display its fields in the right pane.
- a selected item will change colour or gain a border to indicate state
- world books should be ordered by `displayIndex`
- character books should be displayed in the order they appear in the file (array order)

### right pane

- all available fields will be shown and will be editable except the id
- id will be generated based on the last id in the book +1 when a new item is created
- pane will be scrollable to incorporate all fields
- fields will be grouped (core / trigger / placement / recursion / metadata)
- optional fields show the value stored in the data, or the default
  from the format specification (docs/book_world.md,
  docs/book_character.md) when the field is absent
- character_book root `position` is a two-value dropdown ('before
  char' / 'after char'); only 0, 1, 'before_char' and 'after_char'
  are recognised, anything else is treated as the default, and
  saving writes the integer form (0 / 1), which SillyTavern and AICC
  both accept; setting it also sets the numerical
  `extensions.position` accordingly
  (docs/book_differences.md, placement handling), and
  `extensions.position` is not displayed since it means the same
  thing

## file menu

- option 'New...' to create a new book
  - opens dialog to choose world or character book
  - new book contents have a seed entry id=0
- option 'Open' to open a file from disk
- option 'Save' to save an edited book that exists on disk
  - Save is enabled only when a book is loaded/created AND modified;
    for a never-saved book, Save behaves like Save As
  - the saved file name ends with '.<type>.json' ('chara' for
    character books, 'world' for world books): a plain Save adjusts
    the name if needed (switching the type after a conversion, never
    duplicating an existing suffix); the Save As dialogue suggests
    the suffixed name, which the user may override
- option 'Save As...' always available when a book is loaded or a new unsaved book exists;
  saves to a folder/file of the user's choice.
- option "Convert to world book…" / "Convert to character book…" will:
  - perform the conversion from one book type to another
  - offer a 'Save As...' dialogue (which the user can refuse if all they wanted was the conversion)
- option 'Quit' to exit program

## help menu

- option 'About' to raise a modal dialogue with name and version of the
  application, plus a "Check 4 Update" button (see versioning)

## abandoning edited lorebook

- when the loaded lorebook is in a dirty state and the user elects to:
  Quit (menu, hotkey, or window close), select 'New' or 'Open'
  - the app prompts (Save / Discard / Cancel) before discarding unsaved changes.

## book definitions

- world_book definition is found in the file 'docs/book_world.md'
- character_book definition is in 'docs/book_character.md'
- differences between the two formats are defined in 'docs/book_differences.md'
- the build order and progress tracker is 'docs/IMPLEMENTATION.md'

## conversion

- entry position values are preserved exactly via extensions.position (see docs/book_differences.md)
- after conversion the converted book is in memory (set asterisk if not already set)

## versioning

- The version lives in `src/version.rs` as a `Version` struct with three
  fields: `major`, `minor`, and `build`. It is the single source of
  truth for both the About dialog and `zd-lore --version`.
- `major` and `minor` change only when the user instructs it.
- `build` increments by one every time the project is built, as part of
  the same commit so HEAD always matches the shipped binary's version.
- The `version` field in `Cargo.toml` mirrors the struct; a unit test
  (`cargo_manifest_version_stays_in_sync`) fails if the two ever drift.
- The About dialog's "Check 4 Update" button fetches the repository's
  `Cargo.toml` from the `main` branch via
  `http://nas3:3000/phil/zd-lore/raw/branch/main/Cargo.toml`,
  reads the `[package]` `version` (only
  that section counts; dependency sections may have their own `version`
  keys), and compares `major.minor.build` with the local version. Any
  remote triple greater than the local one is treated as a newer
  release.
- once a github upstream repo is created, URL for the Cargo.toml will change.
  the agent will be notified when this happens
- The fetch runs on a background thread (ureq with rustls, 10 s global
  timeout, 64 KiB read limit) so the UI never blocks; while running the
  button shows a spinner and a re-check is ignored. The outcome is
  shown in the About dialog and mirrored to the status bar so it
  survives closing the dialog. Failures (network, HTTP status,
  unparseable manifest) report "Update check failed: <reason>." in
  warning color.

## error handling

- invalid or unrecognisable JSON: raise a dialog, don't crash
