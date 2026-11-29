//! Lorebook data model: stage 2 of docs/IMPLEMENTATION.md.
//!
//! GUI-free parsing, classification and saving of the two lorebook
//! formats defined in docs/book_world.md (SillyTavern world info) and
//! docs/book_character.md (character card spec V2/V3
//! `character_book`), with format detection per
//! docs/book_differences.md section 4.
//!
//! Design: input is lenient (SillyTavern exports vary), output is
//! lossless. Fields outside the typed model are captured in `extra`
//! maps and written back unchanged, so an edited book keeps every
//! field the frontend stored, in whatever spelling it used.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// The two lorebook formats (docs/PLAN.md, general concept).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookType {
    World,
    Character,
}

/// A loaded lorebook of either format.
#[derive(Debug, Clone, PartialEq)]
pub enum Book {
    World(WorldBook),
    Character(CharacterBook),
}

/// Why a file could not be loaded as a lorebook. The GUI turns these
/// into the error dialog required by docs/PLAN.md (error handling).
#[derive(Debug)]
pub enum BookError {
    /// File system failure.
    Io(String),
    /// The file is JSON, but not parseable as either format.
    Json(serde_json::Error),
    /// The file is valid JSON, but not recognisable as a lorebook.
    NotALorebook(String),
}

impl std::fmt::Display for BookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BookError::Io(message) => write!(f, "cannot read file: {message}"),
            BookError::Json(error) => write!(f, "invalid lorebook JSON: {error}"),
            BookError::NotALorebook(detail) => {
                write!(f, "not a recognisable lorebook: {detail}")
            }
        }
    }
}

impl Book {
    /// Load a lorebook from disk.
    pub fn from_path(path: &Path) -> Result<Book, BookError> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| BookError::Io(error.to_string()))?;
        Book::from_str(&text)
    }

    /// Parse lorebook text. Classification follows
    /// docs/book_differences.md section 4, in its documented order:
    /// first the character card wrapper (`data.character_book`), then
    /// the type of `entries` (dictionary = world book, array =
    /// character book).
    pub fn from_str(text: &str) -> Result<Book, BookError> {
        let doc: Value =
            serde_json::from_str(text).map_err(|error| BookError::Json(error))?;
        Book::from_value(doc)
    }

    /// Classify and parse an already-parsed JSON document.
    pub fn from_value(doc: Value) -> Result<Book, BookError> {
        // A character card JSON: extract the embedded book.
        if let Some(book) = doc.get("data").and_then(|data| data.get("character_book")) {
            let book: CharacterBook = serde_json::from_value(book.clone())
                .map_err(|error| BookError::Json(error))?;
            return Ok(Book::Character(book));
        }
        match doc.get("entries") {
            // Dictionary keyed by stringified integer ids: world book.
            Some(Value::Object(_)) => {
                let book: WorldBook =
                    serde_json::from_value(doc).map_err(|error| BookError::Json(error))?;
                Ok(Book::World(book))
            }
            // Ordered array of entries: character book.
            Some(Value::Array(_)) => {
                let book: CharacterBook =
                    serde_json::from_value(doc).map_err(|error| BookError::Json(error))?;
                Ok(Book::Character(book))
            }
            _ => Err(BookError::NotALorebook(
                "no 'entries' dictionary or array, and no 'data.character_book'".to_string(),
            )),
        }
    }

    /// Serialize in the book's own format (dictionary vs array,
    /// camelCase vs `extensions` snake_case).
    pub fn to_json_string(&self) -> Result<String, BookError> {
        let result = match self {
            Book::World(book) => serde_json::to_string_pretty(book),
            Book::Character(book) => serde_json::to_string_pretty(book),
        };
        result.map_err(|error| BookError::Json(error))
    }

    /// Save to disk in the book's own format.
    pub fn save_to_path(&self, path: &Path) -> Result<(), BookError> {
        let text = self.to_json_string()?;
        std::fs::write(path, text).map_err(|error| BookError::Io(error.to_string()))
    }

    pub fn book_type(&self) -> BookType {
        match self {
            Book::World(_) => BookType::World,
            Book::Character(_) => BookType::Character,
        }
    }

    /// The book's own name, when the format stores one (character
    /// books do; world books take their name from the file, which the
    /// GUI supplies).
    pub fn book_name(&self) -> Option<&str> {
        match self {
            Book::World(_) => None,
            Book::Character(book) => book.name.as_deref(),
        }
    }

    /// Entry count, for status bar messages.
    pub fn entry_count(&self) -> usize {
        match self {
            Book::World(book) => book.entries.len(),
            Book::Character(book) => book.entries.len(),
        }
    }
}

