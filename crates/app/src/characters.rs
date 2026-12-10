//! Cast of characters for a project or document: Manuskript-inspired narrative fields
//! (importance, snowflake arc, custom traits, free-form notes) stored as plain JSON.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use l10n::{tr, trc};
use serde::{Deserialize, Serialize};

use crate::files;
use crate::project;

pub const FORMAT_VERSION: u32 = 1;

/// Eight editorial ink swatches that stay legible on both paper-light and midnight-dark themes.
pub const SWATCHES: [u32; 8] = [
    0x8a80d8, // violet
    0xc97b5d, // terracotta
    0x4e9a8e, // teal
    0x6b9e78, // sage
    0xd49a4a, // ochre
    0xc75c6a, // crimson
    0x5a82b8, // cobalt
    0xa46ea8, // plum
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Importance {
    #[default]
    Main,
    Secondary,
    Minor,
}

impl Importance {
    pub const ALL: [Importance; 3] = [Importance::Main, Importance::Secondary, Importance::Minor];

    pub fn label(self) -> &'static str {
        match self {
            Importance::Main => trc!("character importance", "Main"),
            Importance::Secondary => trc!("character importance", "Secondary"),
            Importance::Minor => trc!("character importance", "Minor"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterTrait {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Character {
    pub id: String,
    pub name: String,
    pub role: String,
    pub importance: Importance,
    pub color: u32,
    pub summary_line: String,
    pub motivation: String,
    pub goal: String,
    pub conflict: String,
    pub epiphany: String,
    pub summary_full: String,
    pub traits: Vec<CharacterTrait>,
    pub notes: String,
}

impl Default for Character {
    fn default() -> Self {
        Character {
            id: next_id(),
            name: String::new(),
            role: String::new(),
            importance: Importance::Main,
            color: SWATCHES[0],
            summary_line: String::new(),
            motivation: String::new(),
            goal: String::new(),
            conflict: String::new(),
            epiphany: String::new(),
            summary_full: String::new(),
            traits: Vec::new(),
            notes: String::new(),
        }
    }
}

impl Character {
    pub fn display_name(&self) -> &str {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            tr!("Untitled character")
        } else {
            trimmed
        }
    }

    /// One or two uppercase initials for the monogram emblem.
    pub fn initials(&self) -> String {
        let words: Vec<&str> = self.name.split_whitespace().filter(|w| !w.is_empty()).collect();
        match words.as_slice() {
            [] => "?".to_string(),
            [only] => only.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".to_string()),
            [first, .., last] => {
                let mut out = String::new();
                if let Some(c) = first.chars().next() {
                    out.extend(c.to_uppercase());
                }
                if let Some(c) = last.chars().next() {
                    out.extend(c.to_uppercase());
                }
                out
            }
        }
    }

    pub fn preview_line(&self) -> &str {
        let role = self.role.trim();
        if !role.is_empty() {
            return role;
        }
        self.summary_line.trim()
    }

    pub fn matches_query(&self, query_lower: &str) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        let has = |s: &str| s.to_lowercase().contains(query_lower);
        has(&self.name)
            || has(&self.role)
            || has(&self.summary_line)
            || has(&self.motivation)
            || has(&self.goal)
            || has(&self.conflict)
            || has(&self.epiphany)
            || has(&self.summary_full)
            || has(&self.notes)
            || self.traits.iter().any(|t| has(&t.name) || has(&t.value))
    }

    /// Formats the character dossier as clean Markdown for clipboard export.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# ");
        out.push_str(self.display_name());
        out.push('\n');

        let mut meta = vec![self.importance.label().to_string()];
        if !self.role.trim().is_empty() {
            meta.push(self.role.trim().to_string());
        }
        out.push_str(&format!("*{}*\n", meta.join(" · ")));

        if !self.summary_line.trim().is_empty() {
            out.push_str(&format!("\n> {}\n", self.summary_line.trim()));
        }

        let arc_rows = [
            (tr!("Motivation"), self.motivation.trim()),
            (tr!("Goal"), self.goal.trim()),
            (tr!("Conflict"), self.conflict.trim()),
            (tr!("Epiphany"), self.epiphany.trim()),
        ];
        if arc_rows.iter().any(|(_, v)| !v.is_empty()) {
            out.push_str(&format!("\n## {}\n\n", tr!("Arc")));
            for (label, value) in arc_rows {
                if !value.is_empty() {
                    out.push_str(&format!("- **{label}:** {value}\n"));
                }
            }
        }

        if !self.summary_full.trim().is_empty() {
            out.push_str(&format!("\n## {}\n\n{}\n", tr!("Summary"), self.summary_full.trim()));
        }

        let non_empty_traits: Vec<&CharacterTrait> = self
            .traits
            .iter()
            .filter(|t| !t.name.trim().is_empty() || !t.value.trim().is_empty())
            .collect();
        if !non_empty_traits.is_empty() {
            out.push_str(&format!("\n## {}\n\n", tr!("Traits")));
            for t in non_empty_traits {
                let k = t.name.trim();
                let v = t.value.trim();
                if k.is_empty() {
                    out.push_str(&format!("- {v}\n"));
                } else if v.is_empty() {
                    out.push_str(&format!("- **{k}**\n"));
                } else {
                    out.push_str(&format!("- **{k}:** {v}\n"));
                }
            }
        }

        if !self.notes.trim().is_empty() {
            out.push_str(&format!("\n## {}\n\n{}\n", tr!("Notes"), self.notes.trim()));
        }

        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterBook {
    pub version: u32,
    pub characters: Vec<Character>,
}

impl Default for CharacterBook {
    fn default() -> Self {
        CharacterBook { version: FORMAT_VERSION, characters: Vec::new() }
    }
}

impl CharacterBook {
    pub fn load(path: &Path) -> CharacterBook {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return CharacterBook::default();
        };
        let mut book: CharacterBook = serde_json::from_str(&raw).unwrap_or_default();
        if book.version == 0 {
            book.version = FORMAT_VERSION;
        }
        for (i, ch) in book.characters.iter_mut().enumerate() {
            if ch.id.trim().is_empty() {
                ch.id = next_id();
            }
            if ch.color == 0 {
                ch.color = SWATCHES[i % SWATCHES.len()];
            }
        }
        book
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if self.characters.is_empty() && !path.exists() {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        files::write_atomic(path, &bytes)
    }

    pub fn add(&mut self, importance: Importance) -> String {
        let color = SWATCHES[self.characters.len() % SWATCHES.len()];
        let ch = Character { importance, color, ..Character::default() };
        let id = ch.id.clone();
        self.characters.push(ch);
        id
    }

    pub fn duplicate(&mut self, id: &str) -> Option<String> {
        let pos = self.characters.iter().position(|c| c.id == id)?;
        let mut copy = self.characters[pos].clone();
        copy.id = next_id();
        copy.color = SWATCHES[(self.characters.len()) % SWATCHES.len()];
        if !copy.name.trim().is_empty() {
            copy.name = tr!("{name} (copy)", name = copy.name.trim());
        }
        let new_id = copy.id.clone();
        self.characters.insert(pos + 1, copy);
        Some(new_id)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.characters.len();
        self.characters.retain(|c| c.id != id);
        self.characters.len() != before
    }

    pub fn get(&self, id: &str) -> Option<&Character> {
        self.characters.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Character> {
        self.characters.iter_mut().find(|c| c.id == id)
    }

    pub fn count_by_importance(&self, imp: Importance) -> usize {
        self.characters.iter().filter(|c| c.importance == imp).count()
    }

    pub fn filtered(&self, query: &str, importance: Option<Importance>) -> Vec<&Character> {
        let q = query.trim().to_lowercase();
        self.characters
            .iter()
            .filter(|c| importance.is_none_or(|imp| c.importance == imp) && c.matches_query(&q))
            .collect()
    }
}

/// Curated Manuskript-inspired trait presets for quick one-click insertion.
pub fn preset_traits() -> [&'static str; 9] {
    [
        tr!("Age"),
        tr!("Appearance"),
        tr!("Personality"),
        tr!("Strengths"),
        tr!("Flaws"),
        tr!("Voice"),
        tr!("Relationships"),
        tr!("Occupation"),
        tr!("Background"),
    ]
}

/// Where characters are saved: `<project>/characters.json` for projects, or inside the app support
/// directory for standalone and unsaved documents.
pub fn storage_path(project_root: Option<&Path>, doc_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(root) = project_root {
        return Some(project::characters_path(root));
    }
    let dir = files::support_dir()?.join("characters");
    match doc_path {
        Some(p) => {
            let real = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
            Some(dir.join(format!("{:016x}.json", fnv1a_64(real.to_string_lossy().as_bytes()))))
        }
        None => Some(dir.join("draft.json")),
    }
}

/// Counts case-insensitive whole-word occurrences of `name` inside `text`.
pub fn count_mentions(name: &str, text: &str) -> usize {
    let needle = name.trim().to_lowercase();
    if needle.len() < 2 || text.is_empty() {
        return 0;
    }
    let hay = text.to_lowercase();
    let mut count = 0;
    let mut from = 0;
    while let Some(rel) = hay[from..].find(&needle) {
        let start = from + rel;
        let end = start + needle.len();
        let before_ok = hay[..start].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let after_ok = hay[end..].chars().next().is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            count += 1;
        }
        from = end;
    }
    count
}

fn next_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("ch-{now:x}-{n:x}")
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::{count_mentions, storage_path, Character, CharacterBook, CharacterTrait, Importance, SWATCHES};
    use std::path::Path;

    #[test]
    fn initials_handle_unicode_and_single_names() {
        let ch = |name: &str| Character { name: name.into(), ..Character::default() };
        assert_eq!(ch("Rodion Raskólnikov").initials(), "RR");
        assert_eq!(ch("Sônia Marmeládova").initials(), "SM");
        assert_eq!(ch("Porfíri Petróvitch").initials(), "PP");
        assert_eq!(ch("Álvaro").initials(), "Á");
        assert_eq!(ch("   ").initials(), "?");
    }

    #[test]
    fn mentions_match_whole_words_case_insensitively() {
        let text = "Raskólnikov walked out. raskólnikov paused; Raskólnikov's coat was torn. Not Raskólnikovian.";
        assert_eq!(count_mentions("Raskólnikov", text), 3);
        assert_eq!(count_mentions("a", text), 0);
        assert_eq!(count_mentions("", text), 0);
    }

    #[test]
    fn book_round_trip_and_operations() {
        let dir = std::env::temp_dir().join(format!("dostoevsky-chars-test-{}", std::process::id()));
        let path = dir.join("characters.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut book = CharacterBook::default();
        // Empty book doesn't create a file on disk.
        book.save(&path).unwrap();
        assert!(!path.exists());

        let id1 = book.add(Importance::Main);
        {
            let c = book.get_mut(&id1).unwrap();
            c.name = "Rodion Raskólnikov".into();
            c.role = "Ex-student".into();
            c.motivation = "Prove his extraordinary-man theory".into();
            c.traits.push(CharacterTrait { name: "Age".into(), value: "23".into() });
        }
        let id2 = book.add(Importance::Secondary);
        book.get_mut(&id2).unwrap().name = "Sônia".into();
        assert_eq!(book.get(&id1).unwrap().color, SWATCHES[0]);
        assert_eq!(book.get(&id2).unwrap().color, SWATCHES[1]);

        let dup_id = book.duplicate(&id2).unwrap();
        assert_eq!(book.characters.len(), 3);
        assert!(book.get(&dup_id).unwrap().name.contains("Sônia"));

        book.save(&path).unwrap();
        let loaded = CharacterBook::load(&path);
        assert_eq!(loaded.characters.len(), 3);
        assert_eq!(loaded.get(&id1).unwrap().name, "Rodion Raskólnikov");
        assert_eq!(loaded.filtered("extraordinary", None).len(), 1);
        assert_eq!(loaded.filtered("", Some(Importance::Secondary)).len(), 2);

        let md = loaded.get(&id1).unwrap().to_markdown();
        assert!(md.contains("# Rodion Raskólnikov"));
        assert!(md.contains("Prove his extraordinary-man theory"));
        assert!(md.contains("**Age:** 23"));

        assert!(book.remove(&dup_id));
        assert_eq!(book.characters.len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_path_uses_project_root_when_present() {
        let p = storage_path(Some(Path::new("/tmp/my-novel")), Some(Path::new("/tmp/my-novel/01.md"))).unwrap();
        assert_eq!(p, Path::new("/tmp/my-novel/characters.json"));
    }
}
