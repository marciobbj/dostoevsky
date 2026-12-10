//! The Pages & Document Preview studio: configure exported book page types (title page, table of
//! contents, dedication, epigraph, trim size, page order) beside a live multi-page proof table
//! with Grid, Spread, and Single-page views plus zoom.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use export::{Book, ChapterTitles, FrontPage, Options, Paper, Style};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use l10n::{tr, trc, trn};

use crate::actions::ShowPages;
use crate::export_ui::{default_text, render_image};
use crate::pages::{self, PageSetup};
use crate::sheets::{button, group_thousands, Sheet};
use crate::theme::{self, c, ca};
use crate::view::{Mode, TextView, ViewEvent};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    Grid,
    Spread,
    Single,
}

const ZOOM_STEPS: [u32; 8] = [35, 45, 55, 65, 80, 100, 125, 150];
const GRID_THUMB_PX: u32 = 420;
const SPREAD_THUMB_PX: u32 = 760;
const SINGLE_THUMB_PX: u32 = 1040;

pub struct PagesStudio {
    pub setup: PageSetup,
    pub storage: Option<PathBuf>,
    pub in_book: bool,
    pub page_book: Book,
    pub whole: Option<Book>,
    pub mode: ViewMode,
    pub zoom: u32,
    pub focus_mode: bool,
    pub expanded: Option<FrontPage>,
    pub selected: usize,
    pub dirty: bool,
    // Rendering state
    pub pdf: Option<Arc<crate::pdf::Pdf>>,
    pub busy: bool,
    pub version: u64,
    pub thumbs: HashMap<(usize, u32), Arc<RenderImage>>,
    // Editable front-matter fields
    pub title: Entity<TextView>,
    pub subtitle: Entity<TextView>,
    pub author: Entity<TextView>,
    pub byline: Entity<TextView>,
    pub toc_title: Entity<TextView>,
    pub dedication: Entity<TextView>,
    pub epigraph: Entity<TextView>,
    pub epigraph_author: Entity<TextView>,
    _subs: Vec<Subscription>,
}

impl PagesStudio {
    pub fn book(&self) -> &Book {
        match (&self.whole, self.setup.whole_book) {
            (Some(b), true) => b,
            _ => &self.page_book,
        }
    }

    pub fn save_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(path) = &self.storage {
            if self.setup.save(path).is_ok() {
                self.dirty = false;
            }
        } else {
            self.dirty = false;
        }
    }

    fn thumb_px(&self) -> u32 {
        match self.mode {
            ViewMode::Grid => GRID_THUMB_PX,
            ViewMode::Spread => SPREAD_THUMB_PX,
            ViewMode::Single => SINGLE_THUMB_PX,
        }
    }
}

fn make_field(
    model: Entity<crate::model::DocModel>,
    text: &str,
    placeholder: &'static str,
    multiline: bool,
    cx: &mut Context<Workspace>,
) -> Entity<TextView> {
    cx.new(|cx| {
        let mut f = TextView::new(Mode::Field, model, cx);
        f.multiline = multiline;
        f.placeholder = placeholder.into();
        f.set_field_text(text, cx);
        f
    })
}