// ---------------------------------------------------------------------
// world_book (docs/book_world.md)
// ---------------------------------------------------------------------

/// A SillyTavern world info file: `{ "entries": { "0": {...} } }`.
///
/// The dictionary keys are stringified integer ids in JSON; they are
/// stored as `u32` here so they sort numerically and round-trip in the
/// same string form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WorldBook {
    #[serde(default)]
    pub entries: BTreeMap<u32, WorldEntry>,
    /// Standalone world info files may carry an `originalData` blob;
    /// preserved as-is.
    #[serde(rename = "originalData", default, skip_serializing_if = "Option::is_none")]
    pub original_data: Option<Value>,
    /// Any other root fields the frontend stored.
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

/// One world info entry. Field names follow the JSON exactly
/// (camelCase per docs/book_world.md).
#[allow(non_snake_case)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WorldEntry {
    #[serde(default)]
    pub uid: i64,
    #[serde(default)]
    pub key: Vec<String>,
    #[serde(default)]
    pub keysecondary: Vec<String>,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub constant: bool,
    #[serde(default)]
    pub vectorized: bool,
    #[serde(default)]
    pub selective: bool,
    #[serde(default)]
    pub selectiveLogic: i64,
    #[serde(default)]
    pub addMemo: bool,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub position: i64,
    #[serde(default)]
    pub disable: bool,
    #[serde(default)]
    pub excludeRecursion: bool,
    #[serde(default)]
    pub preventRecursion: bool,
    #[serde(default)]
    pub delayUntilRecursion: bool,
    #[serde(default)]
    pub probability: i64,
    #[serde(default)]
    pub useProbability: bool,
    #[serde(default)]
    pub depth: i64,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub groupOverride: bool,
    #[serde(default)]
    pub groupWeight: i64,
    #[serde(default)]
    pub scanDepth: Option<i64>,
    #[serde(default)]
    pub caseSensitive: Option<bool>,
    #[serde(default)]
    pub matchWholeWords: Option<bool>,
    #[serde(default)]
    pub useGroupScoring: Option<bool>,
    #[serde(default)]
    pub automationId: String,
    #[serde(default)]
    pub role: Option<i64>,
    #[serde(default)]
    pub sticky: i64,
    #[serde(default)]
    pub cooldown: i64,
    #[serde(default)]
    pub delay: i64,
    #[serde(default)]
    pub displayIndex: i64,
    /// Any other entry fields the frontend stored.
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

// ---------------------------------------------------------------------
// character_book (docs/book_character.md)
// ---------------------------------------------------------------------

/// A character card spec V2/V3 `character_book`: book-level metadata
/// plus an ordered array of entries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CharacterBook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_depth: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_budget: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recursive_scanning: Option<bool>,
    /// Frontend-specific book-level metadata, preserved as-is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Map<String, Value>>,
    #[serde(default)]
    pub entries: Vec<CharacterEntry>,
    /// Any other book-level fields the frontend stored.
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

/// Entry placement. The V2/V3 spec says string (`"before_char"` /
/// `"after_char"`), but SillyTavern exports also use the integer form
/// and even an empty string, so the raw value is kept losslessly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BookPosition {
    Int(i64),
    Str(String),
}

/// One character book entry. Root field names follow the JSON exactly
/// (snake_case per docs/book_character.md, plus the two camelCase
/// fields SillyTavern stores inside `extensions`).
#[allow(non_snake_case)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CharacterEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_keys: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub constant: bool,
    #[serde(default)]
    pub selective: bool,
    #[serde(default)]
    pub insertion_order: i64,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<BookPosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_regex: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<CharacterExtensions>,
    /// Any other entry fields the frontend stored (e.g. the
    /// entry-level `probability`/`selectiveLogic` SillyTavern writes on
    /// export).
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

