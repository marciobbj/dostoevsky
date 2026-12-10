use export::{FrontPage, Paper};

use crate::pages_ui::ViewMode;
use crate::sheets::Sheet;
use crate::ui_tests::Ui;

#[test]
fn open_configure_page_types_view_modes_and_persist() {
    let mut ui = Ui::open("# Preface\n\nOn an exceptionally hot evening early in July.\n");
    ui.keys("cmd-shift-l");
    assert_eq!(ui.sheet(), Some("pages"));

    // Fill subtitle on the expanded Title page card.
    ui.click_id("pages-f-subtitle");
    ui.type_text("A story of light");

    // Switch paper trim to 6×9" (index 3 in Paper::ALL).
    ui.click_id(("pages-paper", 3usize));
    let paper = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Pages(st)) => st.setup.paper_enum(),
        _ => panic!("expected pages sheet"),
    });
    assert_eq!(paper, Paper::Trade);

    // Enable Table of Contents (index 1) and Epigraph (index 3).
    ui.click_id(("pages-front-toggle", 1usize));
    ui.click_id(("pages-front-toggle", 3usize));
    ui.click_id("pages-f-epigraph");
    ui.type_text("We grow used to miracles.");

    // Move Epigraph up before Dedication.
    ui.click_id(("pages-front-up", 3usize));
    let order = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Pages(st)) => st.setup.order(),
        _ => panic!("expected pages sheet"),
    });
    assert_eq!(order, vec![FrontPage::TitlePage, FrontPage::TableOfContents, FrontPage::Epigraph, FrontPage::Dedication]);

    // Switch view modes and adjust zoom.
    ui.click_id(("pages-view-mode", 1usize));
    assert_eq!(
        ui.read(|ws, _| match &ws.sheet {
            Some(Sheet::Pages(st)) => st.mode,
            _ => panic!("expected pages sheet"),
        }),
        ViewMode::Spread
    );
    ui.click_id(("pages-view-mode", 2usize));
    assert_eq!(
        ui.read(|ws, _| match &ws.sheet {
            Some(Sheet::Pages(st)) => st.mode,
            _ => panic!("expected pages sheet"),
        }),
        ViewMode::Single
    );
    ui.click_id(("pages-view-mode", 0usize));
    let z0 = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Pages(st)) => st.zoom,
        _ => 0,
    });
    ui.click_id("pages-zoom-in");
    let z1 = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Pages(st)) => st.zoom,
        _ => 0,
    });
    assert!(z1 > z0, "{z1} > {z0}");

    // Toggle Focus mode to hide the config sidebar.
    ui.click_id("pages-toggle-focus");
    assert!(ui.read(|ws, _| matches!(&ws.sheet, Some(Sheet::Pages(st)) if st.focus_mode)));

    // Close and reopen via header button: setup persisted!
    ui.click_id("pages-close");
    assert_eq!(ui.sheet(), None);

    ui.click_id("pages-button");
    assert_eq!(ui.sheet(), Some("pages"));
    let (subtitle, epigraph, toc_on, persisted_paper) = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Pages(st)) => (
            st.setup.subtitle.clone(),
            st.setup.epigraph.clone(),
            st.setup.toc_page,
            st.setup.paper_enum(),
        ),
        _ => panic!("expected pages sheet"),
    });
    assert_eq!(subtitle, "A story of light");
    assert_eq!(epigraph, "We grow used to miracles.");
    assert!(toc_on);
    assert_eq!(persisted_paper, Paper::Trade);
}
