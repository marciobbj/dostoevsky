//! Book page types & layout configuration (title page, table of contents, dedication, epigraph,
//! paper trim size, and page order), saved as `pages.json` in a project or in the app support dir.

use std::path::{Path, PathBuf};

use export::{ChapterOpening, FrontMatter, FrontPage, Paper, Style};
use l10n::tr;
use serde::{Deserialize, Serialize};

use crate::files;
use crate::project;

pub const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSetup {
    pub version: u32,
    pub style: String,
    pub paper: String,
    pub whole_book: bool,
    pub page_numbers: bool,
    pub file_titles: bool,
    pub small_caps_opening: bool,
    pub opening_style: Option<String>,
    pub opening_words: u8,
    pub title_page: bool,
    pub title: String,
    pub subtitle: String,
    pub author: String,
    pub byline: String,
    pub dedication_page: bool,
    pub dedication: String,
    pub epigraph_page: bool,
    pub epigraph: String,
    pub epigraph_author: String,
    pub toc_page: bool,
    pub toc_title: String,
    pub front_order: Vec<String>,
}

impl Default for PageSetup {
    fn default() -> Self {
        PageSetup {
            version: FORMAT_VERSION,
            style: Style::Book.key().into(),
            paper: Paper::A5.key().into(),
            whole_book: true,
            page_numbers: true,
            file_titles: false,
            small_caps_opening: true,
            opening_style: None,
            opening_words: ChapterOpening::DEFAULT_WORDS,
            title_page: true,
            title: String::new(),
            subtitle: String::new(),
            author: String::new(),
            byline: String::new(),
            dedication_page: false,
            dedication: String::new(),
            epigraph_page: false,
            epigraph: String::new(),
            epigraph_author: String::new(),
            toc_page: false,
            toc_title: String::new(),
            front_order: FrontPage::DEFAULT_ORDER.iter().map(|p| p.key().to_string()).collect(),
        }
    }
}

impl PageSetup {
    pub fn load(path: &Path) -> PageSetup {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return PageSetup::default();
        };
        let mut s: PageSetup = serde_json::from_str(&raw).unwrap_or_default();
        s.normalize_order();
        s
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        files::write_atomic(path, &bytes)
    }

    pub fn style_enum(&self) -> Style {
        Style::from_key(&self.style).unwrap_or(Style::Book)
    }

    pub fn paper_enum(&self) -> Paper {
        Paper::from_key(&self.paper).unwrap_or(Paper::A5)
    }

    pub fn chapter_opening(&self) -> ChapterOpening {
        match &self.opening_style {
            Some(kind) => ChapterOpening::from_parts(kind, self.opening_words),
            None if !self.small_caps_opening => ChapterOpening::Off,
            None => ChapterOpening::Words(ChapterOpening::clamp_words(self.opening_words)),
        }
    }

    pub fn set_chapter_opening(&mut self, opening: ChapterOpening) {
        self.opening_style = Some(opening.kind_key().into());
        self.small_caps_opening = opening.is_on();
        if let Some(n) = opening.words() {
            self.opening_words = n;
        }
    }

    pub fn order(&self) -> Vec<FrontPage> {
        let mut out = Vec::new();
        for k in &self.front_order {
            if let Some(fp) = FrontPage::from_key(k) {
                if !out.contains(&fp) {
                    out.push(fp);
                }
            }
        }
        for fp in FrontPage::DEFAULT_ORDER {
            if !out.contains(&fp) {
                out.push(fp);
            }
        }
        out
    }

    pub fn normalize_order(&mut self) {
        self.front_order = self.order().into_iter().map(|p| p.key().to_string()).collect();
    }

    pub fn move_front(&mut self, page: FrontPage, delta: isize) -> bool {
        self.normalize_order();
        let key = page.key();
        let Some(pos) = self.front_order.iter().position(|k| k == key) else { return false };
        let target = pos as isize + delta;
        if target < 0 || target as usize >= self.front_order.len() {
            return false;
        }
        self.front_order.swap(pos, target as usize);
        true
    }

    pub fn is_enabled(&self, page: FrontPage) -> bool {
        match page {
            FrontPage::TitlePage => self.title_page,
            FrontPage::TableOfContents => self.toc_page,
            FrontPage::Dedication => self.dedication_page,
            FrontPage::Epigraph => self.epigraph_page,
        }
    }

    pub fn set_enabled(&mut self, page: FrontPage, on: bool) {
        match page {
            FrontPage::TitlePage => self.title_page = on,
            FrontPage::TableOfContents => self.toc_page = on,
            FrontPage::Dedication => self.dedication_page = on,
            FrontPage::Epigraph => self.epigraph_page = on,
        }
    }

    pub fn effective_toc_title(&self) -> String {
        let t = self.toc_title.trim();
        if t.is_empty() {
            tr!("Contents").to_string()
        } else {
            t.to_string()
        }
    }

    pub fn to_front_matter(&self) -> FrontMatter {
        FrontMatter {
            subtitle: self.subtitle.clone(),
            byline: self.byline.clone(),
            dedication_page: self.dedication_page,
            dedication: self.dedication.clone(),
            epigraph_page: self.epigraph_page,
            epigraph: self.epigraph.clone(),
            epigraph_author: self.epigraph_author.clone(),
            toc_page: self.toc_page,
            toc_title: self.effective_toc_title(),
            order: self.order(),
        }
    }
}

