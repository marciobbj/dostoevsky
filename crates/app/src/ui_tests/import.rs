use export::{Book, Chapter, Note, Options, Paper, Style, Text};

use crate::import::{ImportKind, SplitMode};
use crate::sheets::Sheet;
use crate::ui_tests::{TempDir, Ui};

#[test]
fn import_docx_opens_sheet_previews_chapters_and_creates_book_project() {
    let dir = TempDir::new("ui-import-docx");
    let dest = dir.0.join("out");
    std::fs::create_dir_all(&dest).unwrap();

    // Generate a realistic multi-chapter .docx with formatting and a Word comment.
    let md1 = "# The Garret\n\nOn an *exceptionally* hot evening in **July**.\n";
    let at = md1.find("hot").unwrap();
    let book = Book {
        title: "Imported Novel".into(),
        author: "Clara Viana".into(),
        language: Some("en".into()),
        chapters: vec![
            Chapter {
                part: None,
                file_title: "One".into(),
                markdown: md1.into(),
                notes: vec![Note { range: at..at + 3, others: Vec::new(), comment: Some(("Vivid opening".into(), Some("Reviewer".into()))) }],
            },
            Chapter { part: None, file_title: "Two".into(), markdown: "# The Bridge\n\nMist rose above the river.\n".into(), notes: Vec::new() },
        ],
    };
    let mut opts = Options::new(Style::Book, Text::book(Paper::A5), Paper::A5);
    opts.my_comments = true;
    opts.title_page = false;
    let docx_path = dir.0.join("manuscript.docx");
    std::fs::write(&docx_path, export::docx::write(&book, &opts)).unwrap();

    let mut ui = Ui::open("Blank.\n");
    ui.win.update(|ws, window, cx| ws.open_import_path(docx_path.clone(), window, cx));
    ui.settle();
    assert_eq!(ui.sheet(), Some("import"));

    // Both chapters are previewed right away.
    assert!(ui.has_element(("import-chapter-row", 0usize)));
    assert!(ui.has_element(("import-chapter-row", 1usize)));

    // Switch destination to our temp output dir and toggle split modes.
    ui.win.update(|ws, _, cx| {
        if let Some(Sheet::Import(f)) = &mut ws.sheet {
            f.destination = dest.clone();
        }
        cx.notify();
    });
    ui.draw();

    ui.click_id(("import-split", 3usize)); // Don't split
    assert_eq!(ui.read(|ws, _| match &ws.sheet { Some(Sheet::Import(f)) => f.split, _ => SplitMode::Heading1 }), SplitMode::None);
    assert!(!ui.has_element(("import-chapter-row", 1usize)));

    ui.click_id(("import-split", 0usize)); // Heading 1
    assert!(ui.has_element(("import-chapter-row", 1usize)));
    assert_eq!(ui.read(|ws, _| match &ws.sheet { Some(Sheet::Import(f)) => f.kind, _ => ImportKind::SingleDocument }), ImportKind::BookProject);

    // Confirm import and verify the created Dostoevsky book project!
    ui.click_id("import-confirm");
    ui.settle();
    assert_eq!(ui.sheet(), None);

    let root = dest.join("Imported Novel");
    assert!(root.join(".dostoevsky").is_file(), "book settings created");
    assert!(root.join("pages.json").is_file(), "pages setup created");
    assert!(root.join("01-The-Garret.md").is_file(), "chapter 1 written");
    assert!(root.join("02-The-Bridge.md").is_file(), "chapter 2 written");
    let ch1 = std::fs::read_to_string(root.join("01-The-Garret.md")).unwrap();
    let loaded = crate::format::load(&ch1);
    assert_eq!(loaded.doc.clean_comments().len(), 1);
    assert_eq!(loaded.doc.clean_comments()[0].1.text, "Vivid opening");
}
