//! The Characters studio sheet: Manuskript's cast & snowflake character system reimagined in
//! Dostoevsky's calm editorial design.

use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use l10n::{tr, trc, trn};

use crate::actions::ShowCharacters;
use crate::characters::{self, Character, CharacterBook, CharacterTrait, Importance, SWATCHES};
use crate::sheets::{button, Sheet};
use crate::theme::{self, c, ca};
use crate::view::{Mode, TextView, ViewEvent};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CharactersSection {
    #[default]
    Overview,
    Traits,
    Notes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportanceFilter {
    #[default]
    All,
    Only(Importance),
}

impl ImportanceFilter {
    fn as_option(self) -> Option<Importance> {
        match self {
            ImportanceFilter::All => None,
            ImportanceFilter::Only(imp) => Some(imp),
        }
    }
}

struct DetailFields {
    name: Entity<TextView>,
    role: Entity<TextView>,
    summary_line: Entity<TextView>,
    motivation: Entity<TextView>,
    goal: Entity<TextView>,
    conflict: Entity<TextView>,
    epiphany: Entity<TextView>,
    summary_full: Entity<TextView>,
    notes: Entity<TextView>,
    traits: Vec<(Entity<TextView>, Entity<TextView>)>,
    _subs: Vec<Subscription>,
}

pub struct CharacterEditor {
    pub book: CharacterBook,
    pub storage: Option<PathBuf>,
    pub in_project: bool,
    pub selected: Option<String>,
    pub section: CharactersSection,
    pub filter: ImportanceFilter,
    pub search: Entity<TextView>,
    pub confirm_delete: Option<String>,
    pub dirty: bool,
    /// Cached `(character_name, mentions_in_page, mentions_in_book)`.
    mentions: Option<(String, usize, Option<usize>)>,
    fields: Option<DetailFields>,
    _search_sub: Subscription,
}

impl CharacterEditor {
    pub fn save_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(path) = &self.storage {
            if self.book.save(path).is_ok() {
                self.dirty = false;
            }
        } else {
            self.dirty = false;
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

/// Editorial input box: clicking anywhere inside its padding focuses the inner `TextView`.
fn field_box(id: impl Into<ElementId>, field: &Entity<TextView>, min_h: f32, accent: Option<u32>, cx: &App) -> impl IntoElement {
    let focus = field.read(cx).focus.clone();
    div()
        .id(id)
        .w_full()
        .min_h(px(min_h))
        .px(px(10.))
        .py(px(6.))
        .rounded_md()
        .bg(c(theme::bg_raised()))
        .border_1()
        .border_color(accent.map_or_else(|| c(theme::line()), |hex| ca(hex, 0.32)))
        .hover(|d| d.border_color(accent.map_or_else(|| c(theme::muted()), |hex| ca(hex, 0.6))))
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.focus(&focus, cx);
        })
        .child(field.clone())
        .test_support()
}

/// Borderless editorial input (for hero title / role) that blends into the card until hovered.
fn bare_field(id: impl Into<ElementId>, field: &Entity<TextView>, cx: &App) -> impl IntoElement {
    let focus = field.read(cx).focus.clone();
    div()
        .id(id)
        .w_full()
        .px(px(8.))
        .py(px(4.))
        .rounded_md()
        .bg(ca(theme::bg_raised(), 0.7))
        .border_1()
        .border_color(ca(theme::line(), 0.7))
        .hover(|d| d.border_color(c(theme::muted())))
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.focus(&focus, cx);
        })
        .child(field.clone())
        .test_support()
}

fn micro_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(10.))
        .text_color(c(theme::muted()))
        .child(text.into())
}

fn monogram(initials: String, color: u32, size_px: f32, text_px: f32, radius: f32) -> Div {
    div()
        .flex_none()
        .size(px(size_px))
        .rounded(px(radius))
        .bg(ca(color, 0.16))
        .border_1()
        .border_color(ca(color, 0.45))
        .flex()
        .items_center()
        .justify_center()
        .font_family(theme::hand())
        .text_size(theme::hand_px(text_px))
        .text_color(c(color))
        .child(initials)
}

