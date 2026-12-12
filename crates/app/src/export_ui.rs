use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use export::{Book, Chapter, ChapterOpening, ChapterTitles, FrontPage, Options, Paper, Paragraphs, Style, Text};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use l10n::{tr, trc, trn};
use serde::{Deserialize, Serialize};

use crate::actions::*;
use crate::format;
use crate::pages::{self, PageSetup};
use crate::prefs::{Alignment, Prefs};
use crate::project::Kind;
use crate::sheets::{button, Sheet};
use crate::theme::{self, c, ca};
use crate::view::{Mode, TextView, ViewEvent};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Word,
    Epub,
    Html,
    Markdown,
    Text,
}

impl Format {
    pub const ALL: [Format; 6] = [Format::Pdf, Format::Word, Format::Epub, Format::Html, Format::Markdown, Format::Text];

    fn key(self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Word => "docx",
            Format::Epub => "epub",
            Format::Html => "html",
            Format::Markdown => "md",
            Format::Text => "txt",
        }
    }

    fn from_key(k: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.key() == k)
    }

    pub fn extension(self) -> &'static str {
        self.key()
    }

    fn name(self) -> &'static str {
        match self {
            Format::Pdf => "PDF",
            Format::Word => "Word",
            Format::Epub => "ePub",
            Format::Html => tr!("Web page"),
            Format::Markdown => "Markdown",
            Format::Text => tr!("Plain text"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Format::Pdf => tr!("print, send"),
            Format::Word => tr!("for an editor"),
            Format::Epub => tr!("an ebook"),
            Format::Html => tr!("one .html"),
            Format::Markdown => tr!("other apps"),
            Format::Text => tr!("no markup"),
        }
    }

    /// Markdown and plain text have no type to set.
    pub fn styles(self) -> &'static [Style] {
        match self {
            Format::Pdf | Format::Word => &[Style::Page, Style::Manuscript, Style::Book],
            Format::Epub | Format::Html => &[Style::Page, Style::Book],
            Format::Markdown | Format::Text => &[],
        }
    }

    pub fn default_style(self) -> Style {
        match self {
            Format::Word => Style::Manuscript,
            Format::Epub => Style::Book,
            _ => Style::Page,
        }
    }

    fn paged(self) -> bool {
        matches!(self, Format::Pdf | Format::Word)
    }

    fn visual(self) -> bool {
        !matches!(self, Format::Markdown | Format::Text)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    Grid,
    Spread,
    Single,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportTab {
    #[default]
    General,
    Pages,
}

const ZOOM_STEPS: [u32; 8] = [35, 45, 55, 65, 80, 100, 125, 150];
const GRID_THUMB_PX: u32 = 420;
const SPREAD_THUMB_PX: u32 = 760;
const SINGLE_THUMB_PX: u32 = 1100;

fn style_name(s: Style) -> &'static str {
    match s {
        Style::Page => tr!("Page"),
        Style::Manuscript => tr!("Manuscript"),
        Style::Book => tr!("Book"),
    }
}

