use gpui_kit::MouseButton;

use crate::prefs::{Appearance, Prefs};
use crate::sheets::Sheet;
use crate::theme::{self, HexColor, Theme};
use crate::ui_tests::Ui;

const DOC: &str = "Most of the friction in writing comes from choosing too early.\n";

fn prefs(ui: &Ui) -> Prefs {
    ui.read(|_, cx| Prefs::get(cx).clone())
}

fn editor<R>(ui: &Ui, f: impl FnOnce(&crate::theme_ui::ThemeEditor) -> R) -> R {
    ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::ThemeEditor(editor)) => f(editor),
        _ => panic!("theme editor is closed"),
    })
}

fn replace_seed(ui: &mut Ui, seed: u8, text: &str) {
    ui.read_window(|ws, window, cx| {
        let Some(Sheet::ThemeEditor(editor)) = &ws.sheet else { panic!("theme editor is closed") };
        let field = editor.seeds[&(editor.half, seed)].clone();
        let focus = field.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    ui.keys("cmd-a");
    ui.type_text(text);
}

fn right_click(ui: &mut Ui, id: &str) {
    let b = ui.element(gpui_kit::SharedString::from(id.to_string())).bounds();
    ui.click(b.center(), MouseButton::Right);
}

fn install(ui: &mut Ui, id: &str, name: &str) {
    let name = name.to_string();
    let id = id.to_string();
    ui.with_app(move |_| {
        let mut theme = theme::builtin("aurora").unwrap();
        theme.name = name;
        theme::save(&id, &theme).unwrap();
    });
}

#[test]
fn general_picks_a_theme_and_appearance_picks_its_half() {
    let mut ui = Ui::open(DOC);
    ui.set_prefs(|p| p.appearance = Appearance::Dark);
    ui.keys("cmd-,");
    assert!(ui.has_element(("appearance", 1usize)), "Appearance is in General");
    for id in ["theme-dostoevsky", "theme-petersburg", "theme-manuscript", "theme-white-nights", "theme-aurora", "new-theme"] {
        assert!(ui.has_element(id), "{id}");
    }

    ui.click_id("theme-manuscript");
    assert_eq!((prefs(&ui).theme.as_str(), prefs(&ui).appearance), ("manuscript", Appearance::Dark), "a tile picks the pair, not the half");
    assert_eq!(theme::palette().bg, theme::builtin("manuscript").unwrap().dark.paper.0);

    ui.click_id(("appearance", 1usize));
    assert_eq!(prefs(&ui).theme, "manuscript");
    assert_eq!(theme::palette().bg, theme::builtin("manuscript").unwrap().light.paper.0);
}

#[test]
fn a_builtin_offers_only_a_copy() {
    let mut ui = Ui::open(DOC);
    ui.keys("cmd-,");
    let at = ui.element("theme-petersburg").bounds().center();
    ui.click_n(at, 1);
    ui.click_n(at, 2);
    assert_eq!(ui.sheet(), Some("prefs"), "double-clicking a built-in never edits it");

    right_click(&mut ui, "theme-petersburg");
    assert_eq!(ui.menu_labels(), ["Edit a Copy…"]);
    ui.menu("Edit a Copy…");
    assert_eq!(ui.sheet(), Some("theme-editor"));
    let (name, id) = ui.read(|ws, cx| match &ws.sheet {
        Some(Sheet::ThemeEditor(editor)) => (editor.name.read(cx).field_text().to_string(), editor.id.clone()),
        _ => panic!("theme editor is closed"),
    });
    assert_eq!((name.as_str(), id), ("Petersburg copy", None), "a copy never overwrites the built-in");

    let panel = |ui: &Ui| editor(ui, |e| e.draft.light.palette(true).bg_panel);
    ui.click_id("theme-half-light");
    let before = panel(&ui);
    replace_seed(&mut ui, 0, "#202830");
    assert_ne!(panel(&ui), before, "the copy's colours follow its seeds");
}

#[test]
fn new_theme_takes_three_colours_a_half() {
    let mut ui = Ui::open(DOC);
    ui.keys("cmd-,");
    ui.click_id("new-theme");
    assert_eq!(ui.sheet(), Some("theme-editor"));

    ui.click_id("theme-save");
    assert_eq!(ui.sheet(), Some("theme-editor"), "an unnamed theme cannot be saved");
    ui.click_id("theme-name");
    ui.type_text("Blue Hour");
    ui.click_id("theme-half-light");
    replace_seed(&mut ui, 0, "#fff7ed");
    ui.click_id("theme-half-dark");
    replace_seed(&mut ui, 0, "#101827");
    replace_seed(&mut ui, 1, "#e6d5c3");
    ui.click_id("theme-save");

    assert_eq!(ui.sheet(), None);
    assert_eq!(prefs(&ui).theme, "blue-hour");
    let path = crate::files::support_dir().unwrap().join("Themes/blue-hour.json");
    let saved: Theme = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.name, "Blue Hour");
    assert_eq!((saved.light.paper.0, saved.dark.paper.0, saved.dark.ink.0), (0xfff7ed, 0x101827, 0xe6d5c3));
    ui.keys("cmd-,");
    assert!(ui.has_element("theme-blue-hour"));
}

#[test]
fn editing_keeps_colours_set_in_the_file() {
    let mut ui = Ui::open(DOC);
    ui.with_app(|_| {
        let mut theme = theme::builtin("petersburg").unwrap();
        theme.name = "Tuned".into();
        theme.light.colors.insert("bg-panel".into(), HexColor(0xf0e5d8));
        theme::save("tuned", &theme).unwrap();
    });
    ui.keys("cmd-,");
    let at = ui.element("theme-tuned").bounds().center();
    ui.click_n(at, 1);
    ui.click_n(at, 2);
    assert_eq!(editor(&ui, |e| e.id.clone()), Some("tuned".into()), "double-click edits a theme of one's own");
    ui.click_id("theme-half-light");
    replace_seed(&mut ui, 2, "#336699");
    ui.click_id("theme-save");

    let saved = theme::find("tuned").unwrap();
    assert_eq!(saved.light.accent.0, 0x336699);
    assert_eq!(saved.light.colors["bg-panel"].0, 0xf0e5d8, "a colour set in the file survives the editor");
}

#[test]
fn the_colour_well_follows_the_colour_panel() {
    let mut ui = Ui::open(DOC);
    ui.action(crate::actions::CreateThemeSheet);
    ui.click_id("theme-half-dark");
    let accent = editor(&ui, |e| e.draft.dark.accent.0);
    ui.click_id("theme-well-2");
    assert_eq!(crate::platform::colour_panel_colour(), Some(accent), "the panel opens on the seed");

    crate::platform::show_colour_panel(0x2d3f6b);
    assert!(ui.wait_for(3., |ui| editor(ui, |e| e.draft.dark.accent.0) == 0x2d3f6b), "the seed takes the panel's colour");
    let field = ui.read(|ws, cx| match &ws.sheet {
        Some(Sheet::ThemeEditor(e)) => e.seeds[&(false, 2)].read(cx).field_text().to_string(),
        _ => panic!("theme editor is closed"),
    });
    assert_eq!(field, "#2d3f6b");
    assert!(ui.has_element("theme-hard-2"), "a dim accent on a dark paper is flagged");
    assert!(!ui.has_element("theme-hard-1"));

    ui.click_id("theme-cancel");
    assert!(ui.wait_for(3., |_| crate::platform::colour_panel_colour().is_none()), "closing the sheet closes the panel");
}

#[test]
fn importing_a_vscode_file_saves_and_takes_it() {
    let mut ui = Ui::open(DOC);
    ui.action(crate::actions::CreateThemeSheet);
    let night = crate::theme_import::from_json(r##"{"name":"Night Owl","type":"dark","colors":{"editor.background":"#011627","editor.foreground":"#d6deeb"}}"##, "x");
    ui.update_window(|ws, window, cx| ws.take_imported(vec![night], window, cx));
    assert_eq!(ui.sheet(), None);
    assert_eq!(prefs(&ui).theme, "night-owl");
    assert_eq!(theme::find("night-owl").unwrap().dark.paper.0, 0x011627);

    ui.action(crate::actions::CreateThemeSheet);
    ui.update_window(|ws, window, cx| ws.take_imported(vec![Err("Not a theme file.".into())], window, cx));
    assert_eq!(ui.sheet(), Some("theme-editor"), "a bad file leaves the sheet open with the reason");
}

#[test]
fn deleting_a_theme_of_ones_own_restores_dostoevsky() {
    let mut ui = Ui::open(DOC);
    install(&mut ui, "temporary", "Temporary");
    ui.keys("cmd-,");
    ui.click_id("theme-temporary");
    assert_eq!(prefs(&ui).theme, "temporary");
    let path = crate::files::support_dir().unwrap().join("Themes/temporary.json");

    right_click(&mut ui, "theme-temporary");
    assert_eq!(ui.menu_labels(), ["Edit…", "Duplicate", crate::os_text::show_in_file_manager(), "Delete…"]);
    ui.menu("Delete…");
    ui.answer_prompt("Keep");
    assert!(path.is_file());
    right_click(&mut ui, "theme-temporary");
    ui.menu("Delete…");
    ui.answer_prompt("Delete");

    assert!(!path.exists());
    assert_eq!(prefs(&ui).theme, "dostoevsky");
    assert_eq!(ui.text(), DOC);
    assert!(!ui.has_element("theme-temporary"));
}

#[test]
fn view_menu_offers_a_new_theme() {
    let menus = crate::actions::menus(&[], &Prefs::default(), None, &crate::theme::Look::default(), false);
    let view = menus.into_iter().find(|m| m.name.as_ref() == "View").unwrap();
    let themes = view
        .items
        .iter()
        .find_map(|it| match it {
            gpui_kit::MenuItem::Submenu(m) if m.name.as_ref() == "Theme" => Some(m),
            _ => None,
        })
        .expect("View → Theme");
    let names: Vec<String> = themes
        .items
        .iter()
        .filter_map(|it| match it {
            gpui_kit::MenuItem::Action { name, .. } => Some(name.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["Dostoevsky", "Petersburg", "Manuscript", "White Nights", "Aurora", "New Theme…"]);
}

fn dark_paper(id: &str) -> u32 {
    theme::builtin(id).unwrap().dark.paper.0
}

/// dsky-ade6: Editing has a theme of its own, picked under the segment's Editing; Same as Writing
/// until then, and the switch re-skins the window.
#[test]
fn editing_has_a_theme_of_its_own() {
    let mut ui = Ui::open(DOC);
    ui.set_prefs(|p| {
        p.appearance = Appearance::Dark;
        p.effects = crate::prefs::Effects::Off;
    });
    ui.keys("cmd-,");
    assert_eq!(ui.element(("theme-mode", 0usize)).selected(), Some(true), "opens on Writing");
    assert!(!ui.has_element("theme-same"), "writing has no Same as Writing");
    ui.click_id(("theme-mode", 1usize));
    assert_eq!(ui.element("theme-same").selected(), Some(true), "editing follows writing until chosen");
    assert_eq!(ui.element("theme-dostoevsky").selected(), Some(false));

    ui.click_id("theme-manuscript");
    assert_eq!((prefs(&ui).theme.as_str(), prefs(&ui).editing_theme.as_deref()), ("dostoevsky", Some("manuscript")));
    assert_eq!(theme::palette().bg, dark_paper("dostoevsky"), "a writing window keeps writing's");
    assert_eq!(ui.element("theme-same").selected(), Some(false));

    ui.keys("escape");
    ui.action(crate::actions::EditingMode);
    assert_eq!(theme::palette().bg, dark_paper("manuscript"), "editing re-skins the window");
    ui.action(crate::actions::WritingMode);
    assert_eq!(theme::palette().bg, dark_paper("dostoevsky"));

    // Opened in editing, the segment still shows Writing.
    ui.action(crate::actions::EditingMode);
    ui.keys("cmd-,");
    assert_eq!(ui.element(("theme-mode", 0usize)).selected(), Some(true), "opens on Writing in editing too");
    ui.click_id(("theme-mode", 1usize));
    ui.click_id("theme-same");
    assert_eq!(prefs(&ui).editing_theme, None);
    assert_eq!(theme::palette().bg, dark_paper("dostoevsky"));
}

/// dsky-ade6: View → Theme sets the theme for the window's mode; in editing, Same as Writing first.
#[test]
fn view_theme_sets_the_modes_theme() {
    let mut ui = Ui::open(DOC);
    ui.set_prefs(|p| p.effects = crate::prefs::Effects::Off);
    ui.action(crate::actions::SelectTheme { id: "aurora".into() });
    assert_eq!((prefs(&ui).theme.as_str(), prefs(&ui).editing_theme.as_deref()), ("aurora", None));
    ui.action(crate::actions::EditingMode);
    ui.action(crate::actions::SelectTheme { id: "petersburg".into() });
    assert_eq!((prefs(&ui).theme.as_str(), prefs(&ui).editing_theme.as_deref()), ("aurora", Some("petersburg")));
    ui.action(crate::actions::SelectTheme { id: String::new() });
    assert_eq!(prefs(&ui).editing_theme, None, "an empty id is Same as Writing");

    let theme_items = |p: &Prefs, editing: bool| -> Vec<(String, bool)> {
        crate::actions::menus(&[], p, None, &theme::Look::default(), editing)
            .into_iter()
            .flat_map(|m| m.items)
            .find_map(|i| match i {
                gpui_kit::MenuItem::Submenu(m) if m.name.as_ref() == "Theme" => Some(m.items),
                _ => None,
            })
            .unwrap()
            .into_iter()
            .filter_map(|i| match i {
                gpui_kit::MenuItem::Action { name, checked, .. } => Some((name.to_string(), checked)),
                _ => None,
            })
            .collect()
    };
    let p = Prefs { theme: "aurora".into(), editing_theme: None, ..Prefs::default() };
    assert_eq!(theme_items(&p, true)[0], ("Same as Writing (Aurora)".to_string(), true));
    assert!(theme_items(&p, true)[1..].iter().all(|(_, on)| !on));
    assert!(!theme_items(&p, false).iter().any(|(n, _)| n.starts_with("Same as")), "writing has none");
    let p = Prefs { editing_theme: Some("manuscript".into()), ..p };
    let ticked: Vec<String> = theme_items(&p, true).into_iter().filter(|(_, on)| *on).map(|(n, _)| n).collect();
    assert_eq!(ticked, ["Manuscript"]);
    let ticked: Vec<String> = theme_items(&p, false).into_iter().filter(|(_, on)| *on).map(|(n, _)| n).collect();
    assert_eq!(ticked, ["Aurora"]);
}

/// dsky-ade6: a deleted theme that editing wore puts editing back to Same as Writing.
#[test]
fn deleting_the_editing_theme_returns_to_same_as_writing() {
    let mut ui = Ui::open(DOC);
    install(&mut ui, "temporary", "Temporary");
    ui.set_prefs(|p| p.editing_theme = Some("temporary".into()));
    ui.keys("cmd-,");
    ui.click_id(("theme-mode", 1usize));
    right_click(&mut ui, "theme-temporary");
    ui.menu("Delete…");
    ui.answer_prompt("Delete");
    assert_eq!((prefs(&ui).theme.as_str(), prefs(&ui).editing_theme), ("dostoevsky", None));
}

/// dsky-ade6: the switch changes colours only: every line stays where it was (mode-switch-no-reflow).
#[test]
fn a_mode_theme_never_moves_the_text() {
    let mut ui = Ui::open("A first paragraph that runs long enough to wrap onto a second line of the page, and then some more words after it.\n\nA second one.\n");
    ui.set_prefs(|p| {
        p.theme = "manuscript".into();
        p.editing_theme = Some("white-nights".into());
        p.effects = crate::prefs::Effects::Off;
    });
    let at = |ui: &Ui| [0, 40, 90, 120].map(|c| ui.point_for(c));
    let writing = at(&ui);
    ui.action(crate::actions::EditingMode);
    assert_eq!(theme::palette().bg, dark_paper("white-nights"));
    assert_eq!(at(&ui), writing);
}

/// dsky-ade6: with effects on, the switch fades: the first frame is between the two looks, and the
/// later ones reach the new one.
#[test]
fn the_mode_switch_fades_unless_motion_is_off() {
    let mut ui = Ui::open(DOC);
    ui.set_prefs(|p| {
        p.appearance = Appearance::Dark;
        p.editing_theme = Some("white-nights".into());
        p.effects = crate::prefs::Effects::On;
    });
    let (from, to) = (dark_paper("dostoevsky"), dark_paper("white-nights"));
    ui.draw();
    assert_eq!(theme::palette().bg, from);
    ui.action(crate::actions::EditingMode);
    // Halfway by the fade's own clock, not the test's: a slow runner can sleep past the whole fade.
    let fade = crate::workspace::MODE_FADE;
    ui.win.update(|ws, _, _| ws.rewind_mode_fade(fade / 2));
    ui.draw();
    let mid = theme::palette().bg;
    assert!(mid != from && mid != to, "mid-fade: {mid:06x}");
    ui.win.update(|ws, _, _| ws.rewind_mode_fade(fade));
    ui.draw();
    assert_eq!(theme::palette().bg, to);
    ui.set_prefs(|p| p.effects = crate::prefs::Effects::Off);
    ui.action(crate::actions::WritingMode);
    assert_eq!(theme::palette().bg, from, "no fade with effects off");
}
