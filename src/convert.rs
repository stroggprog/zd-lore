//! Lorebook conversion: stage 6 of docs/IMPLEMENTATION.md.
//!
//! GUI-free conversion between the two formats, following
//! docs/book_differences.md: SillyTavern-specific fields travel in
//! `extensions` (camelCase to snake_case where the spec says so),
//! `disable`/`enabled` invert, `comment` populates both `comment` and
//! `name` on the character side, and the numerical position is
//! preserved exactly via `extensions.position` while the root
//! `position` is normalised to the before/after form. Fields the
//! target format requires get the defaults from docs/book_world.md
//! and docs/book_character.md.

use crate::book::{
    Book, BookPosition, BookType, CharacterBook, CharacterEntry, CharacterExtensions, WorldBook,
    WorldEntry,
};
use serde_json::{Map, Value};

/// Convert a book to the target format. Converting to the type the
/// book already has returns a copy.
pub fn convert(book: &Book, target: BookType) -> Book {
    match (book, target) {
        (Book::World(world), BookType::World) => Book::World(world.clone()),
        (Book::Character(character), BookType::Character) => {
            Book::Character(character.clone())
        }
        (Book::World(world), BookType::Character) => {
            Book::Character(world_to_character(world))
        }
        (Book::Character(character), BookType::World) => {
            Book::World(character_to_world(character))
        }
    }
}

/// SillyTavern world info -> character card spec book.
///
/// The world file's non-standard root fields (and `originalData`)
/// travel in the character book's `extensions` so nothing is lost.
pub fn world_to_character(world: &WorldBook) -> CharacterBook {
    let mut extensions: Map<String, Value> = world.extra.clone();
    if let Some(original_data) = &world.original_data {
        extensions.insert("originalData".to_string(), original_data.clone());
    }
    CharacterBook {
        // The character format's book-level metadata has no world
        // equivalent; left absent (the minimal valid schema only
        // requires `entries`).
        name: None,
        description: None,
        scan_depth: None,
        token_budget: None,
        recursive_scanning: None,
        extensions: if extensions.is_empty() { None } else { Some(extensions) },
        entries: world
            .entries
            .values()
            .map(world_entry_to_character)
            .collect(),
        extra: Map::new(),
    }
}

fn world_entry_to_character(world: &WorldEntry) -> CharacterEntry {
    // Root position is normalised to the before/after form; the exact
    // numerical position is preserved via extensions.position
    // (docs/book_differences.md, placement handling).
    let root_position = if world.position == 1 { 1 } else { 0 };
    let not_empty = |text: &str| !text.is_empty();
    CharacterEntry {
        id: Some(world.uid),
        keys: world.key.clone(),
        secondary_keys: if world.keysecondary.is_empty() {
            None
        } else {
            Some(world.keysecondary.clone())
        },
        // SillyTavern populates both on export.
        comment: Some(world.comment.clone()).filter(|c| not_empty(c)),
        name: Some(world.comment.clone()).filter(|c| not_empty(c)),
        content: world.content.clone(),
        constant: world.constant,
        selective: world.selective,
        insertion_order: world.order,
        enabled: !world.disable,
        position: Some(BookPosition::Int(root_position)),
        // V3-only root fields with no world equivalent.
        use_regex: None,
        case_sensitive: None,
        priority: None,
        extensions: Some(CharacterExtensions {
            position: Some(world.position),
            exclude_recursion: Some(world.excludeRecursion),
            prevent_recursion: Some(world.preventRecursion),
            delay_until_recursion: Some(world.delayUntilRecursion),
            display_index: Some(world.displayIndex),
            probability: Some(world.probability),
            useProbability: Some(world.useProbability),
            depth: Some(world.depth),
            selectiveLogic: Some(world.selectiveLogic),
            group: Some(world.group.clone()).filter(|g| not_empty(g)),
            group_override: Some(world.groupOverride),
            group_weight: Some(world.groupWeight),
            use_group_scoring: world.useGroupScoring,
            scan_depth: world.scanDepth,
            match_whole_words: world.matchWholeWords,
            case_sensitive: world.caseSensitive,
            automation_id: Some(world.automationId.clone()).filter(|a| not_empty(a)),
            role: world.role,
            vectorized: Some(world.vectorized),
            sticky: Some(world.sticky),
            cooldown: Some(world.cooldown),
            delay: Some(world.delay),
            // SillyTavern exports `addMemo` in extensions.
            addMemo: Some(world.addMemo),
            extra: world.extra.clone(),
        }),
        extra: world.extra.clone(),
    }
}