const FONTS: [&str; 11] = ["IBM Plex Mono", "JetBrains Mono", "iA Writer Quattro S", "Literata", "Iowan Old Style", "Charter", "Palatino", "Georgia", "Times New Roman", "Courier New", "Arial"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct TextMemo {
    font: String,
    size: f32,
    line_spacing: f32,
    justified: bool,
    hyphenate: bool,
    indented: bool,
}

impl TextMemo {
    fn of(t: &Text) -> TextMemo {
        TextMemo { font: t.font.clone(), size: t.size, line_spacing: t.line_spacing, justified: t.align == export::Align::Justified, hyphenate: t.hyphenate, indented: t.paragraphs == Paragraphs::Indented }
    }

    fn apply(&self, mut t: Text) -> Text {
        if !self.font.is_empty() {
            t.font = self.font.clone();
        }
        if self.size > 0. {
            t.size = self.size;
        }
        if self.line_spacing > 0. {
            t.line_spacing = self.line_spacing;
        }
        t.align = if self.justified { export::Align::Justified } else { export::Align::Left };
        t.hyphenate = self.hyphenate;
        t.paragraphs = if self.indented { Paragraphs::Indented } else { Paragraphs::Spaced };
        t
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningKind {
    Off,
    FirstLetter,
    Words,
    Both,
}

impl OpeningKind {
    fn from_opening(o: ChapterOpening) -> Self {
        match o {
            ChapterOpening::Off => Self::Off,
            ChapterOpening::FirstLetter => Self::FirstLetter,
            ChapterOpening::Words(_) => Self::Words,
            ChapterOpening::DropCapWords(_) => Self::Both,
        }
    }

    fn to_opening(self, words: u8) -> ChapterOpening {
        let n = ChapterOpening::clamp_words(words);
        match self {
            Self::Off => ChapterOpening::Off,
            Self::FirstLetter => ChapterOpening::FirstLetter,
            Self::Words => ChapterOpening::Words(n),
            Self::Both => ChapterOpening::DropCapWords(n),
        }
    }

    fn uses_words(self) -> bool {
        matches!(self, Self::Words | Self::Both)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    format: Option<String>,
    style: Option<String>,
    paper: Option<String>,
    whole_book: bool,
    title_page: Option<bool>,
    page_numbers: Option<bool>,
    small_caps_opening: Option<bool>,
    opening_style: Option<String>,
    opening_words: Option<u8>,
    comments: bool,
    my_comments: bool,
    contents: Option<bool>,
    file_titles: bool,
    /// By style key.
    texts: BTreeMap<String, TextMemo>,
    /// A single file's (a book's are in its `.dostoevsky`).
    title: Option<String>,
    author: Option<String>,
}

fn memory_path(key: &Path) -> Option<PathBuf> {
    crate::files::support_dir().map(|d| d.join("Export").join(format!("{}.json", crate::files::path_key(key))))
}

fn last_author_path() -> Option<PathBuf> {
    crate::files::support_dir().map(|d| d.join("Export").join("author.txt"))
}

fn load_memory(key: Option<&Path>) -> Memory {
    key.and_then(memory_path).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// The sheet remembers on Save.
fn remembered(key: Option<&Path>) -> bool {
    key.and_then(memory_path).is_some_and(|p| p.exists())
}

/// Read when the tooltip shows, not on every frame.
pub fn export_tip(in_book: bool, key: Option<&Path>) -> &'static str {
    if !in_book {
        tr!("Export… · this page")
    } else if !remembered(key) || load_memory(key).whole_book {
        tr!("Export… · whole book")
    } else {
        tr!("Export… · this chapter")
    }
}

fn save_memory(key: Option<&Path>, m: &Memory) {
    let Some(p) = key.and_then(memory_path) else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(s) = serde_json::to_string_pretty(m) {
        let _ = std::fs::write(p, s);
    }
}

fn user_name() -> String {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        objc2_foundation::NSFullUserName().to_string()
    }
    #[cfg(any(not(target_os = "macos"), test))]
    {
        String::new()
    }
}

fn region_paper() -> Paper {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        #[allow(deprecated)]
        let code = objc2_foundation::NSLocale::currentLocale().countryCode().map(|c| c.to_string()).unwrap_or_default();
        if ["US", "CA", "MX", "CL", "CO", "VE", "PH", "PR"].contains(&code.as_str()) {
            return Paper::Letter;
        }
    }
    Paper::A4
}

#[derive(Default)]
pub struct Preview {
    pub pdf: Option<Arc<crate::pdf::Pdf>>,
    pub page: usize,
    pub image: Option<Arc<RenderImage>>,
    /// In pixels.
    pub image_size: (u32, u32),
    /// Multi-page thumbnail cache keyed by `(page_index, width_px)`.
    pub thumbs: HashMap<(usize, u32), Arc<RenderImage>>,
    pub text: Option<String>,
    pub busy: bool,
    pub version: u64,
}

pub struct ExportForm {
    pub tab: ExportTab,
    pub whole_book: bool,
    pub format: Format,
    pub style: Style,
    pub text: Text,
    pub text_open: bool,
    pub font_open: bool,
    pub paper: Paper,
    pub title_page: bool,
    pub page_numbers: bool,
    pub opening_kind: OpeningKind,
    pub opening_words: u8,
    pub comments: bool,
    pub my_comments: bool,
    pub contents: bool,
    pub file_titles: bool,
    pub cover: Option<(PathBuf, Vec<u8>, String)>,
    pub title: Entity<TextView>,
    pub subtitle: Entity<TextView>,
    pub author: Entity<TextView>,
    pub byline: Entity<TextView>,
    pub toc_title: Entity<TextView>,
    pub dedication: Entity<TextView>,
    pub epigraph: Entity<TextView>,
    pub epigraph_author: Entity<TextView>,
    pub page_book: Book,
    pub whole: Option<Book>,
    pub preview: Preview,
    pub view_mode: ViewMode,
    pub zoom: u32,
    pub focus_mode: bool,
    pub expanded: Option<FrontPage>,
    pub setup: PageSetup,
    pub pages_storage: Option<PathBuf>,
    pub pages_dirty: bool,
    pub front: export::FrontMatter,
    memory: Memory,
    _subs: Vec<Subscription>,
}

impl ExportForm {
    pub fn book(&self) -> &Book {
        match (&self.whole, self.whole_book) {
            (Some(b), true) => b,
            _ => &self.page_book,
        }
    }

    pub fn chapter_titles(&self) -> ChapterTitles {
        if self.file_titles && self.whole_book {
            ChapterTitles::FileNames
        } else {
            ChapterTitles::Headings
        }
    }

    fn thumb_px(&self) -> u32 {
        match self.view_mode {
            ViewMode::Grid => GRID_THUMB_PX,
            ViewMode::Spread => SPREAD_THUMB_PX,
            ViewMode::Single => SINGLE_THUMB_PX,
        }
    }

    pub fn save_pages_if_dirty(&mut self) {
        if !self.pages_dirty {
            return;
        }
        if let Some(path) = &self.pages_storage {
            if self.setup.save(path).is_ok() {
                self.pages_dirty = false;
            }
        } else {
            self.pages_dirty = false;
        }
    }

    pub fn chapter_opening(&self) -> ChapterOpening {
        self.opening_kind.to_opening(self.opening_words)
    }

    fn sync_setup_from_form(&mut self) {
        self.setup.style = self.style.key().into();
        self.setup.paper = self.paper.key().into();
        self.setup.whole_book = self.whole_book;
        self.setup.page_numbers = self.page_numbers;
        self.setup.opening_words = ChapterOpening::clamp_words(self.opening_words);
        self.setup.set_chapter_opening(self.chapter_opening());
        self.setup.file_titles = self.file_titles;
        self.setup.title_page = self.title_page;
        self.front = self.setup.to_front_matter();
    }
}

pub(crate) fn default_text(style: Style, paper: Paper, p: &Prefs) -> Text {
    match style {
        Style::Manuscript => Text::manuscript(),
        Style::Book => Text::book(paper),
        Style::Page => {
            let hand = p.hand_headings.then(|| p.hand_font.family());
            let mut t = Text::page(&p.font_family, p.font_size, p.line_spacing, p.alignment == Alignment::Justified, p.hyphenation, hand);
            if p.paragraphs == crate::prefs::ParagraphLook::Indented {
                t.paragraphs = Paragraphs::Indented;
            }
            t
        }
    }
}

fn title_from_name(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let t = export::title_from_stem(&stem);
    if t.is_empty() {
        stem
    } else {
        t
    }
}

fn first_heading(md: &str) -> Option<String> {
    let line = md.lines().find(|l| !l.trim().is_empty())?;
    let t = line.trim_start().strip_prefix('#')?.trim_start_matches('#').trim();
    (!t.is_empty()).then(|| t.to_string())
}

type Final = (String, Vec<doc_model::AltNote>, Vec<(std::ops::Range<usize>, doc_model::CommentInfo)>);

fn final_of(doc: &doc_model::Document) -> Final {
    let (md, notes) = doc_format::clean_with_notes(doc);
    (md, notes, doc.clean_comments())
}

fn chapter_of((md, notes, comments): Final, file_title: String, part: Option<String>) -> Chapter {
    // Notes are chars into the final text, as export wants them.
    let mut notes: Vec<export::Note> = notes.into_iter().map(|n| export::Note { range: n.range, others: n.others, comment: None }).collect();
    notes.extend(comments.into_iter().map(|(range, c)| export::Note { range, others: Vec::new(), comment: Some((c.text, c.author)) }));
    Chapter { part, file_title, markdown: md, notes }
}

fn language_of(book: &Book) -> Option<String> {
    let mut sample = String::new();
    for c in &book.chapters {
        sample.push_str(&c.markdown);
        if sample.len() > 40_000 {
            break;
        }
    }
    prose::detect(&sample).map(|l| l.code().to_string())
}

fn group_thousands(n: usize) -> String {
    crate::sheets::group_thousands(n)
}

/// Pair of page indices shown in Spread view: cover (page 0) sits on the right, subsequent pages pair (1,2), (3,4), …
fn spread_pair(selected: usize, total: usize) -> (Option<usize>, Option<usize>) {
    if total == 0 {
        return (None, None);
    }
    let idx = selected.min(total - 1);
    if idx == 0 {
        (None, Some(0))
    } else if idx % 2 == 1 {
        let right = (idx + 1 < total).then_some(idx + 1);
        (Some(idx), right)
    } else {
        (Some(idx - 1), Some(idx))
    }
}

impl Workspace {
    fn export_key(&self, cx: &App) -> Option<PathBuf> {
        self.project_root().map(Path::to_path_buf).or_else(|| self.model.read(cx).path.clone())
    }

    fn in_book(&self) -> bool {
        self.project_kind() == Some(Kind::Book)
    }

    #[cfg(test)]
    pub(crate) fn export_page_book_for_test(&self, cx: &App) -> Book {
        self.export_page_book(cx)
    }

    pub(crate) fn export_page_book(&self, cx: &App) -> Book {
        let m = self.model.read(cx);
        let file_title = m.path.as_deref().map(title_from_name).unwrap_or_default();
        let mut b = Book { chapters: vec![chapter_of(final_of(&m.doc), file_title, None)], ..Default::default() };
        b.language = language_of(&b);
        b
    }

    /// Unsaved words included; no notes, no drawer.
    pub(crate) fn export_whole_book(&self, cx: &App) -> Option<Book> {
        let p = self.project.as_ref().filter(|p| p.tree.kind == Kind::Book)?;
        let page = self.model.read(cx);
        let mut chapters = Vec::new();
        for g in &p.tree.main {
            let mut part = g.title.clone();
            for e in &g.entries {
                let text = if page.path.as_deref() == Some(e.path.as_path()) {
                    final_of(&page.doc)
                } else if let Some(q) = p.parked.get(&e.path) {
                    final_of(&q.model.doc)
                } else {
                    std::fs::read_to_string(&e.path).map(|t| final_of(&format::load(&t).doc)).unwrap_or_default()
                };
                let label = e.label.trim();
                let file_title = {
                    let mut c = label.chars();
                    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
                };
                chapters.push(chapter_of(text, file_title, part.take()));
            }
        }
        let mut b = Book { chapters, ..Default::default() };
        b.language = language_of(&b);
        Some(b)
    }

    pub fn copy_final_markdown(&mut self, _: &CopyFinalMarkdown, _: &mut Window, cx: &mut Context<Self>) {
        let book = self.export_page_book(cx);
        let md = export::text::markdown(&book, ChapterTitles::Headings);
        let html = export::html::fragment(&book, ChapterTitles::Headings);
        let words = english::word_count(&md);
        crate::clipboard::write_rich(&md, &html, cx);
        self.flash_status(trn!("Copied the final text · {n} word", "Copied the final text · {n} words", words, n = group_thousands(words)), cx);
    }

    pub fn export(&mut self, _: &Export, window: &mut Window, cx: &mut Context<Self>) {
        self.open_export(false, window, cx);
    }

    /// `(in_book, key)` for [`export_tip`].
    pub(crate) fn export_tip_source(&self, cx: &App) -> (bool, Option<PathBuf>) {
        (self.in_book(), self.export_key(cx))
    }

    pub(crate) fn flush_export_pages(&mut self) {
        if let Some(Sheet::Export(f)) = &mut self.sheet {
            f.save_pages_if_dirty();
        }
    }

    /// From the panel, a never-exported book starts on the whole book; else on the last choice.
    pub(crate) fn open_export(&mut self, from_panel: bool, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.sheet, Some(Sheet::Export(_))) {
            self.close_sheet(window, cx);
            return;
        }
        let key = self.export_key(cx);
        let first = !remembered(key.as_deref());
        let memory = load_memory(key.as_deref());
        let p = self.page_prefs(cx).into_owned();
        let page_book = self.export_page_book(cx);
        let whole = self.export_whole_book(cx);
        let doc_path = self.model.read(cx).path.clone();
        let pages_storage = pages::storage_path(self.project_root(), doc_path.as_deref());
        let has_pages_file = pages_storage.as_deref().is_some_and(Path::exists);
        let mut setup = pages_storage.as_deref().filter(|p| p.exists()).map(PageSetup::load).unwrap_or_default();

        let format = memory.format.as_deref().and_then(Format::from_key).unwrap_or(Format::Pdf);
        let style = memory
            .style
            .as_deref()
            .and_then(Style::from_key)
            .filter(|s| format.styles().contains(s))
            .or_else(|| (first && has_pages_file).then(|| setup.style_enum()).filter(|s| format.styles().contains(s)))
            .unwrap_or(format.default_style());
        let paper = memory
            .paper
            .as_deref()
            .and_then(Paper::from_key)
            .or_else(|| (first && has_pages_file).then(|| setup.paper_enum()))
            .unwrap_or_else(region_paper);
        let text = memory.texts.get(style.key()).map(|m| m.apply(default_text(style, paper, &p))).unwrap_or_else(|| default_text(style, paper, &p));
        let settings = self.project_root().and_then(crate::project::read_settings);
        let title = settings
            .as_ref()
            .and_then(|s| s.title.clone())
            .or_else(|| memory.title.clone())
            .or_else(|| (!setup.title.trim().is_empty()).then(|| setup.title.clone()))
            .or_else(|| self.in_book().then(|| self.project_root().map(title_from_name)).flatten())
            .or_else(|| first_heading(&page_book.chapters[0].markdown))
            .or_else(|| doc_path.as_deref().map(title_from_name))
            .unwrap_or_default();
        let author = settings
            .as_ref()
            .and_then(|s| s.author.clone())
            .or_else(|| memory.author.clone())
            .or_else(|| (!setup.author.trim().is_empty()).then(|| setup.author.clone()))
            .or_else(|| last_author_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
            .unwrap_or_else(user_name);

        let whole_book = whole.is_some()
            && if !first {
                memory.whole_book
            } else if has_pages_file {
                setup.whole_book
            } else {
                from_panel
            };
        let title_page = memory.title_page.unwrap_or(if has_pages_file { setup.title_page } else { style == Style::Manuscript });
        let page_numbers = memory.page_numbers.unwrap_or(if has_pages_file { setup.page_numbers } else { true });
        let opening_words = ChapterOpening::clamp_words(
            memory.opening_words.unwrap_or(if has_pages_file { setup.opening_words } else { ChapterOpening::DEFAULT_WORDS }),
        );
        let chapter_opening = if let Some(kind) = &memory.opening_style {
            ChapterOpening::from_parts(kind, opening_words)
        } else if let Some(on) = memory.small_caps_opening {
            if on { ChapterOpening::Words(opening_words) } else { ChapterOpening::Off }
        } else if has_pages_file {
            setup.chapter_opening()
        } else {
            ChapterOpening::Words(opening_words)
        };
        let opening_kind = OpeningKind::from_opening(chapter_opening);
        let file_titles = if !first { memory.file_titles } else if has_pages_file { setup.file_titles } else { false };

        setup.style = style.key().into();
        setup.paper = paper.key().into();
        setup.whole_book = whole_book;
        setup.title_page = title_page;
        setup.page_numbers = page_numbers;
        setup.opening_words = opening_words;
        setup.set_chapter_opening(chapter_opening);
        setup.file_titles = file_titles;
        setup.title = title.clone();
        setup.author = author.clone();

        let model = self.model.clone();
        let field = |text: String, placeholder: &'static str, multiline: bool, cx: &mut Context<Self>| {
            let model = model.clone();
            cx.new(move |cx| {
                let mut f = TextView::new(Mode::Field, model, cx);
                f.multiline = multiline;
                f.placeholder = placeholder.into();
                f.set_field_text(&text, cx);
                f
            })
        };
        let title_f = field(title, tr!("title"), false, cx);
        let subtitle_f = field(setup.subtitle.clone(), tr!("Subtitle (optional)"), false, cx);
        let author_f = field(author, tr!("author"), false, cx);
        let byline_f = field(setup.byline.clone(), tr!("Credit or byline (optional)"), false, cx);
        let toc_title_f = field(setup.toc_title.clone(), tr!("Contents"), false, cx);
        let dedication_f = field(setup.dedication.clone(), tr!("For someone special…"), true, cx);
        let epigraph_f = field(setup.epigraph.clone(), tr!("A quote that opens the book…"), true, cx);
        let epigraph_author_f = field(setup.epigraph_author.clone(), tr!("Attribution (optional)"), false, cx);

        let mut subs = Vec::new();
        for (f, is_multiline) in [
            (&title_f, false),
            (&subtitle_f, false),
            (&author_f, false),
            (&byline_f, false),
            (&toc_title_f, false),
            (&dedication_f, true),
            (&epigraph_f, true),
            (&epigraph_author_f, false),
        ] {
            subs.push(cx.subscribe_in(f, window, move |this, _, e: &ViewEvent, window, cx| match e {
                ViewEvent::Confirm if !is_multiline => this.export_save(window, cx),
                ViewEvent::Cancel => this.close_sheet(window, cx),
                ViewEvent::Edited => {
                    this.sync_export_fields(cx);
                    this.export_refresh(cx);
                }
                _ => {}
            }));
        }

        let front = setup.to_front_matter();
        let view_mode = if whole_book { ViewMode::Grid } else { ViewMode::Single };
        let zoom = if view_mode == ViewMode::Grid { 65 } else { 100 };

        let form = ExportForm {
            tab: ExportTab::General,
            whole_book,
            format,
            style,
            text,
            text_open: false,
            font_open: false,
            paper,
            title_page,
            page_numbers,
            opening_kind,
            opening_words,
            comments: memory.comments,
            my_comments: memory.my_comments,
            contents: memory.contents.unwrap_or(true),
            file_titles,
            cover: None,
            title: title_f,
            subtitle: subtitle_f,
            author: author_f,
            byline: byline_f,
            toc_title: toc_title_f,
            dedication: dedication_f,
            epigraph: epigraph_f,
            epigraph_author: epigraph_author_f,
            page_book,
            whole,
            preview: Preview::default(),
            view_mode,
            zoom,
            focus_mode: false,
            expanded: Some(FrontPage::TitlePage),
            setup,
            pages_storage,
            pages_dirty: false,
            front,
            memory,
            _subs: subs,
        };
        self.open_sheet(Sheet::Export(Box::new(form)), window, cx);
        self.export_refresh(cx);
    }

    fn sync_export_fields(&mut self, cx: &App) {
        let Some(Sheet::Export(f)) = &self.sheet else { return };
        let title = f.title.read(cx).field_text().to_string();
        let subtitle = f.subtitle.read(cx).field_text().to_string();
        let author = f.author.read(cx).field_text().to_string();
        let byline = f.byline.read(cx).field_text().to_string();
        let toc_title = f.toc_title.read(cx).field_text().to_string();
        let dedication = f.dedication.read(cx).field_text().to_string();
        let epigraph = f.epigraph.read(cx).field_text().to_string();
        let epigraph_author = f.epigraph_author.read(cx).field_text().to_string();
        if let Some(Sheet::Export(f)) = &mut self.sheet {
            f.setup.title = title;
            f.setup.subtitle = subtitle;
            f.setup.author = author;
            f.setup.byline = byline;
            f.setup.toc_title = toc_title;
            f.setup.dedication = dedication;
            f.setup.epigraph = epigraph;
            f.setup.epigraph_author = epigraph_author;
            f.front = f.setup.to_front_matter();
            f.pages_dirty = true;
        }
    }

    pub fn print(&mut self, _: &Print, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Sheet::Export(f)) = &self.sheet {
            if let Some(pdf) = f.preview.pdf.clone().filter(|_| f.format == Format::Pdf && !f.preview.busy) {
                let title = f.title.read(cx).field_text().to_string();
                self.print_pdf(pdf.bytes.clone(), title, window, cx);
                return;
            }
        }
        let key = self.export_key(cx);
        let memory = load_memory(key.as_deref());
        let p = self.page_prefs(cx).into_owned();
        let style = memory.style.as_deref().and_then(Style::from_key).unwrap_or(Style::Page);
        let paper = memory.paper.as_deref().and_then(Paper::from_key).unwrap_or_else(region_paper);
        let text = memory.texts.get(style.key()).map(|m| m.apply(default_text(style, paper, &p))).unwrap_or_else(|| default_text(style, paper, &p));
        let mut book = self.export_page_book(cx);
        book.title = memory.title.clone().or_else(|| first_heading(&book.chapters[0].markdown)).unwrap_or_default();
        book.author = memory.author.clone().unwrap_or_default();
        let mut o = Options::new(style, text, paper);
        o.title_page = false;
        o.page_numbers = memory.page_numbers.unwrap_or(true);
        let title = book.title.clone();
        cx.spawn_in(window, async move |this, cx| {
            let pdf = cx.background_spawn(async move { crate::pdf::render(&book, &o) }).await;
            let _ = this.update_in(cx, |this, window, cx| this.print_pdf(pdf.bytes, title, window, cx));
        })
        .detach();
    }

    /// The Mac's print panel on the window.
    #[cfg(target_os = "macos")]
    fn print_pdf(&mut self, pdf: Vec<u8>, title: String, window: &mut Window, _: &mut Context<Self>) {
        crate::pdf::print(&pdf, &title, window);
    }

    /// Off the Mac the system prints the PDF, or its viewer opens it (dsky-fbso.16); the status
    /// line says which, or why nothing could.
    #[cfg(not(target_os = "macos"))]
    fn print_pdf(&mut self, pdf: Vec<u8>, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::pdf::print(pdf, title);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(r) = rx.recv().await else { return };
            let _ = this.update(cx, |this, cx| match r {
                Ok(crate::pdf::Printed::Sent) => this.flash_status(tr!("Sent to the printer"), cx),
                Ok(crate::pdf::Printed::Opened) => this.flash_status(tr!("Opened the PDF: print it from there"), cx),
                Ok(crate::pdf::Printed::Cancelled) => {}
                Err(e) => this.flash_status(tr!("Couldn't print: {error}", error = e), cx),
            });
        })
        .detach();
    }

    fn export_form(&mut self) -> Option<&mut ExportForm> {
        match &mut self.sheet {
            Some(Sheet::Export(f)) => Some(f),
            _ => None,
        }
    }

    pub(crate) fn change_export(&mut self, f: impl FnOnce(&mut ExportForm, &Prefs), cx: &mut Context<Self>) {
        let p = self.page_prefs(cx).into_owned();
        if let Some(form) = self.export_form() {
            f(form, &p);
            form.sync_setup_from_form();
            self.export_refresh(cx);
        }
    }

    pub(crate) fn set_export_format(&mut self, format: Format, cx: &mut Context<Self>) {
        self.change_export(
            |f, p| {
                if f.format == format {
                    return;
                }
                f.format = format;
                let style = if format.styles().contains(&format.default_style()) { format.default_style() } else { f.style };
                set_style(f, style, p);
                f.text_open = false;
                f.preview.page = 0;
                if !format.visual() {
                    f.tab = ExportTab::General;
                    f.focus_mode = false;
                }
            },
            cx,
        );
    }

    pub(crate) fn set_export_style(&mut self, style: Style, cx: &mut Context<Self>) {
        self.change_export(
            |f, p| {
                set_style(f, style, p);
                f.pages_dirty = true;
            },
            cx,
        );
    }

    fn export_options(f: &ExportForm, preview: bool) -> Options {
        let mut o = Options::new(f.style, f.text.clone(), f.paper);
        o.title_page = f.title_page;
        o.page_numbers = f.page_numbers;
        o.chapter_opening = f.chapter_opening();
        o.comments = f.comments && f.format == Format::Word;
        o.my_comments = f.my_comments && f.format == Format::Word;
        o.comment_author = user_name();
        o.contents = f.contents;
        o.chapter_titles = f.chapter_titles();
        o.cover = f.cover.as_ref().map(|(_, b, m)| (b.clone(), m.clone()));
        o.front = f.front.clone();
        if preview && f.format == Format::Epub {
            // An ebook previews as a small page in its own font; the reader picks theirs.
            o.paper = Paper::A5;
            o.page_numbers = false;
            if f.style == Style::Book {
                o.text.font = "Iowan Old Style".into();
                o.text.size = 11.;
            }
        }
        if f.format == Format::Html {
            o.page_numbers = false;
        }
        o
    }

    fn export_book_now(&self, cx: &App) -> Option<Book> {
        let Some(Sheet::Export(f)) = &self.sheet else { return None };
        let mut b = f.book().clone();
        b.title = f.title.read(cx).field_text().trim().to_string();
        b.author = f.author.read(cx).field_text().trim().to_string();
        Some(b)
    }

    pub(crate) fn export_refresh(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.export_book_now(cx) else { return };
        let Some(Sheet::Export(f)) = &mut self.sheet else { return };
        f.preview.version += 1;
        let version = f.preview.version;
        match f.format {
            Format::Markdown | Format::Text => {
                let t = if f.format == Format::Markdown { export::text::markdown(&book, f.chapter_titles()) } else { export::text::plain(&book, f.chapter_titles()) };
                f.preview.text = Some(t.lines().take(400).collect::<Vec<_>>().join("\n"));
                f.preview.busy = false;
                cx.notify();
                return;
            }
            _ => f.preview.text = None,
        }
        let o = Self::export_options(f, true);
        let page = f.preview.page;
        let thumb_px = f.thumb_px();
        let mode = f.view_mode;
        f.preview.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            let current = this.update(cx, |this, _| this.export_form().is_some_and(|f| f.preview.version == version)).unwrap_or(false);
            if !current {
                return;
            }
            let (pdf, active_bmp) = cx
                .background_spawn(async move {
                    let pdf = Arc::new(crate::pdf::render(&book, &o));
                    let active = page.min(pdf.pages.saturating_sub(1));
                    let bmp = crate::pdf::rasterize(&pdf, active, thumb_px);
                    (pdf, bmp)
                })
                .await;
            let total = pdf.pages;
            let active_page = page.min(total.saturating_sub(1));
            let ok = this
                .update(cx, |this, cx| {
                    let Some(f) = this.export_form().filter(|f| f.preview.version == version) else {
                        return false;
                    };
                    f.preview.page = active_page;
                    f.preview.pdf = Some(pdf.clone());
                    f.preview.thumbs.clear();
                    if let Some(bmp) = active_bmp {
                        let size = (bmp.width, bmp.height);
                        let img = render_image(bmp);
                        f.preview.image_size = size;
                        f.preview.image = Some(img.clone());
                        f.preview.thumbs.insert((active_page, thumb_px), img);
                    } else {
                        f.preview.image_size = (0, 0);
                        f.preview.image = None;
                    }
                    f.preview.busy = false;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !ok || total <= 1 {
                return;
            }
            // Rasterize remaining visible pages in small background batches for Grid and Spread.
            let indices: Vec<usize> = match mode {
                ViewMode::Grid => (0..total).filter(|&i| i != active_page).collect(),
                ViewMode::Spread => {
                    let (l, r) = spread_pair(active_page, total);
                    l.into_iter().chain(r).filter(|&i| i != active_page).collect()
                }
                ViewMode::Single => Vec::new(),
            };
            let batch_size = if thumb_px <= GRID_THUMB_PX { 6 } else { 2 };
            for chunk in indices.chunks(batch_size) {
                let batch = chunk.to_vec();
                let pdf_clone = pdf.clone();
                let rendered: Vec<(usize, crate::pdf::Bitmap)> = cx
                    .background_spawn(async move {
                        batch.into_iter().filter_map(|i| crate::pdf::rasterize(&pdf_clone, i, thumb_px).map(|b| (i, b))).collect()
                    })
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        let Some(f) = this.export_form() else { return false };
                        if f.preview.version != version || f.thumb_px() != thumb_px {
                            return false;
                        }
                        for (i, bmp) in rendered {
                            f.preview.thumbs.insert((i, thumb_px), render_image(bmp));
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn export_ensure_thumbs(&mut self, indices: Vec<usize>, cx: &mut Context<Self>) {
        let Some(Sheet::Export(f)) = &self.sheet else { return };
        let Some(pdf) = f.preview.pdf.clone() else { return };
        let px_w = f.thumb_px();
        let version = f.preview.version;
        let missing: Vec<usize> = indices.into_iter().filter(|&i| i < pdf.pages && !f.preview.thumbs.contains_key(&(i, px_w))).collect();
        if missing.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let batch_size = if px_w <= GRID_THUMB_PX { 6 } else { 2 };
            for chunk in missing.chunks(batch_size) {
                let batch = chunk.to_vec();
                let pdf_clone = pdf.clone();
                let rendered: Vec<(usize, crate::pdf::Bitmap)> = cx
                    .background_spawn(async move {
                        batch.into_iter().filter_map(|i| crate::pdf::rasterize(&pdf_clone, i, px_w).map(|b| (i, b))).collect()
                    })
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        let Some(f) = this.export_form() else { return false };
                        if f.preview.version != version || f.thumb_px() != px_w {
                            return false;
                        }
                        for (i, bmp) in rendered {
                            let size = (bmp.width, bmp.height);
                            let img = render_image(bmp);
                            if i == f.preview.page {
                                f.preview.image_size = size;
                                f.preview.image = Some(img.clone());
                            }
                            f.preview.thumbs.insert((i, px_w), img);
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn export_set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        let to_raster = {
            let Some(f) = self.export_form() else { return };
            if f.view_mode == mode {
                return;
            }
            f.view_mode = mode;
            f.zoom = if mode == ViewMode::Grid { 65 } else { 100 };
            let total = f.preview.pdf.as_ref().map_or(0, |p| p.pages);
            match mode {
                ViewMode::Grid => (0..total).collect(),
                ViewMode::Spread => {
                    let (l, r) = spread_pair(f.preview.page, total);
                    l.into_iter().chain(r).collect()
                }
                ViewMode::Single => vec![f.preview.page],
            }
        };
        self.export_ensure_thumbs(to_raster, cx);
        cx.notify();
    }

    pub(crate) fn export_select_page(&mut self, index: usize, open_single: bool, cx: &mut Context<Self>) {
        let to_raster = {
            let Some(f) = self.export_form() else { return };
            let total = f.preview.pdf.as_ref().map_or(0, |p| p.pages);
            if total == 0 {
                return;
            }
            f.preview.page = index.min(total - 1);
            if open_single {
                f.view_mode = ViewMode::Single;
                f.zoom = 100;
            }
            let px_w = f.thumb_px();
            if let Some(img) = f.preview.thumbs.get(&(f.preview.page, px_w)).cloned() {
                f.preview.image = Some(img);
            }
            match f.view_mode {
                ViewMode::Grid => Vec::new(),
                ViewMode::Spread => {
                    let (l, r) = spread_pair(f.preview.page, total);
                    l.into_iter().chain(r).collect()
                }
                ViewMode::Single => vec![f.preview.page],
            }
        };
        if !to_raster.is_empty() {
            self.export_ensure_thumbs(to_raster, cx);
        }
        cx.notify();
    }

    pub(crate) fn export_step_zoom(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(f) = self.export_form() {
            let cur = ZOOM_STEPS.iter().position(|&z| z >= f.zoom).unwrap_or(ZOOM_STEPS.len() - 1);
            let next = (cur as isize + delta).clamp(0, (ZOOM_STEPS.len() - 1) as isize) as usize;
            f.zoom = ZOOM_STEPS[next];
        }
        cx.notify();
    }

    /// `page` from 0.
    pub(crate) fn export_turn(&mut self, page: usize, cx: &mut Context<Self>) {
        self.export_select_page(page, false, cx);
    }

    fn export_remember(&mut self, cx: &mut Context<Self>) {
        self.sync_export_fields(cx);
        let key = self.export_key(cx);
        let root = self.project_root().map(Path::to_path_buf);
        let settings = self.project.as_ref().map(|p| p.tree.settings());
        let p = self.page_prefs(cx).into_owned();
        let Some(Sheet::Export(f)) = &mut self.sheet else { return };
        f.sync_setup_from_form();
        f.save_pages_if_dirty();
        let title = f.title.read(cx).field_text().trim().to_string();
        let author = f.author.read(cx).field_text().trim().to_string();
        let m = &mut f.memory;
        m.format = Some(f.format.key().into());
        if !f.format.styles().is_empty() {
            m.style = Some(f.style.key().into());
        }
        m.paper = Some(f.paper.key().into());
        m.whole_book = f.whole_book;
        m.title_page = Some(f.title_page);
        m.page_numbers = Some(f.page_numbers);
        let opening = f.opening_kind.to_opening(f.opening_words);
        m.small_caps_opening = Some(opening.is_on());
        m.opening_style = Some(opening.kind_key().into());
        m.opening_words = Some(ChapterOpening::clamp_words(f.opening_words));
        m.comments = f.comments;
        m.my_comments = f.my_comments;
        m.contents = Some(f.contents);
        m.file_titles = f.file_titles;
        if !f.style.locked() && !f.format.styles().is_empty() {
            if f.text == default_text(f.style, f.paper, &p) {
                m.texts.remove(f.style.key());
            } else {
                m.texts.insert(f.style.key().into(), TextMemo::of(&f.text));
            }
        }
        // A book's title and author belong to the book; a file's are remembered here.
        match (&root, settings) {
            (Some(root), Some(s)) if s.kind == Kind::Book && crate::project::keeps_settings_file(root, &s) => {
                let old = crate::project::read_settings(root);
                if old.as_ref().and_then(|o| o.title.clone()).unwrap_or_default() != title || old.as_ref().and_then(|o| o.author.clone()).unwrap_or_default() != author {
                    let _ = crate::project::write_settings(root, &crate::project::Settings { kind: s.kind, notes: s.notes, title: Some(title.clone()), author: Some(author.clone()), date: None, look: Default::default() });
                }
                m.title = None;
                m.author = None;
            }
            _ => {
                m.title = Some(title).filter(|t| !t.is_empty());
                m.author = Some(author.clone()).filter(|a| !a.is_empty());
            }
        }
        let memory = m.clone();
        save_memory(key.as_deref(), &memory);
        if !author.is_empty() {
            if let Some(p) = last_author_path() {
                if let Some(d) = p.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let _ = std::fs::write(p, &author);
            }
        }
    }

    fn export_target(&self, cx: &App) -> (PathBuf, String) {
        let Some(Sheet::Export(f)) = &self.sheet else { return (PathBuf::from("."), String::new()) };
        let ext = f.format.extension();
        if let (true, Some(root)) = (f.whole_book, self.project_root()) {
            let dir = root.parent().unwrap_or(root).to_path_buf();
            return (dir, format!("{}.{ext}", crate::project::folder_name(root)));
        }
        let m = self.model.read(cx);
        let dir = m.path.as_ref().and_then(|p| p.parent().map(PathBuf::from)).or_else(|| crate::platform::home().map(|h| h.join("Documents"))).unwrap_or_else(|| PathBuf::from("."));
        let stem = m.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| tr!("Untitled").to_string());
        // Markdown next to its own .md mustn't propose the same name.
        let name = if f.format == Format::Markdown { format!("{stem} ({}).md", tr!("final")) } else { format!("{stem}.{ext}") };
        (dir, name)
    }

    fn export_bytes(&self, cx: &App) -> Option<impl std::future::Future<Output = Vec<u8>> + 'static> {
        let book = self.export_book_now(cx)?;
        let Some(Sheet::Export(f)) = &self.sheet else { return None };
        let o = Self::export_options(f, false);
        let format = f.format;
        let titles = f.chapter_titles();
        let ready = f.preview.pdf.clone().filter(|_| format == Format::Pdf && !f.preview.busy);
        let task = cx.background_spawn(async move {
            match format {
                Format::Pdf => ready.map(|p| p.bytes.clone()).unwrap_or_else(|| crate::pdf::render(&book, &o).bytes),
                Format::Word => export::docx::write(&book, &o),
                Format::Epub => export::epub::write(&book, &o),
                Format::Html => export::html::page(&book, &o).into_bytes(),
                Format::Markdown => export::text::markdown(&book, titles).into_bytes(),
                Format::Text => export::text::plain(&book, titles).into_bytes(),
            }
        });
        Some(task)
    }

    pub(crate) fn export_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.sheet, Some(Sheet::Export(_))) {
            return;
        }
        self.export_remember(cx);
        let (dir, name) = self.export_target(cx);
        let Some(bytes) = self.export_bytes(cx) else { return };
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let bytes = bytes.await;
            let r = crate::files::write_atomic(&path, &bytes);
            let _ = this.update_in(cx, |this, window, cx| match r {
                Ok(()) => {
                    if matches!(this.sheet, Some(Sheet::Export(_))) {
                        this.close_sheet(window, cx);
                    }
                    let shown = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    this.flash_status_reveal(tr!("Exported {name}", name = shown), path, cx);
                }
                Err(e) => this.flash_status(tr!("Couldn't export: {error}", error = e), cx),
            });
        })
        .detach();
    }

    /// A web page's HTML source goes as text, for a blog's HTML field.
    pub(crate) fn export_copy(&mut self, cx: &mut Context<Self>) {
        let Some(book) = self.export_book_now(cx) else { return };
        let Some(Sheet::Export(f)) = &self.sheet else { return };
        let o = Self::export_options(f, false);
        let text = match f.format {
            Format::Markdown => export::text::markdown(&book, f.chapter_titles()),
            Format::Text => export::text::plain(&book, f.chapter_titles()),
            Format::Html => export::html::page(&book, &o),
            _ => return,
        };
        self.export_remember(cx);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.flash_status(tr!("Copied"), cx);
    }

    pub(crate) fn export_choose_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(tr!("Choose").into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let mime = match ext.as_str() {
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                _ => {
                    let _ = this.update(cx, |this, cx| this.flash_status(tr!("A cover is a .jpg or .png"), cx));
                    return;
                }
            };
            let Ok(bytes) = std::fs::read(&path) else { return };
            let _ = this.update(cx, |this, cx| this.change_export(|f, _| f.cover = Some((path, bytes, mime.into())), cx));
        })
        .detach();
    }

    pub(crate) fn render_export(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let Some(Sheet::Export(f)) = &self.sheet else { return (div().into_any_element(), div().into_any_element()) };
        let ws = cx.entity().downgrade();
        let in_book = self.in_book();
        let focus_mode = f.focus_mode && f.format.visual();
        let can_focus = f.format.visual();
        let can_copy = matches!(f.format, Format::Markdown | Format::Text | Format::Html);
        let can_print = f.format == Format::Pdf;
        let active_tab = if f.format.visual() { f.tab } else { ExportTab::General };
        let hint = if self.project_root().is_some() { tr!("remembered for this book") } else { tr!("remembered for this file") };

        let title = div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().font_family(theme::hand()).text_size(theme::hand_px(25.)).text_color(c(theme::accent())).child(tr!("Export")))
            .child(div().text_size(px(11.)).text_color(c(theme::faint())).child(hint))
            .child(div().flex_1())
            .when(can_focus, |d| {
                d.child(
                    div()
                        .id("pages-toggle-focus")
                        .role(Role::Button)
                        .aria_label(tr!("Focus"))
                        .aria_toggled(crate::workspace::toggled(focus_mode))
                        .cursor_pointer()
                        .px(px(10.))
                        .py(px(5.))
                        .rounded_md()
                        .border_1()
                        .border_color(if focus_mode { ca(theme::accent(), 0.6) } else { c(theme::line()) })
                        .bg(if focus_mode { ca(theme::accent(), 0.16) } else { c(theme::bg()) })
                        .text_size(px(11.5))
                        .text_color(if focus_mode { c(theme::accent()) } else { c(theme::text_2()) })
                        .hover(|d| d.border_color(c(theme::muted())).text_color(c(theme::text())))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(f) = this.export_form() {
                                f.focus_mode = !f.focus_mode;
                            }
                            cx.notify();
                        }))
                        .child(if focus_mode { tr!("Show page setup") } else { tr!("Focus") })
                        .test_support(),
                )
            })
            .when(focus_mode && can_print, |d| {
                d.child(button("export-focus-print", tr!("Print…"), false).on_click(cx.listener(|this, _, w, cx| this.print(&Print, w, cx))).test_support())
            })
            .when(focus_mode, |d| {
                d.child(button("export-focus-save", tr!("Save…"), true).on_click(cx.listener(|this, _, w, cx| this.export_save(w, cx))).test_support())
            })
            .child(
                div()
                    .id("export-close")
                    .role(Role::Button)
                    .aria_label(tr!("Close"))
                    .size(px(28.))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(16.))
                    .text_color(c(theme::muted()))
                    .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                    .on_click(cx.listener(|this, _, w, cx| this.close_sheet(w, cx)))
                    .child("×")
                    .test_support(),
            )
            .into_any_element();

        let controls = (!focus_mode).then(|| {
            let tab_bar = can_focus.then(|| {
                let tabs = [(ExportTab::General, tr!("Export")), (ExportTab::Pages, tr!("Pages"))];
                div()
                    .flex_none()
                    .pb_2()
                    .child(
                        div()
                            .flex()
                            .rounded_md()
                            .border_1()
                            .border_color(c(theme::line()))
                            .overflow_hidden()
                            .children(tabs.into_iter().enumerate().map(|(i, (t, name))| {
                                let on = active_tab == t;
                                div()
                                    .id(("export-tab", i))
                                    .flex_1()
                                    .role(Role::Tab)
                                    .aria_label(name)
                                    .aria_selected(on)
                                    .cursor_pointer()
                                    .py(px(5.))
                                    .text_center()
                                    .text_size(px(12.))
                                    .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
                                    .when(on, |d| d.bg(ca(theme::accent(), 0.22)).text_color(c(theme::text())))
                                    .when(!on, |d| d.text_color(c(theme::muted())).hover(|d| d.text_color(c(theme::text_2()))))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(f) = this.export_form() {
                                            f.tab = t;
                                            if t == ExportTab::Pages {
                                                f.text_open = false;
                                                f.font_open = false;
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .child(name)
                                    .test_support()
                            })),
                    )
            });

            let scroll_body: AnyElement = match active_tab {
                ExportTab::General => self.render_export_general_tab(in_book, ws.clone(), cx),
                ExportTab::Pages => self.render_export_pages_tab(cx),
            };

            let acts = div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .pt_3()
                .border_t_1()
                .border_color(c(theme::line()))
                .child(
                    div()
                        .id("export-cancel")
                        .text_color(c(theme::muted()))
                        .cursor_pointer()
                        .hover(|d| d.text_color(c(theme::text_2())))
                        .on_click(cx.listener(|this, _, w, cx| this.close_sheet(w, cx)))
                        .child(tr!("Cancel"))
                        .test_support(),
                )
                .child(div().flex_1())
                .when(can_copy, |d| d.child(button("export-copy", tr!("Copy"), false).on_click(cx.listener(|this, _, _, cx| this.export_copy(cx))).test_support()))
                .when(can_print, |d| d.child(button("export-print", tr!("Print…"), false).on_click(cx.listener(|this, _, w, cx| this.print(&Print, w, cx))).test_support()))
                .child(button("export-save", tr!("Save…"), true).on_click(cx.listener(|this, _, w, cx| this.export_save(w, cx))).test_support());

            div()
                .id("export-controls")
                .w(px(340.))
                .flex_none()
                .h_full()
                .flex()
                .flex_col()
                .pr_5()
                .border_r_1()
                .border_color(c(theme::line()))
                .children(tab_bar)
                .child(div().id("export-scroll").flex_1().min_h_0().overflow_y_scroll().pb_3().child(scroll_body))
                .child(acts)
        });

        let preview = self.render_export_preview(window, cx);
        let body = div()
            .id("export")
            .key_context("Export")
            .on_action(cx.listener(|this, _: &Confirm, w, cx| this.export_save(w, cx)))
            .size_full()
            .flex()
            .gap_5()
            .children(controls)
            .child(preview)
            .into_any_element();
        (title, body)
    }

    fn render_export_general_tab(&mut self, in_book: bool, ws: WeakEntity<Workspace>, cx: &mut Context<Self>) -> AnyElement {
        let Some(Sheet::Export(f)) = &self.sheet else { return div().into_any_element() };

        let page_words = english::word_count(&f.page_book.chapters[0].markdown);
        let mut what = vec![(false, if in_book { tr!("This chapter").to_string() } else { tr!("This page").to_string() }, trn!("{n} word", "{n} words", page_words, n = group_thousands(page_words)).to_string(), true)];
        match &f.whole {
            Some(b) => {
                let w = b.words();
                what.push((true, tr!("Whole book").to_string(), format!("{} · {}", group_thousands(w), trn!("{n} ch", "{n} ch", b.chapters.len(), n = b.chapters.len())), true));
            }
            None => what.push((true, tr!("Whole book").to_string(), tr!("not a book").to_string(), false)),
        }
        let what_seg = seg2("export-what", what, f.whole_book, {
            let ws = ws.clone();
            move |v, cx| {
                let _ = ws.update(cx, |this, cx| {
                    this.change_export(
                        |f, _| {
                            f.whole_book = v;
                            f.preview.page = 0;
                            f.pages_dirty = true;
                        },
                        cx,
                    )
                });
            }
        });

        let formats = div().grid().grid_cols(2).gap_1p5().children(Format::ALL.into_iter().map(|fmt| {
            let on = f.format == fmt;
            let ws = ws.clone();
            div()
                .id(("export-format", fmt as usize))
                .role(Role::RadioButton)
                .aria_label(fmt.name())
                .aria_selected(on)
                .px_2p5()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(if on { c(theme::accent()) } else { c(theme::line()) })
                .bg(if on { ca(theme::accent(), 0.12) } else { c(theme::bg()) })
                .cursor_pointer()
                .hover(|d| d.border_color(ca(theme::accent(), 0.6)))
                .on_click(move |_, _, cx| {
                    let _ = ws.update(cx, |this, cx| this.set_export_format(fmt, cx));
                })
                .child(div().text_size(px(12.5)).text_color(if on { c(theme::text()) } else { c(theme::text_2()) }).child(fmt.name()))
                .child(div().text_size(px(10.5)).text_color(c(theme::muted())).child(fmt.hint()))
                .test_support()
        }));

        let styles = f.format.styles();
        let style_seg = (!styles.is_empty()).then(|| {
            let ws = ws.clone();
            seg_wide(
                "export-style",
                styles.iter().map(|s| (*s, style_name(*s).to_string())).collect(),
                f.style,
                move |s, cx| {
                    let _ = ws.update(cx, |this, cx| this.set_export_style(s, cx));
                },
            )
        });

        let rows = if f.text_open { self.export_text_rows(cx) } else { self.export_option_rows(cx) };
        let Some(Sheet::Export(f)) = &self.sheet else { return div().into_any_element() };
        let options_label = if f.text_open {
            let ws = ws.clone();
            div()
                .flex()
                .items_center()
                .child(label(tr!("TEXT")))
                .child(div().flex_1())
                .child(
                    div()
                        .id("export-text-back")
                        .text_size(px(11.5))
                        .text_color(c(theme::accent()))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let _ = ws.update(cx, |this, cx| {
                                if let Some(f) = this.export_form() {
                                    f.text_open = false;
                                    f.font_open = false;
                                }
                                cx.notify();
                            });
                        })
                        .child(tr!("‹ options"))
                        .test_support(),
                )
                .into_any_element()
        } else if rows.is_empty() {
            div().into_any_element()
        } else {
            label(tr!("OPTIONS")).into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label(tr!("WHAT")))
            .child(what_seg)
            .child(label(tr!("FORMAT")))
            .child(formats)
            .children(style_seg.map(|s| div().flex().flex_col().gap_1().child(label(tr!("STYLE"))).child(s)))
            .child(options_label)
            .children(rows)
            .into_any_element()
    }

    fn render_export_pages_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Sheet::Export(f)) = &self.sheet else { return div().into_any_element() };
        let setup = f.setup.clone();
        let expanded = f.expanded;
        let paper = f.paper;
        let style = f.style;
        let opening_kind = f.opening_kind;
        let opening_words = f.opening_words;
        let ws = cx.entity().downgrade();
        let manuscript = style == Style::Manuscript;
        let title_f = f.title.clone();
        let subtitle_f = f.subtitle.clone();
        let author_f = f.author.clone();
        let byline_f = f.byline.clone();
        let toc_title_f = f.toc_title.clone();
        let dedication_f = f.dedication.clone();
        let epigraph_f = f.epigraph.clone();
        let epigraph_author_f = f.epigraph_author.clone();

        let order = setup.order();
        let order_len = order.len();

        div()
            .w_full()
            .pt(px(4.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(12.))
            // Paper & numbering card
            .child(
                div()
                    .flex_none()
                    .p(px(12.))
                    .rounded_xl()
                    .bg(c(theme::bg()))
                    .border_1()
                    .border_color(c(theme::line()))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(micro_label(tr!("FORMAT & PAPER")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(5.))
                            .children(Paper::ALL.into_iter().enumerate().map(|(i, p)| {
                                let on = paper == p;
                                div()
                                    .id(("pages-paper", i))
                                    .role(Role::RadioButton)
                                    .aria_label(p.label())
                                    .aria_selected(on)
                                    .cursor_pointer()
                                    .px(px(9.))
                                    .py(px(4.))
                                    .rounded_md()
                                    .border_1()
                                    .text_size(px(11.))
                                    .when(on, |d| d.bg(ca(theme::accent(), 0.2)).border_color(ca(theme::accent(), 0.55)).text_color(c(theme::text())))
                                    .when(!on, |d| d.bg(c(theme::bg_panel())).border_color(c(theme::line())).text_color(c(theme::muted())).hover(|d| d.text_color(c(theme::text_2()))))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.change_export(
                                            |f, prefs| {
                                                let untouched = f.text == default_text(f.style, f.paper, prefs);
                                                f.paper = p;
                                                if untouched {
                                                    f.text = default_text(f.style, p, prefs);
                                                }
                                                f.pages_dirty = true;
                                            },
                                            cx,
                                        );
                                    }))
                                    .child(p.label())
                                    .test_support()
                            })),
                    )
                    .child(
                        div()
                            .pt(px(6.))
                            .border_t_1()
                            .border_color(ca(theme::line(), 0.8))
                            .flex()
                            .flex_col()
                            .gap(px(7.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_size(px(12.)).text_color(c(theme::text_2())).child(tr!("Page numbers")))
                                    .child(
                                        mini_toggle("pages-numbers-toggle", setup.page_numbers, tr!("Page numbers"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.change_export(
                                                    |f, _| {
                                                        f.page_numbers = !f.page_numbers;
                                                        f.pages_dirty = true;
                                                    },
                                                    cx,
                                                );
                                            }))
                                            .test_support(),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_size(px(12.)).text_color(c(theme::text_2())).child(tr!("File names as titles")))
                                    .child(
                                        mini_toggle("pages-file-titles-toggle", setup.file_titles, tr!("File names as titles"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.change_export(
                                                    |f, _| {
                                                        f.file_titles = !f.file_titles;
                                                        f.pages_dirty = true;
                                                    },
                                                    cx,
                                                );
                                            }))
                                            .test_support(),
                                    ),
                            )
                            .when(style == Style::Book, |d| {
                                d.child(opening_controls(
                                    "pages-opening",
                                    "pages-opening-minus",
                                    "pages-opening-plus",
                                    "pages-opening-count",
                                    opening_kind,
                                    opening_words,
                                    ws.clone(),
                                    false,
                                ))
                            }),
                    ),
            )
            // Page Types & Order header
            .child(
                div()
                    .flex_none()
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(micro_label(tr!("PAGE TYPES & ORDER")))
                    .when(manuscript, |d| d.child(div().text_size(px(10.)).text_color(c(theme::faint())).child(tr!("Book & Page")))),
            )
            // Interactive front-matter page cards
            .children(order.into_iter().enumerate().map(|(i, fp)| {
                let enabled = setup.is_enabled(fp);
                let is_open = expanded == Some(fp);
                let disabled_by_manuscript = manuscript && fp != FrontPage::TitlePage;
                let card_label = pages::front_page_label(fp);

                let editor_body: Option<AnyElement> = is_open.then(|| match fp {
                    FrontPage::TitlePage => div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Title"))).child(page_field_box("pages-f-title", &title_f, 30., cx)))
                        .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Subtitle"))).child(page_field_box("pages-f-subtitle", &subtitle_f, 30., cx)))
                        .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Author"))).child(page_field_box("pages-f-author", &author_f, 30., cx)))
                        .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Credit / Byline"))).child(page_field_box("pages-f-byline", &byline_f, 30., cx)))
                        .into_any_element(),
                    FrontPage::TableOfContents => div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Heading"))).child(page_field_box("pages-f-toc", &toc_title_f, 30., cx)))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .line_height(px(15.))
                                .text_color(c(theme::faint()))
                                .child(tr!("Lists each chapter automatically with dotted leaders and real page numbers.")),
                        )
                        .into_any_element(),
                    FrontPage::Dedication => div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(micro_label(tr!("Dedication text")))
                        .child(page_field_box("pages-f-dedication", &dedication_f, 64., cx))
                        .into_any_element(),
                    FrontPage::Epigraph => div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Quote"))).child(page_field_box("pages-f-epigraph", &epigraph_f, 70., cx)))
                        .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Attribution"))).child(page_field_box("pages-f-epigraph-author", &epigraph_author_f, 30., cx)))
                        .into_any_element(),
                });

                div()
                    .flex_none()
                    .rounded_xl()
                    .bg(c(theme::bg()))
                    .border_1()
                    .border_color(if enabled && !disabled_by_manuscript { ca(theme::accent(), 0.35) } else { c(theme::line()) })
                    .when(disabled_by_manuscript, |d| d.opacity(0.55))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(11.))
                            .py(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id(("pages-card-head", i))
                                    .flex_1()
                                    .min_w_0()
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(f) = this.export_form() {
                                            f.expanded = if f.expanded == Some(fp) { None } else { Some(fp) };
                                        }
                                        cx.notify();
                                    }))
                                    .child(div().size(px(6.)).rounded_full().bg(if enabled && !disabled_by_manuscript { c(theme::accent()) } else { c(theme::line()) }))
                                    .child(div().flex_1().truncate().text_size(px(12.)).text_color(if enabled { c(theme::text()) } else { c(theme::muted()) }).child(card_label))
                                    .child(div().text_size(px(10.)).text_color(c(theme::faint())).child(if is_open { "▾" } else { "▸" }))
                                    .test_support(),
                            )
                            .when(i > 0, |d| {
                                d.child(
                                    div()
                                        .id(("pages-front-up", i))
                                        .role(Role::Button)
                                        .aria_label(tr!("Move up"))
                                        .cursor_pointer()
                                        .size(px(20.))
                                        .rounded_sm()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(10.5))
                                        .text_color(c(theme::muted()))
                                        .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.change_export(
                                                |f, _| {
                                                    if f.setup.move_front(fp, -1) {
                                                        f.pages_dirty = true;
                                                    }
                                                },
                                                cx,
                                            );
                                        }))
                                        .child("↑")
                                        .test_support(),
                                )
                            })
                            .when(i + 1 < order_len, |d| {
                                d.child(
                                    div()
                                        .id(("pages-front-down", i))
                                        .role(Role::Button)
                                        .aria_label(tr!("Move down"))
                                        .cursor_pointer()
                                        .size(px(20.))
                                        .rounded_sm()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(10.5))
                                        .text_color(c(theme::muted()))
                                        .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.change_export(
                                                |f, _| {
                                                    if f.setup.move_front(fp, 1) {
                                                        f.pages_dirty = true;
                                                    }
                                                },
                                                cx,
                                            );
                                        }))
                                        .child("↓")
                                        .test_support(),
                                )
                            })
                            .child(
                                mini_toggle(("pages-front-toggle", i), enabled, card_label)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.change_export(
                                            |f, _| {
                                                let next = !f.setup.is_enabled(fp);
                                                f.setup.set_enabled(fp, next);
                                                if fp == FrontPage::TitlePage {
                                                    f.title_page = next;
                                                }
                                                if next {
                                                    f.expanded = Some(fp);
                                                }
                                                f.pages_dirty = true;
                                            },
                                            cx,
                                        );
                                    }))
                                    .test_support(),
                            ),
                    )
                    .when_some(editor_body, |d, body| d.child(div().px(px(11.)).pb(px(11.)).pt(px(4.)).border_t_1().border_color(ca(theme::line(), 0.7)).child(body)))
            }))
            .into_any_element()
    }

    fn export_option_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(Sheet::Export(f)) = &self.sheet else { return Vec::new() };
        let ws = cx.entity().downgrade();
        let mut rows = Vec::new();
        let fmt = f.format;
        if !fmt.styles().is_empty() {
            rows.push(self.export_text_summary(cx));
        }
        let Some(Sheet::Export(f)) = &self.sheet else { return Vec::new() };
        let toggle_row = |id: &'static str, name: &'static str, on: bool, set: fn(&mut ExportForm, bool)| {
            let ws = ws.clone();
            opt_row(
                name,
                crate::sheets::toggle_with(id, on, move |cx, v| {
                    let _ = ws.update(cx, |this, cx| this.change_export(|f, _| set(f, v), cx));
                })
                .into_any_element(),
            )
        };
        if matches!(fmt, Format::Pdf | Format::Word | Format::Html | Format::Epub) {
            rows.push(toggle_row("export-title-page", tr!("Title page"), f.title_page, |f, v| {
                f.title_page = v;
                f.pages_dirty = true;
            }));
        }
        if (f.title_page && fmt != Format::Markdown && fmt != Format::Text) || fmt == Format::Epub {
            rows.push(opt_row(trc!("book", "Title"), field_box("export-title", f.title.clone())));
            rows.push(opt_row(tr!("Author"), field_box("export-author", f.author.clone())));
        }
        if fmt == Format::Epub {
            let cover = match &f.cover {
                Some((p, _, _)) => {
                    let ws = ws.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().max_w(px(130.)).truncate().text_color(c(theme::text_2())).child(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
                        .child(
                            div()
                                .id("export-cover-clear")
                                .text_color(c(theme::muted()))
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    let _ = ws.update(cx, |this, cx| this.change_export(|f, _| f.cover = None, cx));
                                })
                                .child("×")
                                .test_support(),
                        )
                        .into_any_element()
                }
                None => button("export-cover", tr!("Choose…"), false).on_click(cx.listener(|this, _, w, cx| this.export_choose_cover(w, cx))).test_support().into_any_element(),
            };
            rows.push(opt_row(tr!("Cover"), cover));
            rows.push(toggle_row("export-contents", tr!("Contents"), f.contents, |f, v| f.contents = v));
        }
        if fmt.paged() {
            let ws2 = ws.clone();
            rows.push(opt_row(
                tr!("Paper"),
                seg("export-paper", Paper::ALL.iter().map(|p| (*p, p.label().to_string())).collect(), f.paper, move |p, cx| {
                    let _ = ws2.update(cx, |this, cx| {
                        this.change_export(
                            |f, prefs| {
                                // A Text not changed by hand follows the paper (a book is 11 pt on A5).
                                let untouched = f.text == default_text(f.style, f.paper, prefs);
                                f.paper = p;
                                if untouched {
                                    f.text = default_text(f.style, p, prefs);
                                }
                                f.pages_dirty = true;
                            },
                            cx,
                        )
                    });
                })
                .into_any_element(),
            ));
            rows.push(toggle_row("export-page-numbers", tr!("Page numbers"), f.page_numbers, |f, v| {
                f.page_numbers = v;
                f.pages_dirty = true;
            }));
        }
        if f.style == Style::Book && matches!(fmt, Format::Pdf | Format::Epub | Format::Html) {
            rows.push(opening_controls(
                "export-opening",
                "export-opening-minus",
                "export-opening-plus",
                "export-opening-count",
                f.opening_kind,
                f.opening_words,
                ws.clone(),
                true,
            ));
        }
        if fmt == Format::Word {
            let ws2 = ws.clone();
            rows.push(opt_row(
                tr!("Alternatives"),
                seg("export-alternatives", vec![(false, tr!("Leave out").to_string()), (true, tr!("As comments").to_string())], f.comments, move |v, cx| {
                    let _ = ws2.update(cx, |this, cx| this.change_export(|f, _| f.comments = v, cx));
                })
                .into_any_element(),
            ));
            let ws3 = ws.clone();
            rows.push(opt_row(
                tr!("My comments"),
                seg("export-my-comments", vec![(false, tr!("Leave out").to_string()), (true, tr!("As comments").to_string())], f.my_comments, move |v, cx| {
                    let _ = ws3.update(cx, |this, cx| this.change_export(|f, _| f.my_comments = v, cx));
                })
                .into_any_element(),
            ));
        }
        if f.whole_book {
            let ws2 = ws.clone();
            rows.push(opt_row(
                tr!("Chapter titles"),
                seg("export-chapter-titles", vec![(false, tr!("Headings").to_string()), (true, tr!("File names").to_string())], f.file_titles, move |v, cx| {
                    let _ = ws2.update(cx, |this, cx| {
                        this.change_export(
                            |f, _| {
                                f.file_titles = v;
                                f.pages_dirty = true;
                            },
                            cx,
                        )
                    });
                })
                .into_any_element(),
            ));
        }
        if fmt.visual() {
            let active_front: Vec<&str> = f.setup.order().into_iter().filter(|&fp| f.setup.is_enabled(fp)).map(pages::front_page_label).collect();
            let front_summary = if active_front.is_empty() { tr!("None").to_string() } else { active_front.join(" · ") };
            let control = div()
                .id("export-open-pages-tab")
                .flex()
                .items_center()
                .gap_2()
                .max_w(px(210.))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(f) = this.export_form() {
                        f.tab = ExportTab::Pages;
                    }
                    cx.notify();
                }))
                .child(div().min_w_0().truncate().text_size(px(11.5)).text_color(c(theme::text_2())).child(front_summary))
                .child(div().text_color(c(theme::muted())).child("›"))
                .test_support()
                .into_any_element();
            rows.push(opt_row(tr!("Pages"), control));
        }
        rows
    }

    fn export_text_summary(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Sheet::Export(f)) = &self.sheet else { return div().into_any_element() };
        let t = &f.text;
        let locked = f.style.locked();
        let mut parts = Vec::new();
        if f.format != Format::Epub {
            let (font, size) = t.summary_parts();
            parts.push(format!("{font} {size}"));
        }
        if t.line_spacing >= 1.95 {
            parts.push(tr!("double").to_string());
        }
        parts.push(if t.align == export::Align::Justified { tr!("justified").to_string() } else { tr!("left").to_string() });
        if t.hyphenate {
            parts.push(tr!("hyphens").to_string());
        }
        if f.format == Format::Epub {
            parts.push(tr!("reader’s font").to_string());
        }
        let summary = parts.join(" · ");
        let control = div()
            .id("export-text")
            .flex()
            .items_center()
            .gap_2()
            .max_w(px(235.))
            .when(locked, |d| d.child(div().flex_none().text_size(px(9.5)).px_1().rounded_sm().border_1().border_color(c(theme::line())).text_color(c(theme::muted())).child(tr!("STANDARD"))))
            .child(div().min_w_0().truncate().text_size(px(11.5)).text_color(if locked { c(theme::muted()) } else { c(theme::text_2()) }).child(summary))
            .when(!locked, |d| {
                d.cursor_pointer().child(div().text_color(c(theme::muted())).child("›")).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(f) = this.export_form() {
                        f.text_open = true;
                    }
                    cx.notify();
                }))
            })
            .test_support()
            .into_any_element();
        opt_row(tr!("Text"), control)
    }

    fn export_text_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(Sheet::Export(f)) = &self.sheet else { return Vec::new() };
        let ws = cx.entity().downgrade();
        let t = f.text.clone();
        let mut rows = Vec::new();
        if f.format != Format::Epub {
            let open = f.font_open;
            let ws2 = ws.clone();
            let word = f.format == Format::Word;
            let font_box = div()
                .id("export-font")
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_0p5()
                .rounded_md()
                .border_1()
                .border_color(if open { c(theme::accent()) } else { c(theme::line()) })
                .bg(c(theme::bg()))
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    let _ = ws2.update(cx, |this, cx| {
                        if let Some(f) = this.export_form() {
                            f.font_open = !f.font_open;
                        }
                        cx.notify();
                    });
                })
                .child(div().text_size(px(11.5)).text_color(c(theme::text_2())).child(t.font.clone()))
                .child(div().text_color(c(theme::muted())).child("▾"))
                .test_support();
            rows.push(opt_row(tr!("Font"), font_box.into_any_element()));
            if open {
                let list = div().flex().flex_col().py_1().children(FONTS.into_iter().enumerate().map(|(i, name)| {
                    let on = t.font == name;
                    let ws = ws.clone();
                    div()
                        .id(("export-font-choice", i))
                        .role(Role::RadioButton)
                        .aria_label(name)
                        .aria_selected(on)
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_0p5()
                        .rounded_md()
                        .cursor_pointer()
                        .when(on, |d| d.bg(ca(theme::accent(), 0.16)))
                        .hover(|d| d.bg(ca(theme::accent(), 0.1)))
                        .on_click(move |_, _, cx| {
                            let _ = ws.update(cx, |this, cx| {
                                this.change_export(
                                    |f, _| {
                                        f.text.font = name.to_string();
                                        f.font_open = false;
                                    },
                                    cx,
                                )
                            });
                        })
                        .child(div().font_family(name).text_size(px(12.5)).text_color(c(theme::text())).child(name))
                        .when(word && !export::style::word_safe(name), |d| d.child(div().text_size(px(10.)).text_color(c(theme::faint())).child(tr!("only if they have it"))))
                        .test_support()
                }));
                rows.push(list.into_any_element());
            }
            let ws2 = ws.clone();
            rows.push(opt_row(
                tr!("Size"),
                seg("export-size", export::style::SIZES.iter().map(|s| ((s * 10.) as i32, format!("{}", *s as i32))).collect(), (t.size * 10.).round() as i32, move |v, cx| {
                    let _ = ws2.update(cx, |this, cx| this.change_export(|f, _| f.text.size = v as f32 / 10., cx));
                })
                .into_any_element(),
            ));
        }
        let ws2 = ws.clone();
        rows.push(opt_row(
            tr!("Line spacing"),
            seg("export-spacing", export::style::SPACINGS.iter().map(|s| ((s * 100.).round() as i32, spacing_label(*s))).collect(), (t.line_spacing * 100.).round() as i32, move |v, cx| {
                let _ = ws2.update(cx, |this, cx| this.change_export(|f, _| f.text.line_spacing = v as f32 / 100., cx));
            })
            .into_any_element(),
        ));
        let ws2 = ws.clone();
        rows.push(opt_row(
            tr!("Alignment"),
            seg("export-align", vec![(false, trc!("alignment", "Left").to_string()), (true, tr!("Justified").to_string())], t.align == export::Align::Justified, move |v, cx| {
                let _ = ws2.update(cx, |this, cx| this.change_export(|f, _| f.text.align = if v { export::Align::Justified } else { export::Align::Left }, cx));
            })
            .into_any_element(),
        ));
        let ws2 = ws.clone();
        rows.push(opt_row(
            tr!("Hyphenation"),
            crate::sheets::toggle_with("export-hyphenation", t.hyphenate, move |cx, v| {
                let _ = ws2.update(cx, |this, cx| this.change_export(|f, _| f.text.hyphenate = v, cx));
            })
            .into_any_element(),
        ));
        let ws2 = ws.clone();
        rows.push(opt_row(
            tr!("Paragraphs"),
            seg("export-paragraphs", vec![(false, tr!("Spaced").to_string()), (true, tr!("Indented").to_string())], t.paragraphs == Paragraphs::Indented, move |v, cx| {
                let _ = ws2.update(cx, |this, cx| this.change_export(|f, _| f.text.paragraphs = if v { Paragraphs::Indented } else { Paragraphs::Spaced }, cx));
            })
            .into_any_element(),
        ));
        let style = f.style;
        let ws_page = ws.clone();
        let ws_reset = ws.clone();
        rows.push(
            div()
                .flex()
                .items_center()
                .pt_2()
                .text_size(px(11.5))
                .when(style != Style::Page, |d| {
                    d.child(
                        div()
                            .id("export-use-page")
                            .text_color(c(theme::accent()))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let _ = ws_page.update(cx, |this, cx| {
                                    this.change_export(
                                        |f, p| {
                                            let page = default_text(Style::Page, f.paper, p);
                                            f.text.font = page.font;
                                            f.text.align = page.align;
                                            f.text.hyphenate = page.hyphenate;
                                            f.text.paragraphs = page.paragraphs;
                                        },
                                        cx,
                                    )
                                });
                            })
                            .child(tr!("Use the page’s settings"))
                            .test_support(),
                    )
                })
                .child(div().flex_1())
                .child(
                    div()
                        .id("export-reset")
                        .text_color(c(theme::muted()))
                        .cursor_pointer()
                        .hover(|d| d.text_color(c(theme::text_2())))
                        .on_click(move |_, _, cx| {
                            let _ = ws_reset.update(cx, |this, cx| this.change_export(|f, p| f.text = default_text(f.style, f.paper, p), cx));
                        })
                        .child(tr!("Reset to {style}", style = style_name(style)))
                        .test_support(),
                )
                .into_any_element(),
        );
        rows
    }

    fn render_export_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(Sheet::Export(f)) = &self.sheet else { return div().into_any_element() };

        // Text / Markdown preview
        if let Some(text) = &f.preview.text {
            let book = f.book();
            let words = book.words();
            let mut s = vec![trn!("{n} word", "{n} words", words, n = group_thousands(words)).to_string()];
            if f.whole_book {
                s.push(trn!("{n} chapter", "{n} chapters", book.chapters.len(), n = book.chapters.len()).to_string());
            }
            s.push(trn!("{n} line", "{n} lines", text.lines().count(), n = group_thousands(text.lines().count())).to_string());
            return div()
                .id("export-preview")
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded_xl()
                .bg(ca(theme::bg(), 0.92))
                .border_1()
                .border_color(c(theme::line()))
                .flex()
                .flex_col()
                .items_center()
                .p_5()
                .gap_3()
                .child(
                    div().flex_1().min_h_0().w_full().flex().items_center().justify_center().child(
                        div()
                            .id("export-preview-text")
                            .w_full()
                            .max_w(px(640.))
                            .h_full()
                            .overflow_y_scroll()
                            .p_5()
                            .rounded_lg()
                            .bg(c(theme::bg()))
                            .border_1()
                            .border_color(c(theme::line()))
                            .font_family(theme::UI)
                            .text_size(px(12.))
                            .line_height(px(19.))
                            .text_color(c(theme::text()))
                            .children(text.split('\n').map(|l| div().min_h(px(19.)).child(l.to_string())).collect::<Vec<_>>()),
                    ),
                )
                .child(div().flex_none().text_size(px(11.5)).text_color(c(theme::muted())).child(s.join(" · ")))
                .into_any_element();
        }

        // Visual multi-page Proof Table (Grid / Spread / Single + Zoom + Focus)
        let pdf = f.preview.pdf.clone();
        let total_pages = pdf.as_ref().map_or(0, |p| p.pages);
        let selected = f.preview.page.min(total_pages.saturating_sub(1));
        let busy = f.preview.busy;
        let mode = f.view_mode;
        let zoom = f.zoom;
        let focus_mode = f.focus_mode;
        let epub = f.format == Format::Epub;
        let thumb_px = f.thumb_px();
        let thumbs = f.preview.thumbs.clone();
        let fallback_img = f.preview.image.clone();
        let paper = if epub { Paper::A5 } else { f.paper };
        let (pw, ph) = paper.size();
        let aspect = ph / pw.max(1.);
        let words = f.book().words();
        let comments_note = if f.format == Format::Word && f.comments {
            let n: usize = f.book().chapters.iter().map(|c| c.notes.iter().filter(|n| n.comment.is_none() && !n.others.is_empty()).count()).sum();
            Some(trn!("{n} place with other versions", "{n} places with other versions", n, n = n).to_string())
        } else {
            None
        };

        let shadow = vec![BoxShadow {
            color: ca(theme::shadow(), theme::palette().shadow_alpha.max(0.22)),
            offset: point(px(0.), px(6.)),
            blur_radius: px(18.),
            spread_radius: px(-2.),
            inset: false,
        }];

        let page_card = |idx: usize, card_w: f32, active: bool, show_caption: bool, cx: &mut Context<Self>| -> AnyElement {
            let card_h = (card_w * aspect).round();
            let img_opt = thumbs.get(&(idx, thumb_px)).cloned().or_else(|| (idx == selected).then(|| fallback_img.clone()).flatten());
            let kind = pdf.as_ref().map_or(crate::pdf::PageKind::Body, |p| p.page_kind(idx));
            let caption = match pages::page_kind_label(kind) {
                Some(tag) => format!("{} · {tag}", idx + 1),
                None => format!("{}", idx + 1),
            };
            let click_single = active && mode == ViewMode::Grid;
            let bezel = if epub && mode == ViewMode::Single { 12. } else { 0. };
            let radius = if epub && mode == ViewMode::Single { 12. } else { 3. };
            let sheet_el = div()
                .w(px(card_w))
                .h(px(card_h))
                .rounded(px(radius))
                .bg(gpui_kit::white())
                .when(!epub || mode != ViewMode::Single, |d| {
                    d.border_1().border_color(if active { c(theme::accent()) } else { ca(theme::line(), 0.9) }).shadow(shadow.clone())
                })
                .when_some(img_opt.clone(), |d, image| d.child(img(ImageSource::Render(image)).size_full().rounded(px(radius))))
                .when(img_opt.is_none(), |d| {
                    d.flex().items_center().justify_center().text_size(px(11.)).text_color(rgb(0x888888)).child(format!("{}", idx + 1))
                });
            let framed = if epub && mode == ViewMode::Single {
                div().p(px(bezel)).rounded(px(26.)).bg(hsla(0., 0., 0.12, 1.)).shadow(shadow.clone()).child(sheet_el).into_any_element()
            } else {
                sheet_el.into_any_element()
            };
            div()
                .id(("proof-page", idx))
                .role(Role::Button)
                .aria_label(caption.clone())
                .aria_selected(active)
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.export_select_page(idx, click_single, cx)))
                .child(framed)
                .when(show_caption, |d| {
                    d.child(
                        div()
                            .max_w(px(card_w))
                            .text_center()
                            .whitespace_nowrap()
                            .text_size(px(10.5))
                            .text_color(if active { c(theme::accent()) } else { c(theme::muted()) })
                            .child(caption),
                    )
                })
                .test_support()
                .into_any_element()
        };

        let vp = window.viewport_size();
        let canvas_h = (f32::from(vp.height) - 210.).max(260.);
        let canvas_w = (f32::from(vp.width) - 80. - if focus_mode { 0. } else { 360. }).max(280.);

        let proof_inner: AnyElement = if total_pages == 0 {
            div().flex_1().min_h_0().w_full().flex().items_center().justify_center().text_color(c(theme::muted())).child(tr!("Setting the pages…")).into_any_element()
        } else {
            match mode {
                ViewMode::Grid => {
                    let base = if total_pages == 1 { 360. } else { 290. };
                    let card_w = (base * zoom as f32 / 100.).clamp(112., 480.);
                    let pages_el: Vec<AnyElement> = (0..total_pages).map(|i| page_card(i, card_w, i == selected, true, cx)).collect();
                    div()
                        .id("pages-grid")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .p(px(20.))
                        .child(div().w_full().flex().flex_wrap().justify_center().gap(px(20.)).children(pages_el))
                        .test_support()
                        .into_any_element()
                }
                ViewMode::Spread => {
                    let (left_i, right_i) = spread_pair(selected, total_pages);
                    let base_h = (canvas_h - 64.).max(220.);
                    let base_w = ((canvas_w - 72.) / 2.).min(base_h / aspect.max(0.1)).max(140.);
                    let card_w = (base_w * zoom as f32 / 100.).clamp(120., 560.);
                    let card_h = (card_w * aspect).round();
                    let can_prev = left_i.or(right_i).unwrap_or(0) > 0;
                    let last_shown = right_i.or(left_i).unwrap_or(0);
                    let can_next = last_shown + 1 < total_pages;
                    let prev_target = match (left_i, right_i) {
                        (Some(1), _) => 0,
                        (Some(l), _) => l.saturating_sub(2),
                        _ => 0,
                    };
                    let next_target = (last_shown + 1).min(total_pages.saturating_sub(1));
                    let blank_placeholder = div().w(px(card_w)).h(px(card_h)).rounded(px(3.)).border_1().border_dashed().border_color(ca(theme::line(), 0.7));

                    div()
                        .id("pages-spread")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .p(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(16.))
                        .child(nav_arrow("export-page-prev", tr!("Previous"), "‹", can_prev, cx.listener(move |this, _, _, cx| this.export_turn(prev_target, cx))))
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(2.))
                                .child(match left_i {
                                    Some(i) => page_card(i, card_w, i == selected, true, cx),
                                    None => blank_placeholder.into_any_element(),
                                })
                                .when_some(right_i, |d, i| d.child(page_card(i, card_w, i == selected, true, cx))),
                        )
                        .child(nav_arrow("export-page-next", tr!("Next"), "›", can_next, cx.listener(move |this, _, _, cx| this.export_turn(next_target, cx))))
                        .test_support()
                        .into_any_element()
                }
                ViewMode::Single => {
                    let base_h = (canvas_h - 64.).max(240.);
                    let base_w = (canvas_w - 110.).min(base_h / aspect.max(0.1)).max(160.);
                    let card_w = (base_w * zoom as f32 / 100.).clamp(160., 760.);
                    let can_prev = selected > 0;
                    let can_next = selected + 1 < total_pages;

                    div()
                        .id("pages-single")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .p(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(18.))
                        .child(nav_arrow("export-page-prev", tr!("Previous"), "‹", can_prev, cx.listener(move |this, _, _, cx| this.export_turn(selected.saturating_sub(1), cx))))
                        .child(page_card(selected, card_w, false, true, cx))
                        .child(nav_arrow("export-page-next", tr!("Next"), "›", can_next, cx.listener(move |this, _, _, cx| this.export_turn(selected + 1, cx))))
                        .test_support()
                        .into_any_element()
                }
            }
        };

        let page_status = if total_pages == 0 {
            tr!("Setting the pages…").to_string()
        } else {
            trn!("Page {page} of {n}", "Page {page} of {n}", total_pages, page = selected + 1, n = group_thousands(total_pages))
        };
        let words_status = trn!("{n} word", "{n} words", words, n = group_thousands(words));
        let view_modes = [
            (ViewMode::Grid, trc!("page view", "Grid")),
            (ViewMode::Spread, trc!("page view", "Spread")),
            (ViewMode::Single, trc!("page view", "Single")),
        ];

        let bottom_bar = div()
            .flex_none()
            .pt(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .text_size(px(11.5))
            .text_color(c(theme::muted()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_color(c(theme::text_2())).child(page_status))
                    .child("·")
                    .child(words_status)
                    .child("·")
                    .child(paper.label())
                    .when_some(comments_note, |d, note| d.child("·").child(note)),
            )
            .child(
                div()
                    .flex()
                    .rounded_md()
                    .border_1()
                    .border_color(c(theme::line()))
                    .overflow_hidden()
                    .children(view_modes.into_iter().enumerate().map(|(i, (m, vlabel))| {
                        let on = mode == m;
                        div()
                            .id(("pages-view-mode", i))
                            .role(Role::RadioButton)
                            .aria_label(vlabel)
                            .aria_selected(on)
                            .cursor_pointer()
                            .px(px(10.))
                            .py(px(3.))
                            .text_size(px(11.5))
                            .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
                            .when(on, |d| d.bg(ca(theme::accent(), 0.22)).text_color(c(theme::text())))
                            .when(!on, |d| d.text_color(c(theme::muted())).hover(|d| d.text_color(c(theme::text_2()))))
                            .on_click(cx.listener(move |this, _, _, cx| this.export_set_view_mode(m, cx)))
                            .child(vlabel)
                            .test_support()
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .id("pages-zoom-out")
                            .role(Role::Button)
                            .aria_label(tr!("Zoom out"))
                            .cursor_pointer()
                            .size(px(24.))
                            .rounded_md()
                            .border_1()
                            .border_color(c(theme::line()))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(c(theme::text_2()))
                            .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                            .on_click(cx.listener(|this, _, _, cx| this.export_step_zoom(-1, cx)))
                            .child("−")
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("pages-zoom-reset")
                            .role(Role::Button)
                            .aria_label(tr!("Reset zoom"))
                            .cursor_pointer()
                            .min_w(px(44.))
                            .text_center()
                            .text_size(px(11.5))
                            .text_color(c(theme::text_2()))
                            .hover(|d| d.text_color(c(theme::accent())))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(f) = this.export_form() {
                                    f.zoom = if f.view_mode == ViewMode::Grid { 65 } else { 100 };
                                }
                                cx.notify();
                            }))
                            .child(format!("{zoom}%"))
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("pages-zoom-in")
                            .role(Role::Button)
                            .aria_label(tr!("Zoom in"))
                            .cursor_pointer()
                            .size(px(24.))
                            .rounded_md()
                            .border_1()
                            .border_color(c(theme::line()))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(c(theme::text_2()))
                            .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                            .on_click(cx.listener(|this, _, _, cx| this.export_step_zoom(1, cx)))
                            .child("+")
                            .test_support(),
                    ),
            );

        div()
            .id("export-preview")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("pages-canvas")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .rounded_xl()
                    .bg(ca(theme::bg(), 0.92))
                    .border_1()
                    .border_color(c(theme::line()))
                    .overflow_hidden()
                    .when(busy && total_pages > 0, |d| d.opacity(0.8))
                    .child(proof_inner)
                    .test_support(),
            )
            .child(bottom_bar)
            .into_any_element()
    }
}