fn field_box(id: impl Into<ElementId>, field: &Entity<TextView>, min_h: f32, cx: &App) -> impl IntoElement {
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

fn micro_label(text: impl Into<SharedString>) -> Div {
    div().text_size(px(10.)).text_color(c(theme::muted())).child(text.into())
}

fn style_label(s: Style) -> &'static str {
    match s {
        Style::Book => tr!("Book"),
        Style::Page => tr!("Page"),
        Style::Manuscript => tr!("Manuscript"),
    }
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

/// Returns `(left_page, right_page)` indices for a book spread containing `page`.
/// Page 0 (cover/title) stands alone on the right; subsequent pages pair `(1, 2)`, `(3, 4)`, …
fn spread_pair(page: usize, total: usize) -> (Option<usize>, Option<usize>) {
    if total == 0 {
        return (None, None);
    }
    let page = page.min(total - 1);
    if page == 0 {
        return (None, Some(0));
    }
    let left = if page % 2 == 1 { page } else { page - 1 };
    let right = (left + 1 < total).then_some(left + 1);
    (Some(left), right)
}

impl Workspace {
    pub fn show_pages(&mut self, _: &ShowPages, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.sheet, Some(Sheet::Pages(_))) {
            self.close_sheet(window, cx);
            return;
        }
        self.open_pages(window, cx);
    }

    pub fn open_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project_root = self.project_root().map(Path::to_path_buf);
        let doc_path = self.model.read(cx).path.clone();
        let storage = pages::storage_path(project_root.as_deref(), doc_path.as_deref());
        let mut setup = storage.as_deref().map(PageSetup::load).unwrap_or_default();

        let page_book = self.export_page_book(cx);
        let whole = self.export_whole_book(cx);
        let in_book = whole.is_some();
        if !in_book {
            setup.whole_book = false;
        }

        // Seed title & author from project settings or document heading when empty.
        if setup.title.trim().is_empty() {
            let from_project = project_root
                .as_deref()
                .and_then(crate::project::read_settings)
                .and_then(|s| s.title)
                .filter(|t| !t.trim().is_empty());
            let from_folder = project_root.as_deref().map(crate::project::folder_name);
            let from_file = doc_path
                .as_deref()
                .and_then(|p| p.file_stem())
                .map(|s| export::title_from_stem(&s.to_string_lossy()))
                .filter(|t| !t.trim().is_empty());
            setup.title = from_project.or(from_folder).or(from_file).unwrap_or_default();
        }
        if setup.author.trim().is_empty() {
            if let Some(a) = project_root.as_deref().and_then(crate::project::read_settings).and_then(|s| s.author) {
                setup.author = a;
            }
        }

        let model = self.model.clone();
        let title = make_field(model.clone(), &setup.title, tr!("Book or document title"), false, cx);
        let subtitle = make_field(model.clone(), &setup.subtitle, tr!("Subtitle (optional)"), false, cx);
        let author = make_field(model.clone(), &setup.author, tr!("Author name"), false, cx);
        let byline = make_field(model.clone(), &setup.byline, tr!("Credit or byline (optional)"), false, cx);
        let toc_title = make_field(model.clone(), &setup.toc_title, tr!("Contents"), false, cx);
        let dedication = make_field(model.clone(), &setup.dedication, tr!("For someone special…"), true, cx);
        let epigraph = make_field(model.clone(), &setup.epigraph, tr!("A quote that opens the book…"), true, cx);
        let epigraph_author = make_field(model.clone(), &setup.epigraph_author, tr!("Attribution (optional)"), false, cx);

        let mut subs = Vec::new();
        let bind = |field: &Entity<TextView>,
                    subs: &mut Vec<Subscription>,
                    setter: fn(&mut PageSetup, String),
                    window: &mut Window,
                    cx: &mut Context<Self>| {
            subs.push(cx.subscribe_in(field, window, move |this, f, event, window, cx| match event {
                ViewEvent::Edited => {
                    let val = f.read(cx).field_text().to_string();
                    if let Some(Sheet::Pages(st)) = &mut this.sheet {
                        setter(&mut st.setup, val);
                        st.dirty = true;
                    }
                    this.pages_refresh(cx);
                }
                ViewEvent::Cancel => this.close_sheet(window, cx),
                _ => {}
            }));
        };

        bind(&title, &mut subs, |s, v| s.title = v, window, cx);
        bind(&subtitle, &mut subs, |s, v| s.subtitle = v, window, cx);
        bind(&author, &mut subs, |s, v| s.author = v, window, cx);
        bind(&byline, &mut subs, |s, v| s.byline = v, window, cx);
        bind(&toc_title, &mut subs, |s, v| s.toc_title = v, window, cx);
        bind(&dedication, &mut subs, |s, v| s.dedication = v, window, cx);
        bind(&epigraph, &mut subs, |s, v| s.epigraph = v, window, cx);
        bind(&epigraph_author, &mut subs, |s, v| s.epigraph_author = v, window, cx);

        let studio = PagesStudio {
            setup,
            storage,
            in_book,
            page_book,
            whole,
            mode: ViewMode::Grid,
            zoom: 65,
            focus_mode: false,
            expanded: Some(FrontPage::TitlePage),
            selected: 0,
            dirty: false,
            pdf: None,
            busy: true,
            version: 0,
            thumbs: HashMap::new(),
            title,
            subtitle,
            author,
            byline,
            toc_title,
            dedication,
            epigraph,
            epigraph_author,
            _subs: subs,
        };
        self.open_sheet(Sheet::Pages(Box::new(studio)), window, cx);
        self.pages_refresh(cx);
    }

    pub(crate) fn flush_pages(&mut self) {
        if let Some(Sheet::Pages(st)) = &mut self.sheet {
            st.save_if_dirty();
        }
    }

    fn pages_book_and_options(&self, cx: &App) -> Option<(Book, Options)> {
        let Some(Sheet::Pages(st)) = &self.sheet else { return None };
        let mut book = st.book().clone();
        book.title = st.setup.title.trim().to_string();
        book.author = st.setup.author.trim().to_string();

        let prefs = self.page_prefs(cx);
        let style = st.setup.style_enum();
        let paper = st.setup.paper_enum();
        let text = default_text(style, paper, &prefs);
        let mut o = Options::new(style, text, paper);
        o.title_page = st.setup.title_page;
        o.page_numbers = st.setup.page_numbers;
        o.chapter_titles = if st.setup.file_titles { ChapterTitles::FileNames } else { ChapterTitles::Headings };
        o.front = st.setup.to_front_matter();
        Some((book, o))
    }

    pub(crate) fn pages_refresh(&mut self, cx: &mut Context<Self>) {
        let Some((book, opts)) = self.pages_book_and_options(cx) else { return };
        let (version, thumb_px) = {
            let Some(Sheet::Pages(st)) = &mut self.sheet else { return };
            st.version += 1;
            st.busy = true;
            (st.version, st.thumb_px())
        };
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(140)).await;
            let still_current = this
                .update(cx, |this, _| matches!(&this.sheet, Some(Sheet::Pages(st)) if st.version == version))
                .unwrap_or(false);
            if !still_current {
                return;
            }
            let pdf = cx.background_spawn(async move { Arc::new(crate::pdf::render(&book, &opts)) }).await;
            let total = pdf.pages;
            let ok = this
                .update(cx, |this, cx| {
                    if let Some(Sheet::Pages(st)) = &mut this.sheet {
                        if st.version != version {
                            return false;
                        }
                        st.selected = st.selected.min(total.saturating_sub(1));
                        st.pdf = Some(pdf.clone());
                        st.thumbs.clear();
                        st.busy = false;
                        cx.notify();
                        return true;
                    }
                    false
                })
                .unwrap_or(false);
            if !ok {
                return;
            }
            // Rasterize pages progressively in small batches so even long books stay responsive.
            let batch_size = if thumb_px <= GRID_THUMB_PX { 6 } else { 2 };
            let mut start = 0usize;
            while start < total {
                let end = (start + batch_size).min(total);
                let pdf_clone = pdf.clone();
                let rendered: Vec<(usize, crate::pdf::Bitmap)> = cx
                    .background_spawn(async move {
                        (start..end)
                            .filter_map(|i| crate::pdf::rasterize(&pdf_clone, i, thumb_px).map(|b| (i, b)))
                            .collect()
                    })
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        let Some(Sheet::Pages(st)) = &mut this.sheet else { return false };
                        if st.version != version || st.thumb_px() != thumb_px {
                            return false;
                        }
                        for (i, bmp) in rendered {
                            st.thumbs.insert((i, thumb_px), render_image(bmp));
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
                start = end;
            }
        })
        .detach();
    }

    fn pages_ensure_thumbs(&mut self, indices: Vec<usize>, cx: &mut Context<Self>) {
        let Some(Sheet::Pages(st)) = &self.sheet else { return };
        let Some(pdf) = st.pdf.clone() else { return };
        let px_w = st.thumb_px();
        let version = st.version;
        let missing: Vec<usize> = indices
            .into_iter()
            .filter(|&i| i < pdf.pages && !st.thumbs.contains_key(&(i, px_w)))
            .collect();
        if missing.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let rendered: Vec<(usize, crate::pdf::Bitmap)> = cx
                .background_spawn(async move {
                    missing
                        .into_iter()
                        .filter_map(|i| crate::pdf::rasterize(&pdf, i, px_w).map(|b| (i, b)))
                        .collect()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(Sheet::Pages(st)) = &mut this.sheet else { return };
                if st.version != version {
                    return;
                }
                for (i, bmp) in rendered {
                    st.thumbs.insert((i, px_w), render_image(bmp));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pages_set_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        let to_raster = {
            let Some(Sheet::Pages(st)) = &mut self.sheet else { return };
            if st.mode == mode {
                return;
            }
            st.mode = mode;
            st.zoom = match mode {
                ViewMode::Grid => 65,
                ViewMode::Spread => 100,
                ViewMode::Single => 100,
            };
            let total = st.pdf.as_ref().map_or(0, |p| p.pages);
            match mode {
                ViewMode::Grid => (0..total.min(24)).collect(),
                ViewMode::Spread => {
                    let (l, r) = spread_pair(st.selected, total);
                    l.into_iter().chain(r).collect()
                }
                ViewMode::Single => vec![st.selected],
            }
        };
        self.pages_ensure_thumbs(to_raster, cx);
        cx.notify();
    }

    fn pages_select(&mut self, index: usize, open_single: bool, cx: &mut Context<Self>) {
        let to_raster = {
            let Some(Sheet::Pages(st)) = &mut self.sheet else { return };
            let total = st.pdf.as_ref().map_or(0, |p| p.pages);
            if total == 0 {
                return;
            }
            st.selected = index.min(total - 1);
            if open_single {
                st.mode = ViewMode::Single;
                st.zoom = 100;
            }
            match st.mode {
                ViewMode::Grid => Vec::new(),
                ViewMode::Spread => {
                    let (l, r) = spread_pair(st.selected, total);
                    l.into_iter().chain(r).collect()
                }
                ViewMode::Single => vec![st.selected],
            }
        };
        if !to_raster.is_empty() {
            self.pages_ensure_thumbs(to_raster, cx);
        }
        cx.notify();
    }

    fn pages_step_zoom(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(Sheet::Pages(st)) = &mut self.sheet {
            let idx = ZOOM_STEPS.iter().position(|&z| z >= st.zoom).unwrap_or(ZOOM_STEPS.len() - 1);
            let next = (idx as isize + delta).clamp(0, (ZOOM_STEPS.len() - 1) as isize) as usize;
            st.zoom = ZOOM_STEPS[next];
        }
        cx.notify();
    }

    fn pages_export_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_pages();
        let Some((book, opts)) = self.pages_book_and_options(cx) else { return };
        let (whole_book, ready_pdf) = match &self.sheet {
            Some(Sheet::Pages(st)) => (st.setup.whole_book, st.pdf.clone().filter(|_| !st.busy)),
            _ => return,
        };
        let (dir, name) = if let (true, Some(root)) = (whole_book, self.project_root()) {
            (root.parent().unwrap_or(root).to_path_buf(), format!("{}.pdf", crate::project::folder_name(root)))
        } else {
            let m = self.model.read(cx);
            let dir = m
                .path
                .as_ref()
                .and_then(|p| p.parent().map(PathBuf::from))
                .or_else(|| crate::platform::home().map(|h| h.join("Documents")))
                .unwrap_or_else(|| PathBuf::from("."));
            let stem = m
                .path
                .as_ref()
                .and_then(|p| p.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| tr!("Untitled").to_string());
            (dir, format!("{stem}.pdf"))
        };
        let bytes_task = cx.background_spawn(async move {
            ready_pdf
                .map(|p| p.bytes.clone())
                .unwrap_or_else(|| crate::pdf::render(&book, &opts).bytes)
        });
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let bytes = bytes_task.await;
            let r = crate::files::write_atomic(&path, &bytes);
            let _ = this.update_in(cx, |this, _, cx| match r {
                Ok(()) => {
                    let shown = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    this.flash_status_reveal(tr!("Exported {name}", name = shown), path, cx);
                }
                Err(e) => this.flash_status(tr!("Couldn’t export: {error}", error = e), cx),
            });
        })
        .detach();
    }

    fn pages_print(&mut self, cx: &mut Context<Self>) {
        self.flush_pages();
        let Some((book, opts)) = self.pages_book_and_options(cx) else { return };
        let ready_pdf = match &self.sheet {
            Some(Sheet::Pages(st)) => st.pdf.clone().filter(|_| !st.busy),
            _ => return,
        };
        let title = if book.title.is_empty() { tr!("Untitled").to_string() } else { book.title.clone() };
        cx.spawn(async move |this, cx| {
            let bytes = cx
                .background_spawn(async move {
                    ready_pdf
                        .map(|p| p.bytes.clone())
                        .unwrap_or_else(|| crate::pdf::render(&book, &opts).bytes)
                })
                .await;
            #[cfg(not(target_os = "macos"))]
            {
                let rx = crate::pdf::print(bytes, title);
                if let Ok(Err(e)) = rx.recv().await {
                    let _ = this.update(cx, |this, cx| this.flash_status(e, cx));
                }
            }
            #[cfg(target_os = "macos")]
            {
                let _ = (this, title);
                crate::pdf::print(bytes);
            }
        })
        .detach();
    }

    pub(crate) fn render_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let (
            setup,
            in_book,
            mode,
            zoom,
            focus_mode,
            expanded,
            selected,
            busy,
            pdf,
            thumb_px,
            words,
            title_f,
            subtitle_f,
            author_f,
            byline_f,
            toc_title_f,
            dedication_f,
            epigraph_f,
            epigraph_author_f,
        ) = {
            let Some(Sheet::Pages(st)) = &self.sheet else {
                return (div().into_any_element(), div().into_any_element());
            };
            (
                st.setup.clone(),
                st.in_book,
                st.mode,
                st.zoom,
                st.focus_mode,
                st.expanded,
                st.selected,
                st.busy,
                st.pdf.clone(),
                st.thumb_px(),
                st.book().words(),
                st.title.clone(),
                st.subtitle.clone(),
                st.author.clone(),
                st.byline.clone(),
                st.toc_title.clone(),
                st.dedication.clone(),
                st.epigraph.clone(),
                st.epigraph_author.clone(),
            )
        };

        let thumbs = match &self.sheet {
            Some(Sheet::Pages(st)) => st.thumbs.clone(),
            _ => HashMap::new(),
        };

        let total_pages = pdf.as_ref().map_or(0, |p| p.pages);
        let style = setup.style_enum();
        let paper = setup.paper_enum();
        let (pw, ph) = paper.size();
        let aspect = ph / pw.max(1.);
        let manuscript = style == Style::Manuscript;

        // Top header bar
        let title_bar = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .id("pages-title")
                    .font_family(theme::hand())
                    .text_size(theme::hand_px(26.))
                    .text_color(c(theme::accent()))
                    .child(tr!("Pages"))
                    .test_support(),
            )
            .when(in_book, |d| {
                d.child(
                    div()
                        .flex()
                        .rounded_md()
                        .border_1()
                        .border_color(c(theme::line()))
                        .overflow_hidden()
                        .children([(false, tr!("This page")), (true, tr!("Whole book"))].into_iter().enumerate().map(|(i, (whole, label))| {
                            let on = setup.whole_book == whole;
                            div()
                                .id(("pages-scope", i))
                                .role(Role::RadioButton)
                                .aria_label(label)
                                .aria_selected(on)
                                .cursor_pointer()
                                .px(px(9.))
                                .py(px(3.))
                                .text_size(px(11.))
                                .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
                                .when(on, |d| d.bg(ca(theme::accent(), 0.2)).text_color(c(theme::text())))
                                .when(!on, |d| d.text_color(c(theme::muted())).hover(|d| d.text_color(c(theme::text_2()))))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                        if st.setup.whole_book != whole {
                                            st.setup.whole_book = whole;
                                            st.dirty = true;
                                            st.selected = 0;
                                        }
                                    }
                                    this.pages_refresh(cx);
                                }))
                                .child(label)
                                .test_support()
                        })),
                )
            })
            .child(div().flex_1())
            .child(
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
                        if let Some(Sheet::Pages(st)) = &mut this.sheet {
                            st.focus_mode = !st.focus_mode;
                        }
                        cx.notify();
                    }))
                    .child(if focus_mode { tr!("Show page setup") } else { tr!("Focus") })
                    .test_support(),
            )
            .child(
                button("pages-print", tr!("Print…"), false)
                    .on_click(cx.listener(|this, _, _, cx| this.pages_print(cx)))
                    .test_support(),
            )
            .child(
                button("pages-export-pdf", tr!("Export PDF…"), true)
                    .on_click(cx.listener(|this, _, w, cx| this.pages_export_pdf(w, cx)))
                    .test_support(),
            )
            .child(
                div()
                    .id("pages-close")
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

        // Left configuration rail (collapsible in Focus mode)
        let order = setup.order();
        let order_len = order.len();
        let config_rail = (!focus_mode).then(|| {
            div()
                .id("pages-config-rail")
                .w(px(292.))
                .flex_none()
                .h_full()
                .overflow_y_scroll()
                .pr(px(4.))
                .child(
                    div()
                        .w_full()
                        .pb(px(12.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        // Format & Paper Card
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
                                        .rounded_md()
                                        .border_1()
                                        .border_color(c(theme::line()))
                                        .overflow_hidden()
                                        .children([Style::Book, Style::Page, Style::Manuscript].into_iter().enumerate().map(|(i, s)| {
                                            let on = style == s;
                                            div()
                                                .id(("pages-style", i))
                                                .flex_1()
                                                .role(Role::RadioButton)
                                                .aria_label(style_label(s))
                                                .aria_selected(on)
                                                .cursor_pointer()
                                                .py(px(5.))
                                                .text_center()
                                                .text_size(px(11.5))
                                                .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
                                                .when(on, |d| d.bg(ca(theme::accent(), 0.22)).text_color(c(theme::text())))
                                                .when(!on, |d| d.text_color(c(theme::muted())).hover(|d| d.text_color(c(theme::text_2()))))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                                        st.setup.style = s.key().into();
                                                        st.dirty = true;
                                                    }
                                                    this.pages_refresh(cx);
                                                }))
                                                .child(style_label(s))
                                                .test_support()
                                        })),
                                )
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
                                                .when(on, |d| {
                                                    d.bg(ca(theme::accent(), 0.2))
                                                        .border_color(ca(theme::accent(), 0.55))
                                                        .text_color(c(theme::text()))
                                                })
                                                .when(!on, |d| {
                                                    d.bg(c(theme::bg_panel()))
                                                        .border_color(c(theme::line()))
                                                        .text_color(c(theme::muted()))
                                                        .hover(|d| d.text_color(c(theme::text_2())))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                                        st.setup.paper = p.key().into();
                                                        st.dirty = true;
                                                    }
                                                    this.pages_refresh(cx);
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
                                                            if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                                                st.setup.page_numbers = !st.setup.page_numbers;
                                                                st.dirty = true;
                                                            }
                                                            this.pages_refresh(cx);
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
                                                            if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                                                st.setup.file_titles = !st.setup.file_titles;
                                                                st.dirty = true;
                                                            }
                                                            this.pages_refresh(cx);
                                                        }))
                                                        .test_support(),
                                                ),
                                        ),
                                ),
                        )
                        // Page Types section header
                        .child(
                            div()
                                .flex_none()
                                .px(px(4.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(micro_label(tr!("PAGE TYPES & ORDER")))
                                .when(manuscript, |d| {
                                    d.child(div().text_size(px(10.)).text_color(c(theme::faint())).child(tr!("Book & Page")))
                                }),
                        )
                        // Interactive front-matter page cards
                        .children(order.into_iter().enumerate().map(|(i, fp)| {
                            let enabled = setup.is_enabled(fp);
                            let is_open = expanded == Some(fp);
                            let disabled_by_manuscript = manuscript && fp != FrontPage::TitlePage;
                            let label = pages::front_page_label(fp);

                            let editor_body: Option<AnyElement> = is_open.then(|| match fp {
                                FrontPage::TitlePage => div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Title"))).child(field_box("pages-f-title", &title_f, 30., cx)))
                                    .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Subtitle"))).child(field_box("pages-f-subtitle", &subtitle_f, 30., cx)))
                                    .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Author"))).child(field_box("pages-f-author", &author_f, 30., cx)))
                                    .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Credit / Byline"))).child(field_box("pages-f-byline", &byline_f, 30., cx)))
                                    .into_any_element(),
                                FrontPage::TableOfContents => div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Heading"))).child(field_box("pages-f-toc", &toc_title_f, 30., cx)))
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
                                    .child(field_box("pages-f-dedication", &dedication_f, 64., cx))
                                    .into_any_element(),
                                FrontPage::Epigraph => div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Quote"))).child(field_box("pages-f-epigraph", &epigraph_f, 70., cx)))
                                    .child(div().flex().flex_col().gap(px(3.)).child(micro_label(tr!("Attribution"))).child(field_box("pages-f-epigraph-author", &epigraph_author_f, 30., cx)))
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
                                                    if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                                        st.expanded = if st.expanded == Some(fp) { None } else { Some(fp) };
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(
                                                    div()
                                                        .size(px(6.))
                                                        .rounded_full()
                                                        .bg(if enabled && !disabled_by_manuscript { c(theme::accent()) } else { c(theme::line()) }),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .truncate()
                                                        .text_size(px(12.))
                                                        .text_color(if enabled { c(theme::text()) } else { c(theme::muted()) })
                                                        .child(label),
                                                )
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
                                                        if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                                            if st.setup.move_front(fp, -1) {
                                                                st.dirty = true;
                                                            }
                                                        }
                                                        this.pages_refresh(cx);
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
                                                        if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                                            if st.setup.move_front(fp, 1) {
                                                                st.dirty = true;
                                                            }
                                                        }
                                                        this.pages_refresh(cx);
                                                    }))
                                                    .child("↓")
                                                    .test_support(),
                                            )
                                        })
                                        .child(
                                            mini_toggle(("pages-front-toggle", i), enabled, label)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                                        let next = !st.setup.is_enabled(fp);
                                                        st.setup.set_enabled(fp, next);
                                                        if next {
                                                            st.expanded = Some(fp);
                                                        }
                                                        st.dirty = true;
                                                    }
                                                    this.pages_refresh(cx);
                                                }))
                                                .test_support(),
                                        ),
                                )
                                .when_some(editor_body, |d, body| {
                                    d.child(div().px(px(11.)).pb(px(11.)).pt(px(4.)).border_t_1().border_color(ca(theme::line(), 0.7)).child(body))
                                })
                        })),
                )
                .test_support()
        });

        // Shadow for white paper sheets on the proof table.
        let shadow = vec![BoxShadow {
            color: ca(theme::shadow(), theme::palette().shadow_alpha.max(0.22)),
            offset: point(px(0.), px(6.)),
            blur_radius: px(18.),
            spread_radius: px(-2.),
            inset: false,
        }];

        let page_card = |idx: usize, card_w: f32, active: bool, show_caption: bool, cx: &mut Context<Self>| -> AnyElement {
            let card_h = (card_w * aspect).round();
            let img_opt = thumbs.get(&(idx, thumb_px)).cloned();
            let kind = pdf.as_ref().map_or(crate::pdf::PageKind::Body, |p| p.page_kind(idx));
            let caption = match pages::page_kind_label(kind) {
                Some(tag) => format!("{} · {tag}", idx + 1),
                None => format!("{}", idx + 1),
            };
            let click_single = active && mode == ViewMode::Grid;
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
                .on_click(cx.listener(move |this, _, _, cx| this.pages_select(idx, click_single, cx)))
                .child(
                    div()
                        .w(px(card_w))
                        .h(px(card_h))
                        .rounded(px(3.))
                        .overflow_hidden()
                        .bg(gpui_kit::white())
                        .border_1()
                        .border_color(if active { c(theme::accent()) } else { ca(theme::line(), 0.9) })
                        .shadow(shadow.clone())
                        .when_some(img_opt, |d, image| d.child(img(ImageSource::Render(image)).size_full()))
                        .when(!thumbs.contains_key(&(idx, thumb_px)), |d| {
                            d.flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.))
                                .text_color(rgb(0x888888))
                                .child(format!("{}", idx + 1))
                        }),
                )
                .when(show_caption, |d| {
                    d.child(
                        div()
                            .max_w(px(card_w))
                            .truncate()
                            .text_size(px(10.5))
                            .text_color(if active { c(theme::accent()) } else { c(theme::muted()) })
                            .child(caption),
                    )
                })
                .test_support()
                .into_any_element()
        };

        // Right Proof Table Canvas
        let vp = window.viewport_size();
        let canvas_h = (f32::from(vp.height) - 210.).max(260.);
        let canvas_w = (f32::from(vp.width) - 80. - if focus_mode { 0. } else { 310. }).max(280.);

        let proof_inner: AnyElement = if total_pages == 0 {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c(theme::muted()))
                .child(tr!("Setting the pages…"))
                .into_any_element()
        } else {
            match mode {
                ViewMode::Grid => {
                    let card_w = (290. * zoom as f32 / 100.).clamp(112., 460.);
                    let pages_el: Vec<AnyElement> = (0..total_pages).map(|i| page_card(i, card_w, i == selected, true, cx)).collect();
                    div()
                        .id("pages-grid")
                        .size_full()
                        .overflow_y_scroll()
                        .p(px(20.))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .justify_center()
                                .gap(px(20.))
                                .children(pages_el),
                        )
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

                    let blank_placeholder = div()
                        .w(px(card_w))
                        .h(px(card_h))
                        .rounded(px(3.))
                        .border_1()
                        .border_dashed()
                        .border_color(ca(theme::line(), 0.7));

                    div()
                        .id("pages-spread")
                        .size_full()
                        .overflow_y_scroll()
                        .p(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(16.))
                        .child(
                            div()
                                .id("pages-spread-prev")
                                .role(Role::Button)
                                .aria_label(tr!("Previous"))
                                .cursor_pointer()
                                .size(px(32.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(18.))
                                .text_color(if can_prev { c(theme::text_2()) } else { c(theme::faint()) })
                                .when(can_prev, |d| {
                                    d.hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                        .on_click(cx.listener(move |this, _, _, cx| this.pages_select(prev_target, false, cx)))
                                })
                                .child("‹")
                                .test_support(),
                        )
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
                        .child(
                            div()
                                .id("pages-spread-next")
                                .role(Role::Button)
                                .aria_label(tr!("Next"))
                                .cursor_pointer()
                                .size(px(32.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(18.))
                                .text_color(if can_next { c(theme::text_2()) } else { c(theme::faint()) })
                                .when(can_next, |d| {
                                    d.hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                        .on_click(cx.listener(move |this, _, _, cx| this.pages_select(next_target, false, cx)))
                                })
                                .child("›")
                                .test_support(),
                        )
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
                        .size_full()
                        .overflow_y_scroll()
                        .p(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(18.))
                        .child(
                            div()
                                .id("pages-single-prev")
                                .role(Role::Button)
                                .aria_label(tr!("Previous"))
                                .cursor_pointer()
                                .size(px(34.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(18.))
                                .text_color(if can_prev { c(theme::text_2()) } else { c(theme::faint()) })
                                .when(can_prev, |d| {
                                    d.hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                        .on_click(cx.listener(move |this, _, _, cx| this.pages_select(selected.saturating_sub(1), false, cx)))
                                })
                                .child("‹")
                                .test_support(),
                        )
                        .child(page_card(selected, card_w, false, true, cx))
                        .child(
                            div()
                                .id("pages-single-next")
                                .role(Role::Button)
                                .aria_label(tr!("Next"))
                                .cursor_pointer()
                                .size(px(34.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(18.))
                                .text_color(if can_next { c(theme::text_2()) } else { c(theme::faint()) })
                                .when(can_next, |d| {
                                    d.hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                        .on_click(cx.listener(move |this, _, _, cx| this.pages_select(selected + 1, false, cx)))
                                })
                                .child("›")
                                .test_support(),
                        )
                        .test_support()
                        .into_any_element()
                }
            }
        };

        let proof_canvas = div()
            .id("pages-canvas")
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded_xl()
            .bg(ca(theme::bg(), 0.92))
            .border_1()
            .border_color(c(theme::line()))
            .overflow_hidden()
            .when(busy && total_pages > 0, |d| d.opacity(0.8))
            .child(proof_inner)
            .test_support();

        // Clean bottom bar (page count · words · view mode · zoom)
        let page_status = if total_pages == 0 {
            tr!("Setting the pages…").to_string()
        } else {
            trn!(
                "Page {page} of {n}",
                "Page {page} of {n}",
                total_pages,
                page = selected + 1,
                n = group_thousands(total_pages)
            )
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
            .border_t_1()
            .border_color(c(theme::line()))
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
                    .child(paper.label()),
            )
            .child(
                div()
                    .flex()
                    .rounded_md()
                    .border_1()
                    .border_color(c(theme::line()))
                    .overflow_hidden()
                    .children(view_modes.into_iter().enumerate().map(|(i, (m, label))| {
                        let on = mode == m;
                        div()
                            .id(("pages-view-mode", i))
                            .role(Role::RadioButton)
                            .aria_label(label)
                            .aria_selected(on)
                            .cursor_pointer()
                            .px(px(10.))
                            .py(px(3.))
                            .text_size(px(11.5))
                            .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
                            .when(on, |d| d.bg(ca(theme::accent(), 0.22)).text_color(c(theme::text())))
                            .when(!on, |d| d.text_color(c(theme::muted())).hover(|d| d.text_color(c(theme::text_2()))))
                            .on_click(cx.listener(move |this, _, _, cx| this.pages_set_mode(m, cx)))
                            .child(label)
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
                            .on_click(cx.listener(|this, _, _, cx| this.pages_step_zoom(-1, cx)))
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
                                if let Some(Sheet::Pages(st)) = &mut this.sheet {
                                    st.zoom = if st.mode == ViewMode::Grid { 65 } else { 100 };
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
                            .on_click(cx.listener(|this, _, _, cx| this.pages_step_zoom(1, cx)))
                            .child("+")
                            .test_support(),
                    ),
            );

        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(14.))
                    .children(config_rail)
                    .child(proof_canvas),
            )
            .child(bottom_bar)
            .into_any_element();

        (title_bar, body)
    }
}
