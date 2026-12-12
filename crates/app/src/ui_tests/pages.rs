use export::{ChapterOpening, FrontPage, Paper};

use crate::export_ui::{ExportTab, OpeningKind, ViewMode};
use crate::sheets::Sheet;
use crate::ui_tests::Ui;

#[test]
fn open_configure_page_types_view_modes_and_persist() {
    let mut ui = Ui::open("# Preface\n\nOn an exceptionally hot evening early in July.\n");
    ui.keys("cmd-shift-e");
    assert_eq!(ui.sheet(), Some("export"));

    // Switch to the Pages tab inside the unified Export studio.
    ui.click_id(("export-tab", 1usize));
    assert_eq!(
        ui.export_form(|f| f.tab),
        Some(ExportTab::Pages)
    );

    // Fill subtitle on the expanded Title page card.
    ui.click_id("pages-f-subtitle");
    ui.type_text("A story of light");

    // Switch paper trim to 6×9" (index 3 in Paper::ALL).
    ui.click_id(("pages-paper", 3usize));
    assert_eq!(ui.export_form(|f| f.paper), Some(Paper::Trade));

    // Enable Table of Contents (index 1) and Epigraph (index 3).
    ui.click_id(("pages-front-toggle", 1usize));
    ui.click_id(("pages-front-toggle", 3usize));
    ui.click_id("pages-f-epigraph");
    ui.type_text("We grow used to miracles.");

    // Move Epigraph up before Dedication.
    ui.click_id(("pages-front-up", 3usize));
    let order = ui.export_form(|f| f.setup.order()).unwrap();
    assert_eq!(order, vec![FrontPage::TitlePage, FrontPage::TableOfContents, FrontPage::Epigraph, FrontPage::Dedication]);

    // Switch view modes and adjust zoom.
    ui.click_id(("pages-view-mode", 1usize));
    assert_eq!(ui.export_form(|f| f.view_mode), Some(ViewMode::Spread));
    ui.click_id(("pages-view-mode", 2usize));
    assert_eq!(ui.export_form(|f| f.view_mode), Some(ViewMode::Single));
    ui.click_id(("pages-view-mode", 0usize));
    assert_eq!(ui.export_form(|f| f.view_mode), Some(ViewMode::Grid));
    let z0 = ui.export_form(|f| f.zoom).unwrap();
    ui.click_id("pages-zoom-in");
    let z1 = ui.export_form(|f| f.zoom).unwrap();
    assert!(z1 > z0, "{z1} > {z0}");

    // Toggle Focus mode to hide the config sidebar.
    ui.click_id("pages-toggle-focus");
    assert!(ui.read(|ws, _| matches!(&ws.sheet, Some(Sheet::Export(f)) if f.focus_mode)));

    // Close and reopen via header button: page setup persisted!
    ui.click_id("export-close");
    assert_eq!(ui.sheet(), None);

    ui.click_id("export-button");
    assert_eq!(ui.sheet(), Some("export"));
    let (subtitle, epigraph, toc_on, persisted_paper) = ui
        .export_form(|f| (f.setup.subtitle.clone(), f.setup.epigraph.clone(), f.setup.toc_page, f.paper))
        .unwrap();
    assert_eq!(subtitle, "A story of light");
    assert_eq!(epigraph, "We grow used to miracles.");
    assert!(toc_on);
    assert_eq!(persisted_paper, Paper::Trade);
}

#[test]
fn grid_scroll_area_stays_strictly_above_bottom_bar() {
    let body = "# Chapter One\n\n".to_string() + &"On an exceptionally hot evening early in July a young man came out of the garret.\n\n".repeat(90);
    let mut ui = Ui::open(&body);
    ui.keys("cmd-shift-e");
    ui.click_id(("pages-view-mode", 0usize));
    ui.settle();
    let grid = ui.element("pages-grid").bounds();
    let canvas = ui.element("pages-canvas").bounds();
    let bar = ui.element(("pages-view-mode", 0usize)).bounds();
    assert!(grid.bottom() <= canvas.bottom(), "grid {grid:?} must not overflow canvas {canvas:?}");
    assert!(canvas.bottom() <= bar.top(), "canvas {canvas:?} must stay above bottom bar {bar:?}");
}

#[test]
fn chapter_opening_modes_and_word_count_persist() {
    let mut ui = Ui::open_sized("# Chapter One\n\nEste projeto de demonstração reúne os principais recursos do editor.\n", 1180., 960.);
    ui.keys("cmd-shift-e");
    assert_eq!(ui.sheet(), Some("export"));
    assert!(!ui.has_element("export-opening-count"), "hidden in Page style");

    // Switch to Book style (index 2 in Pdf styles: Page, Manuscript, Book).
    ui.click_id(("export-style", 2usize));
    assert_eq!(ui.export_form(|f| f.chapter_opening()), Some(ChapterOpening::Words(4)));
    assert!(ui.has_element("export-opening-count"));

    // Step word count up to 6 and verify.
    ui.click_id("export-opening-plus");
    ui.click_id("export-opening-plus");
    assert_eq!(ui.export_form(|f| f.chapter_opening()), Some(ChapterOpening::Words(6)));

    // Switch to First letter only: word count stepper hides, word count is remembered.
    ui.click_id(("export-opening", 1usize));
    assert_eq!(ui.export_form(|f| (f.opening_kind, f.chapter_opening())), Some((OpeningKind::FirstLetter, ChapterOpening::FirstLetter)));
    assert!(!ui.has_element("export-opening-count"));

    // Switch to Both: stepper reappears with the remembered 6 words.
    ui.click_id(("export-opening", 3usize));
    assert_eq!(ui.export_form(|f| f.chapter_opening()), Some(ChapterOpening::DropCapWords(6)));
    assert!(ui.has_element("export-opening-count"));

    // Switch to Pages tab and step down to 5.
    ui.click_id(("export-tab", 1usize));
    ui.click_id("pages-opening-minus");
    assert_eq!(ui.export_form(|f| f.chapter_opening()), Some(ChapterOpening::DropCapWords(5)));

    // Close and reopen: persisted in PageSetup.
    ui.click_id("export-close");
    ui.click_id("export-button");
    assert_eq!(ui.export_form(|f| f.chapter_opening()), Some(ChapterOpening::DropCapWords(5)));
}