#[cfg(feature = "shots")]
impl Workspace {
    pub(crate) fn script_export(&mut self, e: &serde_json::Value, cx: &mut Context<Self>) {
        use serde_json::Value;
        if let Some(fmt) = e.get("format").and_then(Value::as_str).and_then(Format::from_key) {
            self.set_export_format(fmt, cx);
        }
        if let Some(style) = e.get("style").and_then(Value::as_str).and_then(Style::from_key) {
            self.set_export_style(style, cx);
        }
        let page = e.get("page").and_then(Value::as_u64);
        self.change_export(
            |f, prefs| {
                if let Some(v) = e.get("whole_book").and_then(Value::as_bool) {
                    f.whole_book = v && f.whole.is_some();
                }
                if let Some(v) = e.get("text_open").and_then(Value::as_bool) {
                    f.text_open = v;
                }
                if let Some(v) = e.get("comments").and_then(Value::as_bool) {
                    f.comments = v;
                }
                if let Some(v) = e.get("my_comments").and_then(Value::as_bool) {
                    f.my_comments = v;
                }
                if let Some(v) = e.get("title_page").and_then(Value::as_bool) {
                    f.title_page = v;
                }
                if let Some(p) = e.get("paper").and_then(Value::as_str).and_then(Paper::from_key) {
                    let untouched = f.text == default_text(f.style, f.paper, prefs);
                    f.paper = p;
                    if untouched {
                        f.text = default_text(f.style, p, prefs);
                    }
                }
                if let Some(p) = page {
                    f.preview.page = p as usize;
                }
            },
            cx,
        );
    }
}