impl Workspace {
    pub fn show_characters(&mut self, _: &ShowCharacters, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.sheet, Some(Sheet::Characters(_))) {
            self.close_sheet(window, cx);
            return;
        }
        self.open_characters(window, cx);
    }

    pub fn open_characters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project_root = self.project_root().map(std::path::Path::to_path_buf);
        let doc_path = self.model.read(cx).path.clone();
        let storage = characters::storage_path(project_root.as_deref(), doc_path.as_deref());
        let book = storage.as_deref().map(CharacterBook::load).unwrap_or_default();
        let selected = book.characters.first().map(|c| c.id.clone());

        let search = make_field(self.model.clone(), "", tr!("Filter characters…"), false, cx);
        let search_sub = cx.subscribe_in(&search, window, |this, field, event, window, cx| match event {
            ViewEvent::Edited => cx.notify(),
            ViewEvent::Cancel => {
                if !field.read(cx).field_text().is_empty() {
                    field.update(cx, |f, cx| f.set_field_text("", cx));
                    cx.notify();
                } else {
                    this.close_sheet(window, cx);
                }
            }
            _ => {}
        });

        let editor = CharacterEditor {
            book,
            storage,
            in_project: project_root.is_some(),
            selected: selected.clone(),
            section: CharactersSection::Overview,
            filter: ImportanceFilter::All,
            search,
            confirm_delete: None,
            dirty: false,
            mentions: None,
            fields: None,
            _search_sub: search_sub,
        };
        self.open_sheet(Sheet::Characters(Box::new(editor)), window, cx);
        if let Some(id) = selected {
            self.characters_bind_fields(&id, window, cx);
        }
    }

    pub(crate) fn flush_characters(&mut self) {
        if let Some(Sheet::Characters(editor)) = &mut self.sheet {
            editor.save_if_dirty();
        }
    }

    fn characters_bind_fields(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        let ch = {
            let Some(Sheet::Characters(editor)) = &self.sheet else { return };
            editor.book.get(id).cloned()
        };
        let Some(ch) = ch else {
            if let Some(Sheet::Characters(editor)) = &mut self.sheet {
                editor.fields = None;
                editor.mentions = None;
            }
            return;
        };

        let name = make_field(model.clone(), &ch.name, tr!("Character name"), false, cx);
        let role = make_field(model.clone(), &ch.role, tr!("Role or archetype (e.g. Protagonist, Detective…)"), false, cx);
        let summary_line = make_field(model.clone(), &ch.summary_line, tr!("One-sentence essence of this character…"), true, cx);
        let motivation = make_field(model.clone(), &ch.motivation, tr!("What drives them at their core?"), true, cx);
        let goal = make_field(model.clone(), &ch.goal, tr!("What do they want to achieve?"), true, cx);
        let conflict = make_field(model.clone(), &ch.conflict, tr!("What stands in their way?"), true, cx);
        let epiphany = make_field(model.clone(), &ch.epiphany, tr!("How do they change or what do they learn?"), true, cx);
        let summary_full = make_field(model.clone(), &ch.summary_full, tr!("A paragraph outlining their arc in the story…"), true, cx);
        let notes = make_field(model.clone(), &ch.notes, tr!("Backstory, voice, key scenes, research notes…"), true, cx);

        let mut subs = Vec::new();
        let bind_str = |field: &Entity<TextView>,
                        subs: &mut Vec<Subscription>,
                        setter: fn(&mut Character, String),
                        reset_mentions: bool,
                        window: &mut Window,
                        cx: &mut Context<Self>| {
            let cid = id.to_string();
            subs.push(cx.subscribe_in(field, window, move |this, field, event, window, cx| match event {
                ViewEvent::Edited => {
                    let val = field.read(cx).field_text().to_string();
                    if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                        if let Some(c) = ed.book.get_mut(&cid) {
                            setter(c, val);
                            ed.dirty = true;
                            if reset_mentions {
                                ed.mentions = None;
                            }
                        }
                    }
                    cx.notify();
                }
                ViewEvent::Cancel => this.close_sheet(window, cx),
                _ => {}
            }));
        };

        bind_str(&name, &mut subs, |c, v| c.name = v, true, window, cx);
        bind_str(&role, &mut subs, |c, v| c.role = v, false, window, cx);
        bind_str(&summary_line, &mut subs, |c, v| c.summary_line = v, false, window, cx);
        bind_str(&motivation, &mut subs, |c, v| c.motivation = v, false, window, cx);
        bind_str(&goal, &mut subs, |c, v| c.goal = v, false, window, cx);
        bind_str(&conflict, &mut subs, |c, v| c.conflict = v, false, window, cx);
        bind_str(&epiphany, &mut subs, |c, v| c.epiphany = v, false, window, cx);
        bind_str(&summary_full, &mut subs, |c, v| c.summary_full = v, false, window, cx);
        bind_str(&notes, &mut subs, |c, v| c.notes = v, false, window, cx);

        let mut traits = Vec::with_capacity(ch.traits.len());
        for (i, tr_item) in ch.traits.iter().enumerate() {
            let k = make_field(model.clone(), &tr_item.name, tr!("Trait name"), false, cx);
            let v = make_field(model.clone(), &tr_item.value, tr!("Details…"), true, cx);
            let cid_k = id.to_string();
            subs.push(cx.subscribe_in(&k, window, move |this, field, event, window, cx| match event {
                ViewEvent::Edited => {
                    let val = field.read(cx).field_text().to_string();
                    if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                        if let Some(t) = ed.book.get_mut(&cid_k).and_then(|c| c.traits.get_mut(i)) {
                            t.name = val;
                            ed.dirty = true;
                        }
                    }
                    cx.notify();
                }
                ViewEvent::Cancel => this.close_sheet(window, cx),
                _ => {}
            }));
            let cid_v = id.to_string();
            subs.push(cx.subscribe_in(&v, window, move |this, field, event, window, cx| match event {
                ViewEvent::Edited => {
                    let val = field.read(cx).field_text().to_string();
                    if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                        if let Some(t) = ed.book.get_mut(&cid_v).and_then(|c| c.traits.get_mut(i)) {
                            t.value = val;
                            ed.dirty = true;
                        }
                    }
                    cx.notify();
                }
                ViewEvent::Cancel => this.close_sheet(window, cx),
                _ => {}
            }));
            traits.push((k, v));
        }

        if let Some(Sheet::Characters(editor)) = &mut self.sheet {
            editor.fields = Some(DetailFields {
                name,
                role,
                summary_line,
                motivation,
                goal,
                conflict,
                epiphany,
                summary_full,
                notes,
                traits,
                _subs: subs,
            });
            editor.mentions = None;
        }
    }

    fn characters_select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Sheet::Characters(editor)) = &mut self.sheet {
            if editor.selected.as_deref() == Some(id.as_str()) {
                return;
            }
            editor.save_if_dirty();
            editor.selected = Some(id.clone());
            editor.confirm_delete = None;
        }
        self.characters_bind_fields(&id, window, cx);
        cx.notify();
    }

    fn characters_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = {
            let Some(Sheet::Characters(editor)) = &mut self.sheet else { return };
            editor.save_if_dirty();
            let imp = editor.filter.as_option().unwrap_or(Importance::Main);
            let id = editor.book.add(imp);
            editor.selected = Some(id.clone());
            editor.section = CharactersSection::Overview;
            editor.confirm_delete = None;
            editor.dirty = true;
            editor.save_if_dirty();
            id
        };
        self.characters_bind_fields(&id, window, cx);
        if let Some(Sheet::Characters(editor)) = &self.sheet {
            if let Some(f) = &editor.fields {
                let focus = f.name.read(cx).focus.clone();
                window.focus(&focus, cx);
            }
        }
        cx.notify();
    }

    fn characters_duplicate(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let new_id = {
            let Some(Sheet::Characters(editor)) = &mut self.sheet else { return };
            editor.save_if_dirty();
            let Some(new_id) = editor.book.duplicate(id) else { return };
            editor.selected = Some(new_id.clone());
            editor.confirm_delete = None;
            editor.dirty = true;
            editor.save_if_dirty();
            new_id
        };
        self.characters_bind_fields(&new_id, window, cx);
        cx.notify();
    }

    fn characters_delete(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let next = {
            let Some(Sheet::Characters(editor)) = &mut self.sheet else { return };
            let pos = editor.book.characters.iter().position(|c| c.id == id);
            if !editor.book.remove(id) {
                return;
            }
            let next = pos
                .and_then(|p| editor.book.characters.get(p).or_else(|| p.checked_sub(1).and_then(|q| editor.book.characters.get(q))))
                .map(|c| c.id.clone());
            editor.selected = next.clone();
            editor.confirm_delete = None;
            editor.dirty = true;
            editor.save_if_dirty();
            next
        };
        match next {
            Some(nid) => self.characters_bind_fields(&nid, window, cx),
            None => {
                if let Some(Sheet::Characters(editor)) = &mut self.sheet {
                    editor.fields = None;
                    editor.mentions = None;
                }
            }
        }
        cx.notify();
    }

    fn characters_add_trait(&mut self, preset: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let (cid, idx) = {
            let Some(Sheet::Characters(editor)) = &mut self.sheet else { return };
            let Some(cid) = editor.selected.clone() else { return };
            let Some(ch) = editor.book.get_mut(&cid) else { return };
            ch.traits.push(CharacterTrait {
                name: preset.unwrap_or_default().to_string(),
                value: String::new(),
            });
            let idx = ch.traits.len() - 1;
            editor.dirty = true;
            editor.save_if_dirty();
            (cid, idx)
        };
        self.characters_bind_fields(&cid, window, cx);
        if let Some(Sheet::Characters(editor)) = &self.sheet {
            if let Some((k, v)) = editor.fields.as_ref().and_then(|f| f.traits.get(idx)) {
                let target = if preset.is_some() { v } else { k };
                let focus = target.read(cx).focus.clone();
                window.focus(&focus, cx);
            }
        }
        cx.notify();
    }

    fn characters_remove_trait(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cid = {
            let Some(Sheet::Characters(editor)) = &mut self.sheet else { return };
            let Some(cid) = editor.selected.clone() else { return };
            let Some(ch) = editor.book.get_mut(&cid) else { return };
            if index >= ch.traits.len() {
                return;
            }
            ch.traits.remove(index);
            editor.dirty = true;
            editor.save_if_dirty();
            cid
        };
        self.characters_bind_fields(&cid, window, cx);
        cx.notify();
    }

    fn characters_move_trait(&mut self, index: usize, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let cid = {
            let Some(Sheet::Characters(editor)) = &mut self.sheet else { return };
            let Some(cid) = editor.selected.clone() else { return };
            let Some(ch) = editor.book.get_mut(&cid) else { return };
            let target = index as isize + delta;
            if target < 0 || target as usize >= ch.traits.len() {
                return;
            }
            ch.traits.swap(index, target as usize);
            editor.dirty = true;
            editor.save_if_dirty();
            cid
        };
        self.characters_bind_fields(&cid, window, cx);
        cx.notify();
    }

    fn character_mentions(&mut self, name: &str, cx: &App) -> (usize, Option<usize>) {
        let trimmed = name.trim();
        if trimmed.len() < 2 {
            return (0, None);
        }
        if let Some(Sheet::Characters(ed)) = &self.sheet {
            if let Some((cached_name, page, book)) = &ed.mentions {
                if cached_name == trimmed {
                    return (*page, *book);
                }
            }
        }
        let current_text = self.model.read(cx).doc.text();
        let page_count = characters::count_mentions(trimmed, &current_text);
        let book_count = self.project.as_ref().map(|p| {
            let open_path = self.model.read(cx).path.as_deref();
            let mut total = 0usize;
            for g in &p.tree.main {
                for e in &g.entries {
                    if open_path == Some(e.path.as_path()) {
                        total += page_count;
                    } else if let Some(pk) = p.parked.get(&e.path) {
                        total += characters::count_mentions(trimmed, &pk.model.doc.text());
                    } else if let Ok(raw) = std::fs::read_to_string(&e.path) {
                        let visible = raw.split("\n<!-- dostoevsky").next().unwrap_or(&raw);
                        total += characters::count_mentions(trimmed, visible);
                    }
                }
            }
            total
        });
        if let Some(Sheet::Characters(ed)) = &mut self.sheet {
            ed.mentions = Some((trimmed.to_string(), page_count, book_count));
        }
        (page_count, book_count)
    }

    pub(crate) fn render_characters(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let (total, main_n, sec_n, min_n, in_project, search_entity, query, filter, selected_id, section, confirm_delete) = {
            let Some(Sheet::Characters(ed)) = &self.sheet else {
                return (div().into_any_element(), div().into_any_element());
            };
            (
                ed.book.characters.len(),
                ed.book.count_by_importance(Importance::Main),
                ed.book.count_by_importance(Importance::Secondary),
                ed.book.count_by_importance(Importance::Minor),
                ed.in_project,
                ed.search.clone(),
                ed.search.read(cx).field_text().to_string(),
                ed.filter,
                ed.selected.clone(),
                ed.section,
                ed.confirm_delete.clone(),
            )
        };

        let selected_char: Option<Character> = match &self.sheet {
            Some(Sheet::Characters(ed)) => selected_id.as_deref().and_then(|id| ed.book.get(id)).cloned(),
            _ => None,
        };
        let mentions = selected_char.as_ref().map(|c| self.character_mentions(&c.name, cx));

        let cast_summary = if total == 0 {
            tr!("No characters yet").to_string()
        } else {
            trn!("{n} character", "{n} characters", total)
        };

        let title = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .id("characters-title")
                    .font_family(theme::hand())
                    .text_size(theme::hand_px(26.))
                    .text_color(c(theme::accent()))
                    .child(tr!("Characters"))
                    .test_support(),
            )
            .child(
                div()
                    .px(px(8.))
                    .py(px(2.))
                    .rounded_full()
                    .bg(c(theme::bg()))
                    .border_1()
                    .border_color(c(theme::line()))
                    .text_size(px(11.))
                    .text_color(c(theme::muted()))
                    .child(cast_summary),
            )
            .child(div().flex_1())
            .child(
                button("characters-new-top", tr!("+ New Character"), true)
                    .on_click(cx.listener(|this, _, w, cx| this.characters_create(w, cx)))
                    .test_support(),
            )
            .child(
                div()
                    .id("characters-close")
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

        let filtered_groups: Vec<(Importance, Vec<Character>)> = match &self.sheet {
            Some(Sheet::Characters(ed)) => {
                let matching = ed.book.filtered(&query, filter.as_option());
                Importance::ALL
                    .into_iter()
                    .filter_map(|imp| {
                        let list: Vec<Character> = matching.iter().filter(|c| c.importance == imp).map(|c| (*c).clone()).collect();
                        (!list.is_empty()).then_some((imp, list))
                    })
                    .collect()
            }
            _ => Vec::new(),
        };

        let window_w = f32::from(window.viewport_size().width);
        let narrow = window_w < 860.;
        let rail_w = if narrow { 216. } else { 262. };

        // Left cast rail: search, importance filter pills, and grouped cast roster.
        let filter_pills = [
            (ImportanceFilter::All, trc!("character filter", "All"), total),
            (ImportanceFilter::Only(Importance::Main), Importance::Main.label(), main_n),
            (ImportanceFilter::Only(Importance::Secondary), Importance::Secondary.label(), sec_n),
            (ImportanceFilter::Only(Importance::Minor), Importance::Minor.label(), min_n),
        ];
        let rail = div()
            .id("characters-rail")
            .w(px(rail_w))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .rounded_xl()
            .bg(c(theme::bg()))
            .border_1()
            .border_color(c(theme::line()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded_md()
                    .bg(c(theme::bg_raised()))
                    .border_1()
                    .border_color(c(theme::line()))
                    .child(
                        svg()
                            .path("chrome/find.svg")
                            .size(px(13.))
                            .flex_none()
                            .text_color(c(theme::muted())),
                    )
                    .child(div().flex_1().min_w_0().child(search_entity.clone()))
                    .when(!query.is_empty(), |d| {
                        let s = search_entity.clone();
                        d.child(
                            div()
                                .id("characters-search-clear")
                                .role(Role::Button)
                                .aria_label(tr!("Clear search"))
                                .cursor_pointer()
                                .px(px(4.))
                                .text_size(px(13.))
                                .text_color(c(theme::muted()))
                                .hover(|d| d.text_color(c(theme::text())))
                                .on_click(move |_, _, cx| {
                                    s.update(cx, |f, cx| f.set_field_text("", cx));
                                })
                                .child("×")
                                .test_support(),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(filter_pills.into_iter().enumerate().map(|(i, (f, label, count))| {
                        let on = filter == f;
                        div()
                            .id(("characters-filter", i))
                            .role(Role::Tab)
                            .aria_label(label)
                            .aria_selected(on)
                            .cursor_pointer()
                            .px(px(7.))
                            .py(px(3.))
                            .rounded_full()
                            .text_size(px(10.5))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .when(on, |d| {
                                d.bg(ca(theme::accent(), 0.2))
                                    .border_1()
                                    .border_color(ca(theme::accent(), 0.45))
                                    .text_color(c(theme::text()))
                            })
                            .when(!on, |d| {
                                d.bg(c(theme::bg_panel()))
                                    .border_1()
                                    .border_color(c(theme::line()))
                                    .text_color(c(theme::muted()))
                                    .hover(|d| d.text_color(c(theme::text_2())))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                                    ed.filter = f;
                                }
                                cx.notify();
                            }))
                            .child(label)
                            .when(count > 0, |d| d.child(div().text_size(px(9.5)).text_color(if on { c(theme::accent()) } else { c(theme::faint()) }).child(count.to_string())))
                            .test_support()
                    })),
            )
            .child(
                div()
                    .id("characters-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .when(filtered_groups.is_empty(), |d| {
                        d.child(
                            div()
                                .py(px(28.))
                                .px(px(8.))
                                .text_center()
                                .text_size(px(11.5))
                                .text_color(c(theme::muted()))
                                .child(if total == 0 {
                                    tr!("Your cast list is empty.")
                                } else {
                                    tr!("No matching characters.")
                                }),
                        )
                    })
                    .children(filtered_groups.into_iter().map(|(imp, list)| {
                        let heading = imp.label().to_uppercase();
                        let count = list.len();
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(6.))
                                    .text_size(px(9.5))
                                    .text_color(c(theme::faint()))
                                    .child(heading)
                                    .child(count.to_string()),
                            )
                            .children(list.into_iter().map(|ch| {
                                let cid = ch.id.clone();
                                let on = selected_id.as_deref() == Some(ch.id.as_str());
                                let preview = ch.preview_line().to_string();
                                let name_label = ch.display_name().to_string();
                                div()
                                    .id(SharedString::from(format!("char-row-{}", ch.id)))
                                    .role(Role::ListItem)
                                    .aria_label(name_label.clone())
                                    .aria_selected(on)
                                    .relative()
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .px(px(8.))
                                    .py(px(7.))
                                    .rounded_lg()
                                    .border_1()
                                    .when(on, |d| {
                                        d.bg(ca(ch.color, 0.12))
                                            .border_color(ca(ch.color, 0.42))
                                    })
                                    .when(!on, |d| {
                                        d.border_color(ca(theme::line(), 0.))
                                            .hover(|d| d.bg(c(theme::bg_panel())))
                                    })
                                    .on_click(cx.listener(move |this, _, w, cx| this.characters_select(cid.clone(), w, cx)))
                                    .when(on, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .left(px(0.))
                                                .top(px(7.))
                                                .bottom(px(7.))
                                                .w(px(3.))
                                                .rounded_r(px(2.))
                                                .bg(c(ch.color)),
                                        )
                                    })
                                    .child(monogram(ch.initials(), ch.color, 30., 16., 8.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(12.5))
                                                    .text_color(if on { c(theme::text()) } else { c(theme::text_2()) })
                                                    .child(name_label),
                                            )
                                            .when(!preview.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(10.5))
                                                        .text_color(c(theme::muted()))
                                                        .child(preview),
                                                )
                                            }),
                                    )
                                    .test_support()
                            }))
                    })),
            )
            .test_support();

        // Right editorial dossier pane.
        let dossier: AnyElement = match (selected_char, &self.sheet) {
            (Some(ch), Some(Sheet::Characters(ed))) if ed.fields.is_some() => {
                let f = ed.fields.as_ref().unwrap();
                let cid = ch.id.clone();
                let color = ch.color;
                let (page_m, book_m) = mentions.unwrap_or((0, None));
                let total_m = book_m.unwrap_or(page_m);
                let trait_count = ch.traits.len();
                let confirming = confirm_delete.as_deref() == Some(cid.as_str());

                // Clone entity handles so closures can own them cleanly.
                let name_e = f.name.clone();
                let role_e = f.role.clone();
                let summary_line_e = f.summary_line.clone();
                let motivation_e = f.motivation.clone();
                let goal_e = f.goal.clone();
                let conflict_e = f.conflict.clone();
                let epiphany_e = f.epiphany.clone();
                let summary_full_e = f.summary_full.clone();
                let notes_e = f.notes.clone();
                let trait_entities = f.traits.clone();

                let mentions_label = if total_m == 0 {
                    tr!("No mentions yet").to_string()
                } else if book_m.is_some() {
                    trn!("{n} mention in book", "{n} mentions in book", total_m)
                } else {
                    trn!("{n} mention on page", "{n} mentions on page", total_m)
                };
                let find_query = ch.name.trim().to_string();
                let can_find = total_m > 0 && find_query.len() >= 2;
                let md_export = ch.to_markdown();

                let importance_switcher = div()
                    .flex()
                    .rounded_md()
                    .border_1()
                    .border_color(c(theme::line()))
                    .overflow_hidden()
                    .children(Importance::ALL.into_iter().enumerate().map(|(i, imp)| {
                        let on = ch.importance == imp;
                        let cid_imp = cid.clone();
                        div()
                            .id(("char-imp", i))
                            .role(Role::RadioButton)
                            .aria_label(imp.label())
                            .aria_selected(on)
                            .cursor_pointer()
                            .px(px(9.))
                            .py(px(4.))
                            .text_size(px(11.))
                            .when(i > 0, |d| d.border_l_1().border_color(c(theme::line())))
                            .when(on, |d| d.bg(ca(color, 0.22)).text_color(c(theme::text())))
                            .when(!on, |d| d.text_color(c(theme::muted())).hover(|d| d.text_color(c(theme::text_2()))))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                                    if let Some(c) = ed.book.get_mut(&cid_imp) {
                                        c.importance = imp;
                                        ed.dirty = true;
                                        ed.save_if_dirty();
                                    }
                                }
                                cx.notify();
                            }))
                            .child(imp.label())
                            .test_support()
                    }));

                let swatches = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .children(SWATCHES.into_iter().enumerate().map(|(i, hex)| {
                        let on = color == hex;
                        let cid_sw = cid.clone();
                        div()
                            .id(("char-swatch", i))
                            .role(Role::RadioButton)
                            .aria_label(format!("#{hex:06x}"))
                            .aria_selected(on)
                            .cursor_pointer()
                            .size(px(16.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(on, |d| d.border_1().border_color(c(theme::text())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                                    if let Some(c) = ed.book.get_mut(&cid_sw) {
                                        c.color = hex;
                                        ed.dirty = true;
                                        ed.save_if_dirty();
                                    }
                                }
                                cx.notify();
                            }))
                            .child(div().size(px(10.)).rounded_full().bg(c(hex)))
                            .test_support()
                    }));

                let cid_dup = cid.clone();
                let cid_del = cid.clone();
                let cid_del_confirm = cid.clone();
                let hero_card = div()
                    .flex_none()
                    .relative()
                    .rounded_xl()
                    .bg(c(theme::bg()))
                    .border_1()
                    .border_color(c(theme::line()))
                    .overflow_hidden()
                    .child(div().w_full().h(px(3.)).bg(ca(color, 0.78)))
                    .child(
                        div()
                            .p(px(16.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(px(14.))
                                    .child(monogram(ch.initials(), color, 50., 26., 12.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.))
                                            .child(bare_field("char-name-field", &name_e, cx))
                                            .child(bare_field("char-role-field", &role_e, cx)),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .flex_col()
                                            .items_end()
                                            .gap(px(8.))
                                            .child(importance_switcher)
                                            .child(
                                                div()
                                                    .id("char-mentions")
                                                    .role(Role::Button)
                                                    .aria_label(mentions_label.clone())
                                                    .px(px(8.))
                                                    .py(px(3.))
                                                    .rounded_full()
                                                    .border_1()
                                                    .border_color(if can_find { ca(color, 0.45) } else { c(theme::line()) })
                                                    .bg(if can_find { ca(color, 0.1) } else { c(theme::bg_panel()) })
                                                    .text_size(px(10.5))
                                                    .text_color(if can_find { c(theme::text_2()) } else { c(theme::muted()) })
                                                    .when(can_find, |d| {
                                                        d.cursor_pointer()
                                                            .hover(|d| d.bg(ca(color, 0.2)).text_color(c(theme::text())))
                                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                                this.close_sheet(w, cx);
                                                                this.open_find_for(&find_query, w, cx);
                                                            }))
                                                    })
                                                    .child(mentions_label)
                                                    .test_support(),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .pt(px(10.))
                                    .border_t_1()
                                    .border_color(ca(theme::line(), 0.8))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(swatches)
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .id("char-copy-md")
                                            .role(Role::Button)
                                            .aria_label(tr!("Copy Markdown"))
                                            .cursor_pointer()
                                            .px(px(8.))
                                            .py(px(3.))
                                            .rounded_md()
                                            .text_size(px(11.))
                                            .text_color(c(theme::muted()))
                                            .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(md_export.clone()));
                                                this.flash_status(tr!("Character copied as Markdown"), cx);
                                            }))
                                            .child(tr!("Copy Markdown"))
                                            .test_support(),
                                    )
                                    .child(
                                        div()
                                            .id("char-duplicate")
                                            .role(Role::Button)
                                            .aria_label(tr!("Duplicate"))
                                            .cursor_pointer()
                                            .px(px(8.))
                                            .py(px(3.))
                                            .rounded_md()
                                            .text_size(px(11.))
                                            .text_color(c(theme::muted()))
                                            .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                            .on_click(cx.listener(move |this, _, w, cx| this.characters_duplicate(&cid_dup, w, cx)))
                                            .child(tr!("Duplicate"))
                                            .test_support(),
                                    )
                                    .child(if confirming {
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(div().text_size(px(11.)).text_color(c(theme::danger())).child(tr!("Delete?")))
                                            .child(
                                                div()
                                                    .id("char-delete-yes")
                                                    .role(Role::Button)
                                                    .aria_label(tr!("Confirm delete"))
                                                    .cursor_pointer()
                                                    .px(px(8.))
                                                    .py(px(3.))
                                                    .rounded_md()
                                                    .bg(ca(theme::danger(), 0.2))
                                                    .border_1()
                                                    .border_color(ca(theme::danger(), 0.6))
                                                    .text_size(px(11.))
                                                    .text_color(c(theme::danger()))
                                                    .on_click(cx.listener(move |this, _, w, cx| this.characters_delete(&cid_del_confirm, w, cx)))
                                                    .child(tr!("Delete"))
                                                    .test_support(),
                                            )
                                            .child(
                                                div()
                                                    .id("char-delete-no")
                                                    .role(Role::Button)
                                                    .aria_label(tr!("Cancel"))
                                                    .cursor_pointer()
                                                    .px(px(7.))
                                                    .py(px(3.))
                                                    .rounded_md()
                                                    .text_size(px(11.))
                                                    .text_color(c(theme::muted()))
                                                    .hover(|d| d.text_color(c(theme::text())))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                                                            ed.confirm_delete = None;
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(tr!("Cancel"))
                                                    .test_support(),
                                            )
                                            .into_any_element()
                                    } else {
                                        div()
                                            .id("char-delete")
                                            .role(Role::Button)
                                            .aria_label(tr!("Delete"))
                                            .cursor_pointer()
                                            .px(px(8.))
                                            .py(px(3.))
                                            .rounded_md()
                                            .text_size(px(11.))
                                            .text_color(c(theme::muted()))
                                            .hover(|d| d.bg(ca(theme::danger(), 0.12)).text_color(c(theme::danger())))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                                                    ed.confirm_delete = Some(cid_del.clone());
                                                }
                                                cx.notify();
                                            }))
                                            .child(tr!("Delete"))
                                            .test_support()
                                            .into_any_element()
                                    }),
                            ),
                    );

                let section_tabs = [
                    (CharactersSection::Overview, tr!("Overview"), None),
                    (CharactersSection::Traits, tr!("Traits"), (trait_count > 0).then_some(trait_count)),
                    (CharactersSection::Notes, tr!("Notes"), None),
                ];
                let tab_bar = div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(20.))
                    .px(px(4.))
                    .border_b_1()
                    .border_color(c(theme::line()))
                    .children(section_tabs.into_iter().enumerate().map(|(i, (sec, label, badge))| {
                        let on = section == sec;
                        div()
                            .id(("char-sec-tab", i))
                            .role(Role::Tab)
                            .aria_label(label)
                            .aria_selected(on)
                            .relative()
                            .cursor_pointer()
                            .h(px(32.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.5))
                            .text_color(if on { c(theme::text()) } else { c(theme::muted()) })
                            .hover(|d| d.text_color(c(theme::text())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Sheet::Characters(ed)) = &mut this.sheet {
                                    ed.section = sec;
                                }
                                cx.notify();
                            }))
                            .child(label)
                            .when_some(badge, |d, n| {
                                d.child(
                                    div()
                                        .px(px(5.))
                                        .py(px(1.))
                                        .rounded_full()
                                        .bg(if on { ca(color, 0.22) } else { c(theme::bg()) })
                                        .text_size(px(10.))
                                        .text_color(if on { c(color) } else { c(theme::muted()) })
                                        .child(n.to_string()),
                                )
                            })
                            .when(on, |d| {
                                d.child(div().absolute().left_0().right_0().bottom(px(-1.)).h(px(2.)).rounded(px(2.)).bg(c(color)))
                            })
                            .test_support()
                    }));

                let section_body: AnyElement = match section {
                    CharactersSection::Overview => {
                        let arc_card = |id: &'static str, title: &'static str, hint: &'static str, field: &Entity<TextView>, cx: &App| {
                            div()
                                .flex_1()
                                .min_w(px(220.))
                                .p(px(12.))
                                .rounded_lg()
                                .bg(c(theme::bg()))
                                .border_1()
                                .border_color(c(theme::line()))
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .justify_between()
                                        .gap_2()
                                        .child(div().text_size(px(11.5)).text_color(c(theme::text_2())).child(title))
                                        .child(div().truncate().text_size(px(10.)).text_color(c(theme::faint())).child(hint)),
                                )
                                .child(field_box(id, field, 60., None, cx))
                        };

                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .child(
                                div()
                                    .relative()
                                    .p(px(14.))
                                    .pl(px(16.))
                                    .rounded_lg()
                                    .bg(c(theme::bg()))
                                    .border_1()
                                    .border_color(c(theme::line()))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .top(px(10.))
                                            .bottom(px(10.))
                                            .w(px(3.))
                                            .rounded_r(px(2.))
                                            .bg(ca(color, 0.75)),
                                    )
                                    .child(micro_label(tr!("ONE-LINE SUMMARY")))
                                    .child(field_box("char-summary-line", &summary_line_e, 40., Some(color), cx)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(12.))
                                    .child(arc_card("char-motivation", tr!("Motivation"), tr!("Inner drive"), &motivation_e, cx))
                                    .child(arc_card("char-goal", tr!("Goal"), tr!("What they pursue"), &goal_e, cx)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(12.))
                                    .child(arc_card("char-conflict", tr!("Conflict"), tr!("What opposes them"), &conflict_e, cx))
                                    .child(arc_card("char-epiphany", tr!("Epiphany"), tr!("How they change"), &epiphany_e, cx)),
                            )
                            .child(
                                div()
                                    .p(px(14.))
                                    .rounded_lg()
                                    .bg(c(theme::bg()))
                                    .border_1()
                                    .border_color(c(theme::line()))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(micro_label(tr!("PARAGRAPH SUMMARY")))
                                    .child(field_box("char-summary-full", &summary_full_e, 92., None, cx)),
                            )
                            .into_any_element()
                    }
                    CharactersSection::Traits => {
                        let existing_lower: Vec<String> = ch.traits.iter().map(|t| t.name.trim().to_lowercase()).collect();
                        let presets: Vec<&'static str> = characters::preset_traits()
                            .into_iter()
                            .filter(|p| !existing_lower.contains(&p.to_lowercase()))
                            .collect();
                        let len = trait_entities.len();

                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .when(len == 0, |d| {
                                d.child(
                                    div()
                                        .p(px(22.))
                                        .rounded_lg()
                                        .bg(c(theme::bg()))
                                        .border_1()
                                        .border_dashed()
                                        .border_color(c(theme::line()))
                                        .text_center()
                                        .text_size(px(12.))
                                        .text_color(c(theme::muted()))
                                        .child(tr!("Add physical traits, flaws, quirks, voice, or relationships below.")),
                                )
                            })
                            .children(trait_entities.into_iter().enumerate().map(|(i, (k_field, v_field))| {
                                div()
                                    .id(("char-trait-row", i))
                                    .p(px(10.))
                                    .rounded_lg()
                                    .bg(c(theme::bg()))
                                    .border_1()
                                    .border_color(c(theme::line()))
                                    .flex()
                                    .items_start()
                                    .gap(px(10.))
                                    .child(div().w(px(148.)).flex_none().child(field_box(("char-trait-k", i), &k_field, 34., None, cx)))
                                    .child(div().flex_1().min_w_0().child(field_box(("char-trait-v", i), &v_field, 34., None, cx)))
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .gap(px(2.))
                                            .pt(px(4.))
                                            .when(i > 0, |d| {
                                                d.child(
                                                    div()
                                                        .id(("char-trait-up", i))
                                                        .role(Role::Button)
                                                        .aria_label(tr!("Move up"))
                                                        .cursor_pointer()
                                                        .size(px(22.))
                                                        .rounded_sm()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(11.))
                                                        .text_color(c(theme::muted()))
                                                        .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                                        .on_click(cx.listener(move |this, _, w, cx| this.characters_move_trait(i, -1, w, cx)))
                                                        .child("↑")
                                                        .test_support(),
                                                )
                                            })
                                            .when(i + 1 < len, |d| {
                                                d.child(
                                                    div()
                                                        .id(("char-trait-down", i))
                                                        .role(Role::Button)
                                                        .aria_label(tr!("Move down"))
                                                        .cursor_pointer()
                                                        .size(px(22.))
                                                        .rounded_sm()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(11.))
                                                        .text_color(c(theme::muted()))
                                                        .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                                        .on_click(cx.listener(move |this, _, w, cx| this.characters_move_trait(i, 1, w, cx)))
                                                        .child("↓")
                                                        .test_support(),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .id(("char-trait-rm", i))
                                                    .role(Role::Button)
                                                    .aria_label(tr!("Remove trait"))
                                                    .cursor_pointer()
                                                    .size(px(22.))
                                                    .rounded_sm()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(13.))
                                                    .text_color(c(theme::muted()))
                                                    .hover(|d| d.bg(ca(theme::danger(), 0.14)).text_color(c(theme::danger())))
                                                    .on_click(cx.listener(move |this, _, w, cx| this.characters_remove_trait(i, w, cx)))
                                                    .child("×")
                                                    .test_support(),
                                            ),
                                    )
                            }))
                            .child(
                                div()
                                    .p(px(12.))
                                    .rounded_lg()
                                    .bg(c(theme::bg()))
                                    .border_1()
                                    .border_color(c(theme::line()))
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(micro_label(tr!("QUICK ADD TRAIT")))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap(px(6.))
                                            .children(presets.into_iter().enumerate().map(|(i, label)| {
                                                div()
                                                    .id(("char-preset", i))
                                                    .role(Role::Button)
                                                    .aria_label(label)
                                                    .cursor_pointer()
                                                    .px(px(9.))
                                                    .py(px(4.))
                                                    .rounded_full()
                                                    .bg(c(theme::bg_panel()))
                                                    .border_1()
                                                    .border_color(c(theme::line()))
                                                    .text_size(px(11.))
                                                    .text_color(c(theme::text_2()))
                                                    .hover(|d| d.border_color(ca(color, 0.55)).bg(ca(color, 0.12)).text_color(c(theme::text())))
                                                    .on_click(cx.listener(move |this, _, w, cx| this.characters_add_trait(Some(label), w, cx)))
                                                    .child(format!("+ {label}"))
                                                    .test_support()
                                            }))
                                            .child(
                                                div()
                                                    .id("char-add-custom-trait")
                                                    .role(Role::Button)
                                                    .aria_label(tr!("Custom trait"))
                                                    .cursor_pointer()
                                                    .px(px(10.))
                                                    .py(px(4.))
                                                    .rounded_full()
                                                    .bg(ca(theme::accent(), 0.14))
                                                    .border_1()
                                                    .border_color(ca(theme::accent(), 0.45))
                                                    .text_size(px(11.))
                                                    .text_color(c(theme::accent()))
                                                    .hover(|d| d.bg(ca(theme::accent(), 0.24)))
                                                    .on_click(cx.listener(|this, _, w, cx| this.characters_add_trait(None, w, cx)))
                                                    .child(tr!("+ Custom trait"))
                                                    .test_support(),
                                            ),
                                    ),
                            )
                            .into_any_element()
                    }
                    CharactersSection::Notes => div()
                        .p(px(14.))
                        .rounded_lg()
                        .bg(c(theme::bg()))
                        .border_1()
                        .border_color(c(theme::line()))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(micro_label(tr!("NOTES & BACKSTORY")))
                        .child(field_box("char-notes", &notes_e, 280., None, cx))
                        .into_any_element(),
                };

                div()
                    .id("characters-dossier")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .pr(px(4.))
                    .child(
                        div()
                            .w_full()
                            .pb(px(12.))
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .child(hero_card)
                            .child(tab_bar)
                            .child(section_body),
                    )
                    .test_support()
                    .into_any_element()
            }
            _ => div()
                .id("characters-empty")
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded_xl()
                .bg(c(theme::bg()))
                .border_1()
                .border_color(c(theme::line()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .p(px(32.))
                .child(
                    div()
                        .size(px(56.))
                        .rounded(px(14.))
                        .bg(ca(theme::accent(), 0.14))
                        .border_1()
                        .border_color(ca(theme::accent(), 0.35))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg().path("chrome/characters.svg").size(px(28.)).text_color(c(theme::accent()))),
                )
                .child(
                    div()
                        .font_family(theme::hand())
                        .text_size(theme::hand_px(28.))
                        .text_color(c(theme::text()))
                        .child(tr!("Cast of Characters")),
                )
                .child(
                    div()
                        .max_w(px(380.))
                        .text_center()
                        .text_size(px(12.5))
                        .line_height(px(20.))
                        .text_color(c(theme::muted()))
                        .child(tr!("Shape protagonists, motivations, conflicts, and traits beside your manuscript.")),
                )
                .child(
                    div().pt(px(6.)).child(
                        button("characters-empty-new", tr!("+ New Character"), true)
                            .on_click(cx.listener(|this, _, w, cx| this.characters_create(w, cx)))
                            .test_support(),
                    ),
                )
                .test_support()
                .into_any_element(),
        };

        let storage_hint = if in_project {
            tr!("Saved in project · characters.json")
        } else {
            tr!("Saved automatically for this document")
        };

        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(16.))
                    .child(rail)
                    .child(dossier),
            )
            .child(
                div()
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(c(theme::line()))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.))
                    .text_color(c(theme::faint()))
                    .child(storage_hint)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .when(total > 0, |d| {
                                d.child(tr!(
                                    "{main} main · {secondary} secondary · {minor} minor",
                                    main = main_n,
                                    secondary = sec_n,
                                    minor = min_n
                                ))
                            })
                            .child(
                                div()
                                    .id("characters-done")
                                    .role(Role::Button)
                                    .aria_label(tr!("Done"))
                                    .cursor_pointer()
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded_md()
                                    .border_1()
                                    .border_color(c(theme::line()))
                                    .text_size(px(12.))
                                    .text_color(c(theme::text_2()))
                                    .hover(|d| d.bg(c(theme::bg_raised())).text_color(c(theme::text())))
                                    .on_click(cx.listener(|this, _, w, cx| this.close_sheet(w, cx)))
                                    .child(tr!("Done"))
                                    .test_support(),
                            ),
                    ),
            )
            .into_any_element();

        (title, body)
    }
}