pub fn front_page_label(page: FrontPage) -> &'static str {
    match page {
        FrontPage::TitlePage => tr!("Title page"),
        FrontPage::TableOfContents => tr!("Table of contents"),
        FrontPage::Dedication => tr!("Dedication"),
        FrontPage::Epigraph => tr!("Epigraph"),
    }
}

pub fn page_kind_label(kind: crate::pdf::PageKind) -> Option<&'static str> {
    match kind {
        crate::pdf::PageKind::TitlePage => Some(tr!("Title page")),
        crate::pdf::PageKind::TableOfContents => Some(tr!("Table of contents")),
        crate::pdf::PageKind::Dedication => Some(tr!("Dedication")),
        crate::pdf::PageKind::Epigraph => Some(tr!("Epigraph")),
        crate::pdf::PageKind::Part => Some(tr!("Part")),
        crate::pdf::PageKind::Body => None,
    }
}

pub fn storage_path(project_root: Option<&Path>, doc_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(root) = project_root {
        return Some(project::pages_path(root));
    }
    let dir = files::support_dir()?.join("pages");
    match doc_path {
        Some(p) => Some(dir.join(format!("{}.json", files::path_key(p)))),
        None => Some(dir.join("draft.json")),
    }
}

#[cfg(test)]
mod tests {
    use super::{storage_path, PageSetup};
    use export::FrontPage;
    use std::path::Path;

    #[test]
    fn setup_round_trips_and_reorders_front_pages() {
        let dir = std::env::temp_dir().join(format!("dostoevsky-pages-test-{}", std::process::id()));
        let path = dir.join("pages.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut setup = PageSetup {
            subtitle: "Subtitle".into(),
            toc_page: true,
            epigraph_page: true,
            epigraph: "A quote.".into(),
            ..Default::default()
        };
        assert!(setup.move_front(FrontPage::Epigraph, -1));
        assert_eq!(setup.order(), vec![FrontPage::TitlePage, FrontPage::TableOfContents, FrontPage::Epigraph, FrontPage::Dedication]);

        setup.save(&path).unwrap();
        let loaded = PageSetup::load(&path);
        assert_eq!(loaded.subtitle, "Subtitle");
        assert!(loaded.toc_page && loaded.epigraph_page);
        assert_eq!(loaded.order(), setup.order());

        let fm = loaded.to_front_matter();
        assert_eq!(fm.epigraph, "A quote.");
        assert_eq!(fm.order, setup.order());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_path_lives_in_project_root() {
        let p = storage_path(Some(Path::new("/tmp/book")), Some(Path::new("/tmp/book/01.md"))).unwrap();
        assert_eq!(p, Path::new("/tmp/book/pages.json"));
    }
}