fn set_style(f: &mut ExportForm, style: Style, p: &Prefs) {
    if f.style != style || !f.format.styles().contains(&f.style) {
        f.style = style;
        f.text = f.memory.texts.get(style.key()).map(|m| m.apply(default_text(style, f.paper, p))).unwrap_or_else(|| default_text(style, f.paper, p));
        if style == Style::Manuscript {
            f.title_page = true;
        }
    }
}

pub(crate) fn render_image(b: crate::pdf::Bitmap) -> Arc<RenderImage> {
    let buf = image::RgbaImage::from_raw(b.width, b.height, b.bgra).unwrap_or_else(|| image::RgbaImage::new(1, 1));
    Arc::new(RenderImage::new(vec![image::Frame::new(buf)]))
}

fn spacing_label(s: f32) -> String {
    let t = format!("{s:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn label(t: &'static str) -> impl IntoElement {
    div().pt_3().pb_1().text_size(px(10.)).text_color(c(theme::faint())).child(t)
}

fn micro_label(text: impl Into<SharedString>) -> Div {
    div().text_size(px(10.)).text_color(c(theme::muted())).child(text.into())
}

fn nav_arrow(id: &'static str, label: &'static str, glyph: &'static str, enabled: bool, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .size(px(34.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(18.))
        .text_color(if enabled { c(theme::text_2()) } else { c(theme::faint()) })
        .when(enabled, |d| d.hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text()))).on_click(on_click))
        .child(glyph)
        .test_support()
}

