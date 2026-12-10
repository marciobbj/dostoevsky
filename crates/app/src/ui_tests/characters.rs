use crate::characters::Importance;
use crate::sheets::Sheet;
use crate::ui_tests::Ui;

#[test]
fn open_create_edit_and_persist_characters() {
    let mut ui = Ui::open("Raskólnikov stepped out onto the bridge. Raskólnikov looked down at the canal.\n");
    ui.keys("cmd-shift-b");
    assert_eq!(ui.sheet(), Some("characters"));

    // Empty state -> create first character (focuses the Name field automatically).
    ui.click_id("characters-empty-new");
    ui.type_text("Raskólnikov");

    // Switch importance to Secondary, then back to Main.
    ui.click_id(("char-imp", 1usize));
    let imp = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Characters(ed)) => ed.book.characters[0].importance,
        _ => panic!("expected characters sheet"),
    });
    assert_eq!(imp, Importance::Secondary);
    ui.click_id(("char-imp", 0usize));

    // Switch to Traits tab and add a preset trait.
    ui.click_id(("char-sec-tab", 1usize));
    ui.click_id(("char-preset", 0usize));
    ui.type_text("23");

    // Switch to Notes tab and type a multi-line note.
    ui.click_id(("char-sec-tab", 2usize));
    ui.click_id("char-notes");
    ui.type_text("Lives in a tiny garret.");
    ui.keys("enter");
    ui.type_text("Haunted by guilt.");

    // Close and reopen: everything persists to disk and reloads.
    ui.click_id("characters-done");
    assert_eq!(ui.sheet(), None);

    ui.click_id("characters-button");
    assert_eq!(ui.sheet(), Some("characters"));
    let (name, trait_val, notes) = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Characters(ed)) => {
            let c = &ed.book.characters[0];
            (c.name.clone(), c.traits[0].value.clone(), c.notes.clone())
        }
        _ => panic!("expected characters sheet"),
    });
    assert_eq!(name, "Raskólnikov");
    assert_eq!(trait_val, "23");
    assert_eq!(notes, "Lives in a tiny garret.\nHaunted by guilt.");

    // Clicking mentions closes the sheet and opens Find pre-filled with the character's name.
    ui.click_id("char-mentions");
    assert_eq!(ui.sheet(), None);
    let query = ui.read(|ws, cx| ws.find_bar().map(|b| b.read(cx).query.read(cx).field_text().to_string()));
    assert_eq!(query.as_deref(), Some("Raskólnikov"));
}

#[test]
fn duplicate_and_delete_with_confirmation() {
    let mut ui = Ui::open("Sônia spoke quietly.\n");
    ui.keys("cmd-shift-b");
    ui.click_id("characters-new-top");
    ui.type_text("Sônia");

    ui.click_id("char-duplicate");
    let count = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Characters(ed)) => ed.book.characters.len(),
        _ => 0,
    });
    assert_eq!(count, 2);

    // Delete asks for inline confirmation first.
    ui.click_id("char-delete");
    ui.click_id("char-delete-no");
    let count = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Characters(ed)) => ed.book.characters.len(),
        _ => 0,
    });
    assert_eq!(count, 2);

    ui.click_id("char-delete");
    ui.click_id("char-delete-yes");
    let count = ui.read(|ws, _| match &ws.sheet {
        Some(Sheet::Characters(ed)) => ed.book.characters.len(),
        _ => 0,
    });
    assert_eq!(count, 1);
}
