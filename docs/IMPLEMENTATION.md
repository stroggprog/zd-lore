# zd-lore implementation stages

Build order and progress tracker for zd-lore. The design source of
truth is `docs/PLAN.md`; this document says what gets built, in what
order, and what each stage must demonstrate before the next one starts.

House rules apply to every stage (AGENTS.md): a stage is finished when
its acceptance criteria pass, the `build` field in `src/version.rs` is
incremented, and the work is committed **and pushed** with a message
naming the stage.

## status

| stage | name        | state     |
| :---: | :---------- | :-------- |
| 1     | skeleton    | built (v0.1.0) |
| 2     | data model  | built (v0.1.1) |
| 3     | viewing     | built (v0.1.2) |
| 4     | editing     | built (v0.1.4) |
| 5     | new book    | built (v0.1.12) |
| 6     | conversion  | built (v0.1.14) |
| 7     | update check| built (v0.1.17) |
| 8     | polish      | built (v0.1.18) |

---

## stage 1 — skeleton

Goal: the application window exists, and the versioning machinery from
the plan is real from the very first build.

- cargo project with `eframe`/`egui`; window opens.
- `src/version.rs` with the `Version` struct (`major`, `minor`,
  `build`), mirrored in `Cargo.toml`, plus the
  `cargo_manifest_version_stays_in_sync` unit test.
- menu bar with file and help menus (items may be present but inert).
- gutter beneath the menu bar; two empty panes; status bar at the
  bottom.
- About dialog showing name and version (no update check yet).
- CLI: `--version`/`-v` and `--help`/`-h` print and quit; a positional
  file argument is accepted but only validated as a path (parsing
  comes with the data model).

Acceptance: the app builds, runs, shows the layout shell, and
`zd-lore --version` prints the current version.

## stage 2 — data model (GUI-free)

Goal: loading and understanding lorebooks works without any GUI, so it
is unit-testable.

- serde structs for `world_book` and `character_book` covering the
  fields in `docs/book_world.md` and `docs/book_character.md`.
- format detection per `docs/book_differences.md` section 4, including
  the `data.character_book` card wrapper case.
- `Save` support for both formats, preserving the format's own
  conventions (dict keyed by stringified uid vs ordered array,
  camelCase vs `extensions` snake_case).
- invalid or unrecognisable JSON is rejected with a clear error value
  (the GUI turns this into the dialog required by the plan).

Acceptance: `cargo test` round-trips sample world and character books
and correctly classifies ambiguous inputs.

## stage 3 — viewing

Goal: the primary use case works end to end: open a file, see it.

- file > open via `rfd`; the CLI file argument now opens the book at
  startup.
- gutter displays book type ('World'/'Character'), dirty asterisk,
  book name, and file path.
- left pane lists entry names in the documented order
  (`displayIndex` for world books, array order for character books);
  selection changes colour/border.
- right pane shows the selected entry's fields, read-only, grouped
  (core / trigger / placement / recursion / metadata); pane scrolls.
- status bar reports load results (loaded path, or the error-dialog
  outcome for invalid JSON: dialog, don't crash).

Acceptance: sample books of both types open from menu and command
line; a broken JSON file raises the error dialog instead of crashing.

## stage 4 — editing

Goal: the editor works against real loaded files.

- right pane fields become editable (except the id); nullable
  extension fields get the "use global" tri-state rather than a plain
  checkbox.
- id generation: last id in the book + 1 for new entries.
- dirty tracking: asterisk in the gutter; save enabled only when a
  book is loaded and modified; for a never-saved book, save behaves
  like save as.
- save as... always available when a book is loaded.
- save/discard/cancel prompt before discarding unsaved changes on
  quit (menu, hotkey, window close), new, and open.

Acceptance: edit an entry, save to disk, reopen, edits are there;
quitting with unsaved changes prompts.

## stage 5 — new book

Goal: creation, independent of editing.

- file > new... dialog to choose world or character book.
- new book has a seed entry with id=0 and starts dirty.
- save as required to put it on disk (save offers a path as per the
  plan).

Acceptance: create each book type, save it, reopen it, the seed entry
survives and the format is correct.

## stage 6 — conversion

Goal: both directions, lossless on positions.

- convert to world book... / convert to character book... menu items;
  only the applicable direction is shown/enabled.
- entry position values preserved exactly via `extensions.position`
  (per `docs/book_differences.md`).
- conversion uses the defaults defined in the book definition docs for
  fields the target format requires.
- after conversion the converted book is in memory (asterisk set if
  not already), and a save as... dialogue is offered which the user
  can refuse.

Acceptance: convert a sample book each way, save, reload: entries,
positions and extension fields survive; conversion is an in-memory
edit only until saved.

## stage 7 — update check

Goal: the versioning section's remote half.

- "check 4 update" button in the About dialog fetches the
  repository's `Cargo.toml` from the configured URL on a background
  thread (ureq with rustls, 10 s timeout, 64 KiB read limit).
- spinner while running, re-check ignored; result mirrored to the
  status bar so it survives closing the dialog; failures report
  "update check failed: <reason>." in warning color.

Acceptance: against the configured URL, a newer remote version is
reported as newer; unreachable URL reports failure without blocking
the UI.

## stage 8 — polish

- light/dark theme behaviour (OS theme detection via `dark-light`,
  persisted application state via eframe).
- gutter/path display for long paths.
- edge cases: empty books, duplicate ids, extreme field values.
- final test pass and README feature list brought up to date with
  what actually builds (README grows only with shipped features).