fn mini_toggle(id: impl Into<ElementId>, on: bool, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(crate::workspace::toggled(on))
        .cursor_pointer()
        .w(px(30.))
        .h(px(17.))
        .rounded_full()
        .p(px(2.))
        .bg(if on { c(theme::accent()) } else { c(theme::line()) })
        .flex()
        .items_center()
        .when(on, |d| d.justify_end())
        .child(div().size(px(13.)).rounded_full().bg(c(theme::bg_raised())))
}

fn page_field_box(id: impl Into<ElementId>, field: &Entity<TextView>, min_h: f32, cx: &App) -> impl IntoElement {
    let focus = field.read(cx).focus.clone();
    div()
        .id(id)
        .w_full()
        .min_h(px(min_h))
        .px(px(9.))
        .py(px(5.))
        .rounded_md()
        .bg(c(theme::bg_raised()))
        .border_1()
        .border_color(c(theme::line()))
        .hover(|d| d.border_color(c(theme::muted())))
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.focus(&focus, cx);
        })
        .child(field.clone())
        .test_support()
}

fn opt_row(name: &'static str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_3()
        .min_h(px(34.))
        .border_b_1()
        .border_color(c(theme::line()))
        .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(c(theme::text())).child(name))
        .child(control)
        .into_any_element()
}

