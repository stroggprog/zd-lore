# zd-lore

zd-lore is a cross-platform desktop application that allows the user to view
the contents of one or more SillyTavern or AICC lorebooks, stored on disk as
JSON files.

## Technology

Rust with egui/eframe. Deliberate choices:

- `eframe`/`egui` for the GUI (pure Rust, built-in menu bar and light/dark
  visuals, persisted application state).
- `clap` for CLI argument parsing, `rfd` for native file dialogs,
  `image` for portrait decoding, `dark-light` for OS theme detection,

## General concept

- the program will be able to recognise the difference between a character_book
  and a world_book
- the program will be able to convert a world_book to a character_book
- the program will be able to convert a character_book to a world_book

## Visual layout

- There wiill be a menu bar with 'File' and 'Help' options
- beneath the menu bar will be a gutter with a label which will display:
  - 'World' or 'Character' depending on the type of book loaded
  - either an asterisk '*' (when the book is changed) or a blank space
  - the name of the book
  - the name of the file (including path)
- beneath the gutter will be two panes
  - left pane contains the names of the entries in the book
  - right pane contains the detail fields for the selected entry

## Left pane

- this is a scrollable list of names of entries in the lore book.
  Selecting an entry will display its fields in the right pane.
- a selected item will change colour or gain a border to indicate state

## Right pane

- all available fields will be shown and will be editable except the id
- id will be generated based on the last id in the book +1 when a new item is created

## book definitions

- world_book definition is found in the file 'book_world.md'
- character_book definition is in 'book_character.md'
- differences between the two formats are defined in 'book_differences.md'

## File menu

- option 'New...' to create a new book
  - opens dialog to choose world or character book
- option 'Save' to save an edited book that exists on disk
  - if a new book is created and saved, this option then becomes available if the book is further edited
- option 'Save As...' always available when a book is loaded to save to a folder/file of users choice
- option 'Convert' will:
  - perform the conversion from one book type to another
  - offer a 'Save As...' dialogue (which the user can refuse if all they wanted was the conversion)

## Help menu

- option 'About' to raise a modal dialogue with name and version of the application
