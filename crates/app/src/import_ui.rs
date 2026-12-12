//! The Import sheet: inspect a `.docx`, `.odt`, `.epub`, `.html`, `.rtf`, `.md`, `.txt`, `.doc`,
//! or `.pdf` file, adjust title/author/chapter-splitting/comments, preview the resulting chapters,
//! and import directly into a Dostoevsky Book project or single Markdown document.

use std::path::{Path, PathBuf};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use l10n::{tr, trn};

use crate::actions::{Cancel, Confirm, ImportDocument};
use crate::import::{self, ImportKind, ImportedDoc, SplitMode, WriteOptions};
use crate::prefs::Prefs;
use crate::sheets::{button, group_thousands, Sheet};
use crate::theme::{self, c, ca};
use crate::view::{Mode, TextView, ViewEvent};
use crate::workspace::Workspace;

pub struct ImportForm {
    pub doc: ImportedDoc,
    pub title: Entity<TextView>,
    pub author: Entity<TextView>,
    pub kind: ImportKind,
    pub split: SplitMode,
    pub include_comments: bool,
    pub destination: PathBuf,
    pub error: Option<String>,
    _subs: Vec<Subscription>,
}

fn tilde(path: &Path) -> String {
    match crate::platform::home() {
        Some(home) if path.starts_with(&home) => format!("~/{}", path.strip_prefix(&home).unwrap_or(path).display()).trim_end_matches('/').to_string(),
        _ => path.display().to_string(),
    }
}

fn label(t: &'static str) -> Div {
    div().pt_3().pb_1().text_size(px(10.)).text_color(c(theme::faint())).child(t)
}