/// SillyTavern's `entries[i].extensions` object
/// (docs/book_character.md). Fields the model does not know land in
/// `extra` and are written back unchanged, so variant spellings
/// (e.g. `displayIndex` vs `display_index`) survive a round trip.
#[allow(non_snake_case)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CharacterExtensions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_recursion: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prevent_recursion: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_until_recursion: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_index: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub useProbability: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectiveLogic: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_override: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_weight: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_group_scoring: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_depth: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_whole_words: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vectorized: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addMemo: Option<bool>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample lorebook in `samples/` (a character card export),
    /// when present. Tests skip silently if it is absent.
    fn sample_path() -> Option<std::path::PathBuf> {
        let path = std::path::Path::new("samples/The Forgotten Realms - a D&D lorebook.json");
        path.is_file().then_some(path.to_path_buf())
    }

    fn round_trip(book: Book) -> Book {
        let text = book.to_json_string().expect("serialize");
        Book::from_str(&text).expect("reparse")
    }

    #[test]
    fn classifies_world_book() {
        let doc = serde_json::json!({
            "entries": {
                "0": { "uid": 0, "key": ["alpha"], "content": "a" },
                "1": { "uid": 1, "key": ["beta"], "content": "b" }
            }
        });
        let book = Book::from_value(doc).expect("parse");
        assert_eq!(book.book_type(), BookType::World);
        assert_eq!(book.entry_count(), 2);
    }

    #[test]
    fn classifies_character_book() {
        let doc = serde_json::json!({
            "name": "Example Lorebook",
            "entries": [
                { "keys": ["primary_trigger"], "content": "x",
                  "enabled": true, "insertion_order": 100 }
            ]
        });
        let book = Book::from_value(doc).expect("parse");
        assert_eq!(book.book_type(), BookType::Character);
        assert_eq!(book.book_name(), Some("Example Lorebook"));
        assert_eq!(book.entry_count(), 1);
    }

    #[test]
    fn classifies_character_card_wrapper() {
        let doc = serde_json::json!({
            "spec": "chara_card_v2",
            "data": {
                "name": "Some Character",
                "character_book": {
                    "name": "Embedded Book",
                    "entries": [
                        { "keys": ["k"], "content": "c", "enabled": true }
                    ]
                }
            }
        });
        let book = Book::from_value(doc).expect("parse");
        assert_eq!(book.book_type(), BookType::Character);
        assert_eq!(book.book_name(), Some("Embedded Book"));
    }

    #[test]
    fn rejects_non_lorebook_json() {
        // Valid JSON, no entries anywhere.
        let doc = serde_json::json!({ "hello": "world" });
        let error = Book::from_value(doc).unwrap_err();
        assert!(matches!(error, BookError::NotALorebook(_)));

        // Not JSON at all.
        let error = Book::from_str("definitely not json").unwrap_err();
        assert!(matches!(error, BookError::Json(_)));
    }

    #[test]
    fn world_book_round_trips_with_all_fields() {
        let doc = serde_json::json!({
            "entries": {
                "0": {
                    "uid": 0,
                    "key": ["Seventh Drainage District", "drainage district"],
                    "keysecondary": ["flood", "missing"],
                    "comment": "Location: Seventh Drainage District",
                    "content": "The Seventh Drainage District was sealed.",
                    "constant": false,
                    "vectorized": false,
                    "selective": true,
                    "selectiveLogic": 0,
                    "addMemo": true,
                    "order": 100,
                    "position": 0,
                    "disable": false,
                    "excludeRecursion": false,
                    "preventRecursion": false,
                    "delayUntilRecursion": false,
                    "probability": 100,
                    "useProbability": true,
                    "depth": 4,
                    "group": "",
                    "groupOverride": false,
                    "groupWeight": 100,
                    "scanDepth": null,
                    "caseSensitive": null,
                    "matchWholeWords": null,
                    "useGroupScoring": null,
                    "automationId": "",
                    "role": null,
                    "sticky": 0,
                    "cooldown": 0,
                    "delay": 0,
                    "displayIndex": 0,
                    "customFrontendField": { "nested": true }
                }
            },
            "originalData": { "keep": "me" }
        });
        let book = Book::from_value(doc).expect("parse");
        assert_eq!(book.book_type(), BookType::World);
        let reloaded = round_trip(book.clone());
        assert_eq!(book, reloaded);
        if let Book::World(world) = &reloaded {
            // Dictionary keys and uids agree.
            assert!(world.entries.iter().all(|(key, entry)| *key as i64 == entry.uid));
            // Unknown fields survive.
            assert!(world.entries[&0].extra.contains_key("customFrontendField"));
            assert!(world.original_data.is_some());
        } else {
            panic!("expected world book");
        }
    }

    #[test]
    fn character_book_round_trips_with_all_fields() {
        let doc = serde_json::json!({
            "name": "Seventh Drainage District Lore",
            "description": "World info embedded in character card.",
            "scan_depth": 4,
            "token_budget": 500,
            "recursive_scanning": false,
            "extensions": { "frontend": "specific" },
            "entries": [
                {
                    "id": 0,
                    "keys": ["Seventh Drainage District", "drainage district"],
                    "secondary_keys": ["flood", "missing"],
                    "comment": "Location: Seventh Drainage District",
                    "name": "Location: Seventh Drainage District",
                    "content": "The Seventh Drainage District was sealed.",
                    "constant": false,
                    "selective": true,
                    "insertion_order": 100,
                    "enabled": true,
                    "position": "before_char",
                    "use_regex": true,
                    "case_sensitive": false,
                    "priority": 10,
                    "extensions": {
                        "position": 0,
                        "exclude_recursion": false,
                        "display_index": 0,
                        "probability": 100,
                        "useProbability": true,
                        "depth": 4,
                        "selectiveLogic": 0,
                        "group": "",
                        "group_override": false,
                        "group_weight": 100,
                        "prevent_recursion": false,
                        "delay_until_recursion": false,
                        "scan_depth": null,
                        "match_whole_words": null,
                        "use_group_scoring": null,
                        "case_sensitive": null,
                        "automation_id": "",
                        "role": 0,
                        "vectorized": false,
                        "sticky": 0,
                        "cooldown": 0,
                        "delay": 0,
                        "customFrontendField": 42
                    }
                }
            ]
        });
        let book = Book::from_value(doc).expect("parse");
        assert_eq!(book.book_type(), BookType::Character);
        let reloaded = round_trip(book.clone());
        assert_eq!(book, reloaded);
        if let Book::Character(book) = &reloaded {
            let entry = &book.entries[0];
            let extensions = entry.extensions.as_ref().expect("extensions");
            assert!(extensions.extra.contains_key("customFrontendField"));
        } else {
            panic!("expected character book");
        }
    }

    #[test]
    fn tolerant_of_export_variants() {
        // Real exports mix integer and string placement, and add
        // fields beyond the spec at both levels.
        let doc = serde_json::json!({
            "name": "Quirks",
            "entries": [
                { "id": 1, "keys": ["a"], "content": "x", "enabled": true,
                  "insertion_order": 100, "position": 1,
                  "probability": 100, "selectiveLogic": 0,
                  "extensions": {
                      "displayIndex": 3, "excludeRecursion": false,
                      "addMemo": true, "characterFilter": null,
                      "embedded": false, "linked": false, "weight": 100
                  } },
                { "id": 2, "keys": ["b"], "content": "y", "enabled": true,
                  "insertion_order": 100, "position": "after_char" },
                { "id": 3, "keys": ["c"], "content": "z", "enabled": true,
                  "insertion_order": 100, "position": "" }
            ]
        });
        let book = Book::from_value(doc).expect("parse");
        let reloaded = round_trip(book.clone());
        assert_eq!(book, reloaded);
    }

    #[test]
    fn loads_the_sample_lorebook() {
        let Some(path) = sample_path() else {
            return; // samples are not part of a fresh clone
        };
        let book = Book::from_path(&path).expect("sample must parse");
        assert_eq!(book.book_type(), BookType::Character);
        let name = book.book_name().expect("sample has a name").to_string();
        let reloaded = round_trip(book.clone());
        assert_eq!(book, reloaded);
        assert_eq!(reloaded.book_name(), Some(name.as_str()));
        // The sample is large; a full reload must preserve every entry.
        assert_eq!(book.entry_count(), reloaded.entry_count());
    }
}
