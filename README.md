# zd-lore

A cross-platform desktop viewer and editor for SillyTavern and AICC
lorebooks: SillyTavern world info files and character card spec V2/V3
`character_book`s, stored as JSON files.

The specification lives in `docs/PLAN.md` (the design source of truth)
with the lorebook format references `docs/book_world.md`,
`docs/book_character.md` and `docs/book_differences.md`; the build
order and progress tracker is `docs/IMPLEMENTATION.md`.

Disclaimer: this program was vibe coded.

## Info and Binaries

A short article about the program exists [here](https://philip-p-ide.uk/doku.php/blog/articles/software/zd-lore).

Prebuilt binaries for Debian branch linux distros and Windows can be downloaded [here](https://philip-p-ide.uk/doku.php/blog/aardvaark/downloads#zd-lore)

## Features

### Viewing
- Open any SillyTavern or AICC lorebook JSON: standalone world info
  (entries dictionary) or character book (entries array), including
  the `data.character_book` wrapper of a full character card; the
  format is detected automatically.
- The gutter identifies the loaded book: type (World/Character),
  unsaved-changes asterisk, book name and file path, separated by
  rules; long paths are shortened.
- The left pane lists entry names (world books by `displayIndex`,
  character books in file order). "+ add entry" creates a new entry
  with the next free id and the specification defaults.
- The right pane shows the selected entry's fields, grouped
  (core / trigger / placement / recursion / metadata), with values
  rendered per the format docs (positions, roles, selective logic).
- Light or dark visuals follow the selected theme (System / Light /
  Dark in the menu bar), the window chrome follows, and the choice
  persists across runs; panel sizes and window state persist too
  (eframe).

### Editing
- All fields except the id are editable: single-line text,
  multi-line content, keyword lists (one key per line), checkboxes,
  integers and dropdowns for the documented enumerations.
- Optional fields show the value stored in the data or the
  specification default; extension fields handle SillyTavern's
  alternate spellings (e.g. `excludeRecursion` vs `exclude_recursion`)
  and never leave stale duplicates behind.
- character_book `position` is a two-value dropdown ("before char" /
  "after char"): both frontends' integer forms (0/1) are accepted,
  anything else is treated as the default, saving writes the integer
  form, and setting it also sets `extensions.position`.
- Unsaved changes: asterisk in the gutter, Save enabled only when
  modified; quitting (menu, hotkey or window close), opening and
  creating over unsaved changes prompt Save / Discard / Cancel.

### Files
- New... creates a new world or character book with a seed entry
  (id 0) and the specification defaults.
- Save writes the loaded book, enforcing the `.<type>.json` file name
  (`world` / `chara`; an existing segment is switched after a
  conversion, never duplicated).
- Save As... suggests the suffixed name, which the user may override.
- Convert to world book... / Convert to character book... convert in
  memory (asterisk set) and offer a Save As dialogue; entry positions
  are preserved exactly via `extensions.position`.
- Invalid or unrecognisable files raise an error dialog instead of
  crashing.

### About
- About dialog with the version and a "Check 4 Update" button that
  fetches the repository's `Cargo.toml` on a background thread and
  compares the version; the outcome is mirrored to the status bar.

## Building

Requires Rust 1.85 or newer (edition 2024) and, on Linux, the GTK 3
development libraries (`libgtk-3-dev` on Debian/Ubuntu) for the file
dialogs.

```sh
cargo build --release
```

The application binary is `target/release/zd-lore`.

Cross-compiling for 64-bit Windows (needs the mingw-w64 toolchain,
`x86_64-w64-mingw32-gcc`, and the rust target
`rustup target add x86_64-pc-windows-gnu`):

```sh
cargo build --release --target x86_64-pc-windows-gnu
```

The Windows binary is `target/x86_64-pc-windows-gnu/release/zd-lore.exe`.

## Running

```sh
zd-lore                      # starts with no book loaded
zd-lore path/to/book.json    # open a lorebook at startup
zd-lore --version            # or -v: print the version and quit
zd-lore --help               # or -h: print usage and quit
```

## Tests

```sh
cargo test
```

The lorebook parser, conversions and the update-check version parser
are GUI-free modules (`src/book.rs`, `src/convert.rs`, `src/update.rs`,
`src/version.rs`) covered by unit tests; the real-network update check
is run manually with `cargo test update_network_check -- --ignored`.