fn field_box(id: &'static str, field: Entity<TextView>) -> AnyElement {
    div().id(id).w(px(180.)).px_2().py_0p5().rounded_md().bg(c(theme::bg())).border_1().border_color(c(theme::line())).text_size(px(12.)).child(field).test_support().into_any_element()
}

fn seg<T: std::marker::Copy + PartialEq + 'static>(id: &'static str, options: Vec<(T, String)>, current: T, set: impl Fn(T, &mut App) + 'static) -> impl IntoElement {
    seg_in(id, options, current, false, set)
}

/// A segmented control as wide as its column, the segments sharing the width (like WHAT's).
fn seg_wide<T: std::marker::Copy + PartialEq + 'static>(id: &'static str, options: Vec<(T, String)>, current: T, set: impl Fn(T, &mut App) + 'static) -> impl IntoElement {
    seg_in(id, options, current, true, set)
}

fn seg_in<T: std::marker::Copy + PartialEq + 'static>(id: &'static str, options: Vec<(T, String)>, current: T, wide: bool, set: impl Fn(T, &mut App) + 'static) -> impl IntoElement {
    let set = std::rc::Rc::new(set);
    div().flex().rounded_md().border_1().border_color(c(theme::line())).overflow_hidden().children(options.into_iter().enumerate().map(move |(i, (v, name))| {
        let on = v == current;
        let set = set.clone();
        div()
            .id((id, i))
            .px_1p5()
            .map(|d| if wide { d.flex_1().flex().justify_center().py_1() } else { d.py_0p5() })
            .text_size(px(11.5))
            .whitespace_nowrap()
            .cursor_pointer()
            .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
            .when(on, |d| d.bg(ca(theme::accent(), 0.22)).text_color(c(theme::text())))
            .when(!on, |d| d.text_color(c(theme::muted())).hover(|d| d.text_color(c(theme::text_2()))))
            .role(Role::RadioButton)
            .aria_label(name.clone())
            .aria_selected(on)
            .on_click(move |_, _, cx| set(v, cx))
            .child(name)
            .test_support()
    }))
}