fn field_box(id: &'static str, field: &Entity<TextView>, cx: &App) -> impl IntoElement {
    let focus = field.read(cx).focus.clone();
    div()
        .id(id)
        .w_full()
        .min_h(px(30.))
        .px(px(9.))
        .py(px(5.))
        .rounded_md()
        .bg(c(theme::bg()))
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

impl Workspace {
    pub fn import_document(&mut self, _: &ImportDocument, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_import_file(window, cx);
    }

    pub(crate) fn pick_import_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("Import").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.open_import_path(path, window, cx));
        })
        .detach();
    }

    pub(crate) fn open_import_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.flash_status(tr!("Reading file…"), cx);
        cx.spawn_in(window, async move |this, cx| {
            let parsed = cx.background_spawn(async move { import::load_path(&path) }).await;
            let _ = this.update_in(cx, |this, window, cx| match parsed {
                Ok(doc) => this.open_import_sheet(doc, window, cx),
                Err(msg) => this.flash_status(msg, cx),
            });
        })
        .detach();
    }

    pub(crate) fn open_import_sheet(&mut self, doc: ImportedDoc, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        let make_field = |text: &str, placeholder: &'static str, cx: &mut Context<Self>| {
            let model = model.clone();
            let text = text.to_string();
            cx.new(move |cx| {
                let mut f = TextView::new(Mode::Field, model, cx);
                f.placeholder = placeholder.into();
                f.set_field_text(&text, cx);
                f
            })
        };
        let title_f = make_field(&doc.title, tr!("title"), cx);
        let author_f = make_field(&doc.author, tr!("author"), cx);
        let mut subs = Vec::new();
        for f in [&title_f, &author_f] {
            subs.push(cx.subscribe_in(f, window, |this, _, e: &ViewEvent, window, cx| match e {
                ViewEvent::Confirm => this.confirm_import(window, cx),
                ViewEvent::Cancel => this.close_sheet(window, cx),
                ViewEvent::Edited => cx.notify(),
                _ => {}
            }));
        }

        let split = doc.recommended_split();
        let preview_chapters = import::plan_chapters(&doc, split, &doc.title);
        let kind = if preview_chapters.len() > 1 { ImportKind::BookProject } else { ImportKind::SingleDocument };
        let include_comments = doc.comment_count() > 0;
        let destination = Prefs::get(cx)
            .default_folder
            .clone()
            .or_else(|| doc.source_path.parent().map(Path::to_path_buf))
            .or_else(|| crate::platform::home().map(|h| h.join("Documents")))
            .unwrap_or_else(|| PathBuf::from("."));

        let form = ImportForm {
            doc,
            title: title_f,
            author: author_f,
            kind,
            split,
            include_comments,
            destination,
            error: None,
            _subs: subs,
        };
        self.open_sheet(Sheet::Import(Box::new(form)), window, cx);
    }

    fn import_form(&mut self) -> Option<&mut ImportForm> {
        match &mut self.sheet {
            Some(Sheet::Import(f)) => Some(f),
            _ => None,
        }
    }

    fn choose_import_destination(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr!("Choose").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(dir) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(f) = this.import_form() {
                    f.destination = dir;
                    f.error = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn confirm_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Sheet::Import(f)) = &self.sheet else { return };
        let title = f.title.read(cx).field_text().trim().to_string();
        let author = f.author.read(cx).field_text().trim().to_string();
        let opts = WriteOptions {
            destination: &f.destination,
            title: &title,
            author: &author,
            kind: f.kind,
            split: f.split,
            include_comments: f.include_comments,
        };
        let result = import::write_import(&f.doc, &opts);
        let kind = f.kind;
        match result {
            Ok((target, count)) => {
                self.close_sheet(window, cx);
                let msg = match kind {
                    ImportKind::BookProject => trn!("Imported {n} chapter", "Imported {n} chapters", count, n = count),
                    ImportKind::SingleDocument => tr!("Imported document").to_string(),
                };
                self.flash_status(msg, cx);
                cx.defer(move |cx| match kind {
                    ImportKind::BookProject => crate::open_project(target, cx),
                    ImportKind::SingleDocument => crate::open_path(target, cx),
                });
            }
            Err(e) => {
                if let Some(f) = self.import_form() {
                    f.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    pub(crate) fn render_import(&mut self, _: &mut Window, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let Some(Sheet::Import(f)) = &self.sheet else { return (div().into_any_element(), div().into_any_element()) };
        let title_text = f.title.read(cx).field_text().trim().to_string();
        let effective_title = if title_text.is_empty() { f.doc.title.clone() } else { title_text };
        let split_for_plan = if f.kind == ImportKind::BookProject { f.split } else { SplitMode::None };
        let chapters = import::plan_chapters(&f.doc, split_for_plan, &effective_title);
        let total_words: usize = chapters.iter().map(|ch| ch.words).sum();
        let comment_total = f.doc.comment_count();
        let badge = f.doc.format.map_or("DOC", import::ImportFormat::badge);
        let source_name = f.doc.source_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let warning = f.doc.warning.clone();
        let error = f.error.clone();
        let kind = f.kind;
        let split = f.split;
        let include_comments = f.include_comments;
        let dest_shown = tilde(&f.destination);
        let title_f = f.title.clone();
        let author_f = f.author.clone();

        let title_bar = div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().font_family(theme::hand()).text_size(theme::hand_px(25.)).text_color(c(theme::accent())).child(tr!("Import")))
            .child(
                div()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(4.))
                    .bg(ca(theme::accent(), 0.14))
                    .border_1()
                    .border_color(ca(theme::accent(), 0.35))
                    .text_size(px(10.))
                    .text_color(c(theme::accent()))
                    .child(badge),
            )
            .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(c(theme::muted())).child(source_name))
            .child(
                div()
                    .id("import-close")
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

        let kind_options = [
            (ImportKind::BookProject, tr!("Book project"), tr!("Folder with chapters")),
            (ImportKind::SingleDocument, tr!("Single document"), tr!("One Markdown file")),
        ];

        let controls = div()
            .id("import-controls")
            .w(px(340.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .pr_5()
            .border_r_1()
            .border_color(c(theme::line()))
            .child(
                div()
                    .id("import-controls-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when_some(warning, |d, w| {
                                d.child(
                                    div()
                                        .mb_2()
                                        .p(px(10.))
                                        .rounded_lg()
                                        .bg(ca(theme::accent(), 0.08))
                                        .border_1()
                                        .border_color(ca(theme::accent(), 0.3))
                                        .text_size(px(11.))
                                        .line_height(px(16.))
                                        .text_color(c(theme::text_2()))
                                        .child(w),
                                )
                            })
                            .child(label(tr!("TITLE")))
                            .child(field_box("import-title", &title_f, cx))
                            .child(label(tr!("AUTHOR")))
                            .child(field_box("import-author", &author_f, cx))
                            .child(label(tr!("IMPORT AS")))
                            .child(
                                div()
                                    .flex()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(c(theme::line()))
                                    .overflow_hidden()
                                    .children(kind_options.into_iter().enumerate().map(|(i, (k, name, sub))| {
                                        let on = kind == k;
                                        div()
                                            .id(("import-kind", i))
                                            .flex_1()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .py(px(6.))
                                            .px(px(6.))
                                            .cursor_pointer()
                                            .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
                                            .when(on, |d| d.bg(ca(theme::accent(), 0.22)))
                                            .when(!on, |d| d.hover(|d| d.bg(ca(theme::accent(), 0.08))))
                                            .role(Role::RadioButton)
                                            .aria_label(name)
                                            .aria_selected(on)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(f) = this.import_form() {
                                                    f.kind = k;
                                                    f.error = None;
                                                }
                                                cx.notify();
                                            }))
                                            .child(div().text_size(px(12.)).text_color(if on { c(theme::text()) } else { c(theme::text_2()) }).child(name))
                                            .child(div().text_size(px(10.)).text_color(c(theme::muted())).child(sub))
                                            .test_support()
                                    })),
                            )
                            .when(kind == ImportKind::BookProject, |d| {
                                d.child(label(tr!("SPLIT CHAPTERS BY"))).child(
                                    div()
                                        .grid()
                                        .grid_cols(2)
                                        .gap(px(6.))
                                        .children(SplitMode::ALL.into_iter().enumerate().map(|(i, m)| {
                                            let on = split == m;
                                            div()
                                                .id(("import-split", i))
                                                .role(Role::RadioButton)
                                                .aria_label(m.label())
                                                .aria_selected(on)
                                                .cursor_pointer()
                                                .px(px(9.))
                                                .py(px(6.))
                                                .rounded_md()
                                                .border_1()
                                                .border_color(if on { c(theme::accent()) } else { c(theme::line()) })
                                                .bg(if on { ca(theme::accent(), 0.14) } else { c(theme::bg()) })
                                                .text_size(px(11.5))
                                                .text_color(if on { c(theme::text()) } else { c(theme::text_2()) })
                                                .hover(|d| d.border_color(ca(theme::accent(), 0.6)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(f) = this.import_form() {
                                                        f.split = m;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(m.label())
                                                .test_support()
                                        })),
                                )
                            })
                            .when(comment_total > 0, |d| {
                                let label_txt = trn!("Import {n} comment", "Import {n} comments", comment_total, n = comment_total);
                                d.child(
                                    div()
                                        .mt_3()
                                        .py(px(6.))
                                        .border_t_1()
                                        .border_b_1()
                                        .border_color(c(theme::line()))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(div().text_size(px(12.)).text_color(c(theme::text())).child(label_txt))
                                        .child(crate::sheets::toggle_with("import-comments", include_comments, {
                                            let ws = cx.entity().downgrade();
                                            move |cx, v| {
                                                let _ = ws.update(cx, |this, cx| {
                                                    if let Some(f) = this.import_form() {
                                                        f.include_comments = v;
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })),
                                )
                            })
                            .child(label(tr!("SAVE IN")))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .px(px(9.))
                                            .py(px(6.))
                                            .rounded_md()
                                            .bg(c(theme::bg()))
                                            .border_1()
                                            .border_color(c(theme::line()))
                                            .text_size(px(11.5))
                                            .text_color(c(theme::text_2()))
                                            .child(dest_shown),
                                    )
                                    .child(
                                        button("import-choose-dest", tr!("Choose…"), false)
                                            .on_click(cx.listener(|this, _, w, cx| this.choose_import_destination(w, cx)))
                                            .test_support(),
                                    ),
                            )
                            .when_some(error, |d, err| {
                                d.child(div().mt_2().text_size(px(11.5)).text_color(c(theme::accent())).child(err))
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(c(theme::line()))
                    .child(
                        div()
                            .id("import-cancel")
                            .text_color(c(theme::muted()))
                            .cursor_pointer()
                            .hover(|d| d.text_color(c(theme::text_2())))
                            .on_click(cx.listener(|this, _, w, cx| this.close_sheet(w, cx)))
                            .child(tr!("Cancel"))
                            .test_support(),
                    )
                    .child(div().flex_1())
                    .child(
                        button("import-pick-another", tr!("Other file…"), false)
                            .on_click(cx.listener(|this, _, w, cx| this.pick_import_file(w, cx)))
                            .test_support(),
                    )
                    .child(
                        button(
                            "import-confirm",
                            if kind == ImportKind::BookProject { tr!("Import Book") } else { tr!("Import Document") },
                            true,
                        )
                        .on_click(cx.listener(|this, _, w, cx| this.confirm_import(w, cx)))
                        .test_support(),
                    ),
            );

        // Right live chapter plan preview
        let summary = format!(
            "{} · {}",
            trn!("{n} chapter", "{n} chapters", chapters.len(), n = chapters.len()),
            trn!("{n} word", "{n} words", total_words, n = group_thousands(total_words))
        );
        let mut last_part: Option<String> = None;
        let mut cards: Vec<AnyElement> = Vec::new();
        for (i, ch) in chapters.iter().enumerate() {
            if ch.part != last_part {
                last_part = ch.part.clone();
                if let Some(part) = &ch.part {
                    cards.push(
                        div()
                            .flex_none()
                            .pt(if i > 0 { px(8.) } else { px(0.) })
                            .pb(px(2.))
                            .text_size(px(10.5))
                            .text_color(c(theme::accent()))
                            .child(part.clone())
                            .into_any_element(),
                    );
                }
            }
            let ch_comments = ch.comments.len();
            cards.push(
                div()
                    .id(("import-chapter-row", i))
                    .flex_none()
                    .p(px(11.))
                    .rounded_lg()
                    .bg(c(theme::bg()))
                    .border_1()
                    .border_color(c(theme::line()))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(c(theme::text())).child(ch.title.clone()))
                            .when(include_comments && ch_comments > 0, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded_sm()
                                        .bg(ca(theme::accent(), 0.14))
                                        .text_size(px(10.))
                                        .text_color(c(theme::accent()))
                                        .child(trn!("{n} comment", "{n} comments", ch_comments, n = ch_comments)),
                                )
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(c(theme::muted()))
                                    .child(trn!("{n} word", "{n} words", ch.words, n = group_thousands(ch.words))),
                            ),
                    )
                    .child(div().truncate().text_size(px(10.5)).text_color(c(theme::faint())).child(ch.filename.clone()))
                    .when(!ch.preview.is_empty(), |d| {
                        d.child(div().pt(px(2.)).text_size(px(11.5)).line_height(px(16.)).text_color(c(theme::text_2())).child(ch.preview.clone()))
                    })
                    .test_support()
                    .into_any_element(),
            );
        }

        let preview = div()
            .id("import-preview")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(10.5)).text_color(c(theme::faint())).child(tr!("CHAPTER PREVIEW")))
                    .child(div().text_size(px(11.5)).text_color(c(theme::muted())).child(summary)),
            )
            .child(
                div()
                    .id("import-chapter-list")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .rounded_xl()
                    .bg(ca(theme::bg(), 0.72))
                    .border_1()
                    .border_color(c(theme::line()))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("import-chapter-scroll")
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scroll()
                            .p(px(12.))
                            .child(div().w_full().flex().flex_col().gap(px(8.)).children(cards)),
                    ),
            );

        let body = div()
            .id("import-sheet")
            .key_context("Import")
            .on_action(cx.listener(|this, _: &Confirm, w, cx| this.confirm_import(w, cx)))
            .on_action(cx.listener(|this, _: &Cancel, w, cx| this.close_sheet(w, cx)))
            .size_full()
            .flex()
            .gap_5()
            .child(controls)
            .child(preview)
            .into_any_element();

        (title_bar, body)
    }
}