/// Character card spec book -> SillyTavern world info.
///
/// The character book's own metadata (name, description, book-level
/// settings and its `extensions` object) travels in the world file's
/// extra root fields so nothing is lost; per docs/book_differences.md
/// SillyTavern keeps that data in settings, not in world files, but
/// preserving it beats dropping it.
pub fn character_to_world(character: &CharacterBook) -> WorldBook {
    let mut extra: Map<String, Value> = Map::new();
    if let Some(name) = &character.name {
        extra.insert("name".to_string(), Value::String(name.clone()));
    }
    if let Some(description) = &character.description {
        extra.insert(
            "description".to_string(),
            Value::String(description.clone()),
        );
    }
    if let Some(scan_depth) = character.scan_depth {
        extra.insert("scan_depth".to_string(), Value::from(scan_depth));
    }
    if let Some(token_budget) = character.token_budget {
        extra.insert("token_budget".to_string(), Value::from(token_budget));
    }
    if let Some(recursive_scanning) = character.recursive_scanning {
        extra.insert("recursive_scanning".to_string(), Value::from(recursive_scanning));
    }
    let mut original_data = None;
    if let Some(extensions) = &character.extensions {
        let mut map = extensions.clone();
        // `originalData` is a known standalone world-file field; the
        // world -> character conversion parks it in extensions, so
        // restore it there instead of nesting it.
        if let Some(value) = map.remove("originalData") {
            original_data = Some(value);
        }
        if !map.is_empty() {
            extra.insert("extensions".to_string(), Value::Object(map));
        }
    }
    // The world dictionary is keyed by unique integer ids; duplicate
    // (or negative) ids get the next free id so no entry is lost.
    let mut used: std::collections::HashSet<u32> = std::collections::HashSet::new();
    WorldBook {
        entries: character
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let mut uid = entry.id.unwrap_or(index as i64).max(0) as u32;
                while !used.insert(uid) {
                    uid += 1;
                }
                (uid, character_entry_to_world(entry, uid as i64))
            })
            .collect(),
        original_data,
        extra,
    }
}