#[allow(clippy::too_many_arguments)]
fn opening_controls(
    seg_id: &'static str,
    minus_id: &'static str,
    plus_id: &'static str,
    count_id: &'static str,
    kind: OpeningKind,
    words: u8,
    ws: WeakEntity<Workspace>,
    bordered: bool,
) -> AnyElement {
    let words = ChapterOpening::clamp_words(words);
    let can_dec = words > ChapterOpening::MIN_WORDS;
    let can_inc = words < ChapterOpening::MAX_WORDS;
    let ws_seg = ws.clone();
    let ws_dec = ws.clone();
    let ws_inc = ws;

    let step_btn = |id: &'static str, glyph: &'static str, label: &'static str, enabled: bool| {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .items_center()
            .justify_center()
            .w(px(24.))
            .h(px(22.))
            .rounded(px(4.))
            .border_1()
            .border_color(c(theme::line()))
            .bg(c(theme::bg()))
            .text_size(px(12.5))
            .text_color(if enabled { c(theme::text_2()) } else { c(theme::faint()) })
            .when(enabled, |d| d.cursor_pointer().hover(|d| d.bg(ca(theme::accent(), 0.14)).text_color(c(theme::text()))))
            .child(glyph)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .when(bordered, |d| d.py(px(5.)).border_b_1().border_color(c(theme::line())))
        .child(
            div()
                .text_size(px(if bordered { 12.5 } else { 12. }))
                .text_color(c(if bordered { theme::text() } else { theme::text_2() }))
                .child(tr!("Chapter opening")),
        )
        .child(seg_wide(
            seg_id,
            vec![
                (OpeningKind::Off, trc!("opening", "None").to_string()),
                (OpeningKind::FirstLetter, tr!("1st letter").to_string()),
                (OpeningKind::Words, tr!("Words").to_string()),
                (OpeningKind::Both, tr!("Both").to_string()),
            ],
            kind,
            move |v, cx| {
                let _ = ws_seg.update(cx, |this, cx| {
                    this.change_export(
                        |f, _| {
                            f.opening_kind = v;
                            f.pages_dirty = true;
                        },
                        cx,
                    )
                });
            },
        ))
        .when(kind.uses_words(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(11.5)).text_color(c(theme::muted())).child(tr!("Small caps words")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                step_btn(minus_id, "−", tr!("Fewer words"), can_dec)
                                    .when(can_dec, |d| {
                                        d.on_click(move |_, _, cx| {
                                            let _ = ws_dec.update(cx, |this, cx| {
                                                this.change_export(
                                                    |f, _| {
                                                        f.opening_words = ChapterOpening::clamp_words(f.opening_words.saturating_sub(1));
                                                        f.pages_dirty = true;
                                                    },
                                                    cx,
                                                )
                                            });
                                        })
                                    })
                                    .test_support(),
                            )
                            .child(
                                div()
                                    .id(count_id)
                                    .min_w(px(24.))
                                    .flex()
                                    .justify_center()
                                    .text_size(px(12.))
                                    .text_color(c(theme::text()))
                                    .child(words.to_string())
                                    .test_support(),
                            )
                            .child(
                                step_btn(plus_id, "+", tr!("More words"), can_inc)
                                    .when(can_inc, |d| {
                                        d.on_click(move |_, _, cx| {
                                            let _ = ws_inc.update(cx, |this, cx| {
                                                this.change_export(
                                                    |f, _| {
                                                        f.opening_words = ChapterOpening::clamp_words(f.opening_words.saturating_add(1));
                                                        f.pages_dirty = true;
                                                    },
                                                    cx,
                                                )
                                            });
                                        })
                                    })
                                    .test_support(),
                            ),
                    ),
            )
        })
        .into_any_element()
}

fn seg2(id: &'static str, options: Vec<(bool, String, String, bool)>, current: bool, set: impl Fn(bool, &mut App) + 'static) -> impl IntoElement {
    let set = std::rc::Rc::new(set);
    div().flex().rounded_md().border_1().border_color(c(theme::line())).overflow_hidden().children(options.into_iter().enumerate().map(move |(i, (v, name, sub, enabled))| {
        let on = v == current;
        let set = set.clone();
        div()
            .id((id, i))
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .py_1()
            .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
            .when(on, |d| d.bg(ca(theme::accent(), 0.22)))
            .role(Role::RadioButton)
            .aria_label(name.clone())
            .aria_selected(on)
            .when(enabled && !on, |d| d.cursor_pointer().hover(|d| d.bg(ca(theme::accent(), 0.08))).on_click(move |_, _, cx| set(v, cx)))
            .child(div().text_size(px(12.)).text_color(if !enabled { c(theme::faint()) } else if on { c(theme::text()) } else { c(theme::text_2()) }).child(name))
            .child(div().text_size(px(10.)).text_color(if enabled { c(theme::muted()) } else { c(theme::faint()) }).child(sub))
            .test_support()
    }))
}

#[cfg(test)]
mod tests {
    use super::{first_heading, spread_pair, Format, TextMemo};
    use export::{Style, Text};

    #[test]
    fn each_format_starts_in_its_style() {
        assert_eq!(Format::Word.default_style(), Style::Manuscript);
        assert_eq!(Format::Epub.default_style(), Style::Book);
        assert_eq!(Format::Pdf.default_style(), Style::Page);
        assert!(Format::Markdown.styles().is_empty());
        assert!(!Format::Epub.styles().contains(&Style::Manuscript));
    }

    #[test]
    fn a_remembered_text_comes_back() {
        let mut t = Text::book(export::Paper::A5);
        t.font = "Georgia".into();
        t.hyphenate = false;
        let back = TextMemo::of(&t).apply(Text::book(export::Paper::A5));
        assert_eq!(back, t);
    }

    #[test]
    fn titles_come_from_the_first_heading() {
        assert_eq!(first_heading("\n# The garret\n\nText").as_deref(), Some("The garret"));
        assert_eq!(first_heading("## Two\n").as_deref(), Some("Two"));
        assert_eq!(first_heading("Text first\n# Later\n"), None);
    }

    #[test]
    fn spread_pairing_puts_cover_on_right() {
        assert_eq!(spread_pair(0, 5), (None, Some(0)));
        assert_eq!(spread_pair(1, 5), (Some(1), Some(2)));
        assert_eq!(spread_pair(2, 5), (Some(1), Some(2)));
        assert_eq!(spread_pair(3, 5), (Some(3), Some(4)));
        assert_eq!(spread_pair(4, 5), (Some(3), Some(4)));
        assert_eq!(spread_pair(5, 6), (Some(5), None));
    }
}