fn character_entry_to_world(entry: &CharacterEntry, uid: i64) -> WorldEntry {
    let extensions = entry.extensions.as_ref();
    let empty = CharacterExtensions::default();
    let extensions = extensions.unwrap_or(&empty);
    // SillyTavern reads extensions.position first, falling back to the
    // root position (docs/book_differences.md): preserve the exact
    // numerical position when present.
    let position = match extensions.position {
        Some(position) => position,
        None => match entry.position.as_ref() {
            Some(BookPosition::Int(value)) => *value,
            Some(BookPosition::Str(text)) if text == "after_char" => 1,
            _ => 0,
        },
    };
    let comment = entry
        .comment
        .clone()
        .or_else(|| entry.name.clone())
        .unwrap_or_default();
    WorldEntry {
        uid,
        key: entry.keys.clone(),
        keysecondary: entry.secondary_keys.clone().unwrap_or_default(),
        comment,
        content: entry.content.clone(),
        constant: entry.constant,
        vectorized: extensions.vectorized.unwrap_or(false),
        selective: entry.selective,
        selectiveLogic: extensions.selectiveLogic.unwrap_or(0),
        addMemo: extensions.addMemo.unwrap_or(true),
        order: entry.insertion_order,
        position,
        disable: !entry.enabled,
        excludeRecursion: extensions.exclude_recursion.unwrap_or(false),
        preventRecursion: extensions.prevent_recursion.unwrap_or(false),
        delayUntilRecursion: extensions.delay_until_recursion.unwrap_or(false),
        probability: extensions.probability.unwrap_or(100),
        useProbability: extensions.useProbability.unwrap_or(true),
        depth: extensions.depth.unwrap_or(4),
        group: extensions.group.clone().unwrap_or_default(),
        groupOverride: extensions.group_override.unwrap_or(false),
        groupWeight: extensions.group_weight.unwrap_or(100),
        scanDepth: extensions.scan_depth,
        caseSensitive: extensions.case_sensitive.or(entry.case_sensitive),
        matchWholeWords: extensions.match_whole_words,
        useGroupScoring: extensions.use_group_scoring,
        automationId: extensions.automation_id.clone().unwrap_or_default(),
        role: extensions.role,
        sticky: extensions.sticky.unwrap_or(0),
        cooldown: extensions.cooldown.unwrap_or(0),
        delay: extensions.delay.unwrap_or(0),
        displayIndex: extensions.display_index.unwrap_or(uid),
        extra: entry.extra.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world_with_all_fields() -> WorldBook {
        let text = r#"{
            "entries": {
                "0": {
                    "uid": 0,
                    "key": ["alpha"],
                    "keysecondary": ["beta"],
                    "comment": "First",
                    "content": "one",
                    "constant": true,
                    "vectorized": true,
                    "selective": true,
                    "selectiveLogic": 2,
                    "addMemo": false,
                    "order": 42,
                    "position": 5,
                    "disable": true,
                    "excludeRecursion": true,
                    "preventRecursion": true,
                    "delayUntilRecursion": true,
                    "probability": 50,
                    "useProbability": false,
                    "depth": 9,
                    "group": "g",
                    "groupOverride": true,
                    "groupWeight": 33,
                    "scanDepth": 6,
                    "caseSensitive": true,
                    "matchWholeWords": false,
                    "useGroupScoring": true,
                    "automationId": "auto",
                    "role": 1,
                    "sticky": 3,
                    "cooldown": 4,
                    "delay": 5,
                    "displayIndex": 7,
                    "extraField": "kept"
                }
            },
            "originalData": { "keep": "me" }
        }"#;
        match Book::from_str(text).expect("parse") {
            Book::World(world) => world,
            _ => panic!("expected world book"),
        }
    }

    #[test]
    fn world_to_character_maps_all_fields() {
        let character = world_to_character(&world_with_all_fields());
        let entry = &character.entries[0];
        assert_eq!(entry.id, Some(0));
        assert_eq!(entry.keys, vec!["alpha"]);
        assert_eq!(entry.secondary_keys.as_deref(), Some(&["beta".to_string()][..]));
        assert_eq!(entry.comment.as_deref(), Some("First"));
        assert_eq!(entry.name.as_deref(), Some("First"));
        assert_eq!(entry.content, "one");
        assert!(entry.constant);
        assert!(entry.selective);
        assert_eq!(entry.insertion_order, 42);
        assert!(!entry.enabled, "disable true inverts to enabled false");
        // Root position normalised; exact value preserved in
        // extensions.position.
        assert_eq!(entry.position, Some(BookPosition::Int(0)));
        let extensions = entry.extensions.as_ref().expect("extensions");
        assert_eq!(extensions.position, Some(5));
        assert_eq!(extensions.selectiveLogic, Some(2));
        assert_eq!(extensions.addMemo, Some(false));
        assert_eq!(extensions.display_index, Some(7));
        assert_eq!(extensions.probability, Some(50));
        assert_eq!(extensions.useProbability, Some(false));
        assert_eq!(extensions.depth, Some(9));
        assert_eq!(extensions.role, Some(1));
        assert_eq!(extensions.scan_depth, Some(6));
        assert_eq!(extensions.case_sensitive, Some(true));
        assert_eq!(extensions.automation_id.as_deref(), Some("auto"));
        assert_eq!(extensions.sticky, Some(3));
        assert!(extensions.exclude_recursion == Some(true));
        // Unknown fields travel in extra at both levels.
        assert!(entry.extra.contains_key("extraField"));
        // Book-level: the world file's originalData is preserved (and
        // restored to its own field by the reverse conversion).
        let extensions = character.extensions.as_ref().expect("book extensions");
        assert!(extensions.contains_key("originalData"));
    }

    #[test]
    fn character_to_world_maps_all_fields() {
        let character = world_to_character(&world_with_all_fields());
        let world = character_to_world(&character);
        let entry = &world.entries[&0];
        assert_eq!(entry.uid, 0);
        assert_eq!(entry.key, vec!["alpha"]);
        assert_eq!(entry.keysecondary, vec!["beta"]);
        assert_eq!(entry.comment, "First");
        assert_eq!(entry.content, "one");
        assert!(entry.constant);
        assert!(entry.selective);
        assert_eq!(entry.order, 42);
        assert!(entry.disable, "enabled false inverts to disable true");
        // The exact position survives via extensions.position.
        assert_eq!(entry.position, 5);
        assert_eq!(entry.selectiveLogic, 2);
        assert_eq!(entry.addMemo, false);
        assert_eq!(entry.displayIndex, 7);
        assert_eq!(entry.probability, 50);
        assert_eq!(entry.useProbability, false);
        assert_eq!(entry.depth, 9);
        assert_eq!(entry.role, Some(1));
        assert_eq!(entry.scanDepth, Some(6));
        assert_eq!(entry.caseSensitive, Some(true));
        assert_eq!(entry.automationId, "auto");
        assert_eq!(entry.sticky, 3);
        assert!(entry.excludeRecursion);
        assert!(entry.extra.contains_key("extraField"));
        // Book-level metadata is preserved: originalData is restored
        // to the world file's own field.
        assert!(world.original_data.is_some());
    }

    #[test]
    fn world_round_trips_through_character() {
        let original = Book::World(world_with_all_fields());
        let round = convert(&convert(&original, BookType::Character), BookType::World);
        assert_eq!(original, round);
    }

    #[test]
    fn character_round_trips_entry_level() {
        let text = r#"{
            "name": "Book",
            "description": "About",
            "scan_depth": 4,
            "token_budget": 500,
            "recursive_scanning": false,
            "entries": [
                {
                    "id": 3,
                    "keys": ["k"],
                    "secondary_keys": ["s"],
                    "comment": "c",
                    "content": "x",
                    "constant": false,
                    "selective": true,
                    "insertion_order": 10,
                    "enabled": false,
                    "position": "after_char",
                    "extensions": {
                        "position": 1,
                        "exclude_recursion": true,
                        "display_index": 2,
                        "probability": 80,
                        "useProbability": true,
                        "depth": 2,
                        "selectiveLogic": 1,
                        "role": 2,
                        "vectorized": true,
                        "sticky": 1,
                        "cooldown": 2,
                        "delay": 3
                    }
                }
            ]
        }"#;
        let character = match Book::from_str(text).expect("parse") {
            Book::Character(character) => character,
            _ => panic!(),
        };
        let world = character_to_world(&character);
        let entry = &world.entries[&3];
        assert_eq!(entry.uid, 3);
        assert!(entry.disable, "enabled false inverts");
        // Root "after_char" with extensions.position 1: the exact
        // numerical value wins.
        assert_eq!(entry.position, 1);
        assert_eq!(entry.order, 10);
        assert_eq!(entry.probability, 80);
        assert_eq!(entry.displayIndex, 2);
        assert!(entry.excludeRecursion);
        assert_eq!(entry.role, Some(2));
        // Back to character: entry-level fields survive.
        let world_book = Book::World(world);
        let round = convert(&convert(&world_book, BookType::Character), BookType::World);
        let entry = match &round {
            Book::World(world) => &world.entries[&3],
            _ => panic!(),
        };
        assert_eq!(entry.uid, 3);
        assert_eq!(entry.key, vec!["k"]);
        assert_eq!(entry.order, 10);
        assert!(entry.disable);
        // The extension position survives the double conversion.
        // (Root -> world uses extensions.position, then back again.)
        let character = convert(&world_book, BookType::Character);
        let entry = match &character {
            Book::Character(character) => &character.entries[0],
            _ => panic!(),
        };
        let extensions = entry.extensions.as_ref().expect("extensions");
        assert_eq!(extensions.position, Some(1));
        assert_eq!(extensions.probability, Some(80));
        assert_eq!(extensions.display_index, Some(2));
        assert!(extensions.exclude_recursion == Some(true));
    }

    #[test]
    fn duplicate_ids_are_made_unique() {
        // Two entries with the same id (and one with none): none may
        // be lost when building the world dictionary.
        let text = r#"{
            "name": "Dupes",
            "entries": [
                { "id": 4, "keys": ["a"], "content": "x", "enabled": true,
                  "insertion_order": 100 },
                { "id": 4, "keys": ["b"], "content": "y", "enabled": true,
                  "insertion_order": 100 },
                { "keys": ["c"], "content": "z", "enabled": true,
                  "insertion_order": 100 }
            ]
        }"#;
        let character = match Book::from_str(text).expect("parse") {
            Book::Character(character) => character,
            _ => panic!(),
        };
        let world = character_to_world(&character);
        assert_eq!(world.entries.len(), 3, "no entry may be lost");
        assert_eq!(world.entries[&4].key, vec!["a"]);
        assert_eq!(world.entries[&5].key, vec!["b"]);
        assert_eq!(world.entries[&2].key, vec!["c"]);
    }

    #[test]
    fn empty_books_convert() {
        let world = WorldBook::default();
        let character = world_to_character(&world);
        assert!(character.entries.is_empty());
        let back = character_to_world(&character);
        assert!(back.entries.is_empty());
    }

    #[test]
    fn extreme_field_values_round_trip() {
        let text = r#"{
            "entries": {
                "0": {
                    "uid": 0,
                    "key": ["émoji 📚", ""],
                    "content": "very long … and unicode: 世界",
                    "comment": "",
                    "order": 9223372036854775807,
                    "probability": 0,
                    "useProbability": false,
                    "depth": 0,
                    "position": 7,
                    "groupWeight": -5,
                    "sticky": -1,
                    "cooldown": -2,
                    "delay": -3,
                    "displayIndex": -9,
                    "role": 2,
                    "selectiveLogic": 3
                }
            }
        }"#;
        let book = Book::from_str(text).expect("parse");
        let round = convert(&convert(&book, BookType::Character), BookType::World);
        assert_eq!(book, round);
    }
}
