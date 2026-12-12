//! Multi-format document & book importer (no UI):
//! converts `.docx`, `.odt`, `.epub`, `.html`, `.rtf`, `.pdf`, `.md`, and `.txt` natively in pure
//! Rust, plus `.doc` via LibreOffice (`soffice`) when available, into a structured Dostoevsky Book
//! project or single Markdown document.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;

use l10n::tr;

use crate::pages::PageSetup;
use crate::project::{self, Kind, LookLines, Settings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportFormat {
    Docx,
    Doc,
    Odt,
    Epub,
    Html,
    Rtf,
    Markdown,
    Text,
    Pdf,
}

impl ImportFormat {
    pub fn from_path(path: &Path) -> Option<ImportFormat> {
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        match ext.as_str() {
            "docx" => Some(ImportFormat::Docx),
            "doc" => Some(ImportFormat::Doc),
            "odt" => Some(ImportFormat::Odt),
            "epub" => Some(ImportFormat::Epub),
            "html" | "htm" | "xhtml" => Some(ImportFormat::Html),
            "rtf" => Some(ImportFormat::Rtf),
            "md" | "markdown" => Some(ImportFormat::Markdown),
            "txt" | "text" => Some(ImportFormat::Text),
            "pdf" => Some(ImportFormat::Pdf),
            _ => None,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            ImportFormat::Docx => "DOCX",
            ImportFormat::Doc => "DOC",
            ImportFormat::Odt => "ODT",
            ImportFormat::Epub => "EPUB",
            ImportFormat::Html => "HTML",
            ImportFormat::Rtf => "RTF",
            ImportFormat::Markdown => "MD",
            ImportFormat::Text => "TXT",
            ImportFormat::Pdf => "PDF",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitMode {
    #[default]
    Heading1,
    Heading2,
    PartsAndChapters,
    None,
}

impl SplitMode {
    pub const ALL: [SplitMode; 4] = [SplitMode::Heading1, SplitMode::Heading2, SplitMode::PartsAndChapters, SplitMode::None];

    pub fn label(self) -> &'static str {
        match self {
            SplitMode::Heading1 => tr!("Heading 1"),
            SplitMode::Heading2 => tr!("Headings 1 & 2"),
            SplitMode::PartsAndChapters => tr!("Parts & chapters"),
            SplitMode::None => tr!("Don’t split"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportKind {
    #[default]
    BookProject,
    SingleDocument,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedComment {
    /// Character offset range inside the containing block's plain Markdown text.
    pub range: Range<usize>,
    pub text: String,
    pub author: Option<String>,
    pub date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportedBlock {
    Heading { level: u8, text: String },
    Paragraph { markdown: String, comments: Vec<ImportedComment> },
    Quote { markdown: String },
    ListItem { ordered: bool, index: usize, markdown: String },
    SceneBreak,
    /// Explicit chapter/file boundary (e.g. ePub spine items).
    SectionBreak,
}

#[derive(Clone, Debug, Default)]
pub struct ImportedDoc {
    pub source_path: PathBuf,
    pub format: Option<ImportFormat>,
    pub title: String,
    pub author: String,
    pub blocks: Vec<ImportedBlock>,
    pub warning: Option<String>,
}

impl ImportedDoc {
    pub fn comment_count(&self) -> usize {
        self.blocks
            .iter()
            .map(|b| match b {
                ImportedBlock::Paragraph { comments, .. } => comments.len(),
                _ => 0,
            })
            .sum()
    }

    /// Best default split mode for this imported document.
    pub fn recommended_split(&self) -> SplitMode {
        let h1 = self.blocks.iter().filter(|b| matches!(b, ImportedBlock::Heading { level: 1, .. })).count();
        let h2 = self.blocks.iter().filter(|b| matches!(b, ImportedBlock::Heading { level: 2, .. })).count();
        let sections = self.blocks.iter().filter(|b| matches!(b, ImportedBlock::SectionBreak)).count();
        if h1 >= 2 && h2 >= 2 {
            SplitMode::PartsAndChapters
        } else if h1 >= 2 || sections >= 1 {
            SplitMode::Heading1
        } else if h2 >= 2 {
            SplitMode::Heading2
        } else {
            SplitMode::Heading1
        }
    }
}

#[derive(Clone, Debug)]
pub struct PlannedChapter {
    pub part: Option<String>,
    pub title: String,
    pub filename: String,
    pub markdown: String,
    pub comments: Vec<ImportedComment>,
    pub words: usize,
    pub preview: String,
}

/// Loads and parses any supported file into an [`ImportedDoc`].
pub fn load_path(path: &Path) -> Result<ImportedDoc, String> {
    let format = ImportFormat::from_path(path).ok_or_else(|| tr!("Unsupported file format. Try .docx, .odt, .epub, .html, .rtf, .md, .txt, .doc or .pdf.").to_string())?;
    let mut doc = match format {
        ImportFormat::Docx => {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            parse_docx(&bytes)?
        }
        ImportFormat::Doc => load_legacy_doc(path)?,
        ImportFormat::Odt => {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            parse_odt(&bytes)?
        }
        ImportFormat::Epub => {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            parse_epub(&bytes)?
        }
        ImportFormat::Html => {
            let raw = read_text_lossy(path).map_err(|e| e.to_string())?;
            parse_html(&raw)
        }
        ImportFormat::Rtf => {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            parse_rtf(&bytes)
        }
        ImportFormat::Markdown => {
            let raw = read_text_lossy(path).map_err(|e| e.to_string())?;
            parse_markdown(&raw)
        }
        ImportFormat::Text => {
            let raw = read_text_lossy(path).map_err(|e| e.to_string())?;
            parse_plain_text(&raw)
        }
        ImportFormat::Pdf => load_pdf(path)?,
    };
    doc.source_path = path.to_path_buf();
    doc.format = Some(format);
    if doc.title.trim().is_empty() {
        doc.title = title_from_doc_or_path(&doc, path);
    }
    if doc.blocks.is_empty() {
        return Err(tr!("No readable text was found in this file.").to_string());
    }
    Ok(doc)
}

fn title_from_doc_or_path(doc: &ImportedDoc, path: &Path) -> String {
    if let Some(ImportedBlock::Heading { text, .. }) = doc.blocks.first() {
        let t = text.trim();
        if !t.is_empty() && doc.blocks.iter().filter(|b| matches!(b, ImportedBlock::Heading { level: 1, .. })).count() == 1 {
            return t.to_string();
        }
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let nice = export::title_from_stem(&stem);
    if nice.is_empty() { stem } else { nice }
}

fn read_text_lossy(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(decode_text(&bytes))
}

fn decode_text(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.strip_prefix('\u{feff}').unwrap_or(s).to_string();
    }
    let (decoded, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
    decoded.into_owned()
}

/// Converts a legacy `.doc` via LibreOffice headless into a temporary `.docx`.
fn load_legacy_doc(path: &Path) -> Result<ImportedDoc, String> {
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(unused_mut))]
    let mut candidates: Vec<PathBuf> = vec![PathBuf::from("soffice"), PathBuf::from("libreoffice")];
    #[cfg(windows)]
    {
        for var in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
            if let Ok(dir) = std::env::var(var) {
                candidates.push(PathBuf::from(dir).join("LibreOffice").join("program").join("soffice.exe"));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/Applications/LibreOffice.app/Contents/MacOS/soffice"));
    }
    let bin = candidates.into_iter().find(|cmd| Command::new(cmd).arg("--version").output().is_ok());
    let Some(cmd) = bin else {
        return Err(tr!("Legacy .doc files require LibreOffice installed, or save the file as .docx first.").to_string());
    };
    let tmp = std::env::temp_dir().join(format!("dostoevsky-import-doc-{}-{}", std::process::id(), now_nanos()));
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let status = Command::new(cmd)
        .args(["--headless", "--convert-to", "docx", "--outdir"])
        .arg(&tmp)
        .arg(path)
        .output()
        .map_err(|e| e.to_string())?;
    let converted = fs::read_dir(&tmp)
        .ok()
        .and_then(|mut it| it.find_map(|e| e.ok().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("docx")))));
    let res = match converted {
        Some(docx_path) if status.status.success() => fs::read(&docx_path).map_err(|e| e.to_string()).and_then(|b| parse_docx(&b)),
        _ => Err(tr!("Couldn’t convert the .doc file with LibreOffice. Try saving it as .docx.").to_string()),
    };
    let _ = fs::remove_dir_all(&tmp);
    res
}

fn extract_pdf_native(bytes: &[u8]) -> Result<String, String> {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pdf_extract::extract_text_from_mem_by_pages(bytes)));
    match res {
        Ok(Ok(pages)) => Ok(pages.join("\u{0c}")),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("pdf parser failed".into()),
    }
}

fn build_pdf_doc(raw: &str) -> Result<ImportedDoc, String> {
    let cleaned = clean_pdf_text(raw);
    if cleaned.trim().is_empty() {
        return Err(tr!("This PDF has no selectable text — it may contain scanned images.").to_string());
    }
    let mut doc = parse_plain_text(&cleaned);
    doc.warning = Some(tr!("PDF files contain positioned text without chapter structure — review headings and line breaks after importing.").to_string());
    Ok(doc)
}

/// Parses a `.pdf` natively in pure Rust (no external Poppler / `pdftotext` required).
pub fn parse_pdf(bytes: &[u8]) -> Result<ImportedDoc, String> {
    let raw = extract_pdf_native(bytes)
        .map_err(|_| tr!("Couldn’t read text from this PDF. It may be corrupted or password-protected.").to_string())?;
    build_pdf_doc(&raw)
}

/// Extracts text from a `.pdf` natively in pure Rust, falling back to `pdftotext` only if
/// installed on the system and the built-in extractor cannot decode the file.
fn load_pdf(path: &Path) -> Result<ImportedDoc, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    match parse_pdf(&bytes) {
        Ok(doc) => Ok(doc),
        Err(native_err) => {
            if let Ok(output) = Command::new("pdftotext").arg(path).arg("-").output() {
                if output.status.success() {
                    let raw = String::from_utf8_lossy(&output.stdout);
                    if let Ok(doc) = build_pdf_doc(&raw) {
                        return Ok(doc);
                    }
                }
            }
            Err(native_err)
        }
    }
}

fn clean_pdf_text(raw: &str) -> String {
    let mut out = String::new();
    let mut para = String::new();
    let flush = |para: &mut String, out: &mut String| {
        let t = para.trim();
        if !t.is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(t);
        }
        para.clear();
    };
    for page in raw.split('\u{0c}') {
        for raw_line in page.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                flush(&mut para, &mut out);
                continue;
            }
            // Drop standalone page numbers (e.g., "14", "- 14 -", "iv").
            let stripped = line.trim_matches(|c: char| c == '-' || c == '—' || c == '–' || c.is_whitespace());
            if !stripped.is_empty() && stripped.len() <= 5 && stripped.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if looks_like_plain_heading(line) {
                flush(&mut para, &mut out);
                if !out.is_empty() {
                    out.push_str("\n\n");
                }
                out.push_str(line);
                continue;
            }
            if para.ends_with('-') && line.chars().next().is_some_and(char::is_lowercase) {
                para.pop();
                para.push_str(line);
            } else {
                if !para.is_empty() {
                    para.push(' ');
                }
                para.push_str(line);
            }
        }
        flush(&mut para, &mut out);
    }
    out
}

fn now_nanos() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

// ============================================================================
// Minimal, strict-enough XML tokenizer for DOCX, ODT, EPUB/XHTML & HTML
// ============================================================================

#[derive(Debug, Clone)]
enum XmlToken<'a> {
    Start { name: &'a str, attrs: Vec<(&'a str, String)>, empty: bool },
    End(&'a str),
    Text(String),
}

fn tokenize_xml(input: &str) -> Vec<XmlToken<'_>> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = Vec::new();
    while i < len {
        if bytes[i] == b'<' {
            // Comment <!-- ... -->
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                } else {
                    break;
                }
            }
            // CDATA <![CDATA[ ... ]]>
            if input[i..].starts_with("<![CDATA[") {
                if let Some(end) = input[i + 9..].find("]]>") {
                    out.push(XmlToken::Text(input[i + 9..i + 9 + end].to_string()));
                    i += 9 + end + 3;
                    continue;
                } else {
                    break;
                }
            }
            // Processing instruction <? ... ?> or doctype <! ... >
            if input[i..].starts_with("<?") {
                if let Some(end) = input[i + 2..].find("?>") {
                    i += 2 + end + 2;
                    continue;
                } else {
                    break;
                }
            }
            if input[i..].starts_with("<!") {
                if let Some(end) = input[i + 2..].find('>') {
                    i += 2 + end + 1;
                    continue;
                } else {
                    break;
                }
            }
            // End tag </name>
            if i + 1 < len && bytes[i + 1] == b'/' {
                let start = i + 2;
                let mut j = start;
                while j < len && bytes[j] != b'>' && !bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let name = &input[start..j];
                while j < len && bytes[j] != b'>' {
                    j += 1;
                }
                out.push(XmlToken::End(name));
                i = (j + 1).min(len);
                continue;
            }
            // Start tag <name attr="val" ... /?>
            let start = i + 1;
            let mut j = start;
            while j < len && !matches!(bytes[j], b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n') {
                j += 1;
            }
            let name = &input[start..j];
            let mut attrs = Vec::new();
            let mut empty = false;
            while j < len {
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= len {
                    break;
                }
                if bytes[j] == b'/' {
                    empty = true;
                    j += 1;
                    while j < len && bytes[j] != b'>' {
                        j += 1;
                    }
                    break;
                }
                if bytes[j] == b'>' {
                    break;
                }
                let a_start = j;
                while j < len && !matches!(bytes[j], b'=' | b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n') {
                    j += 1;
                }
                let a_name = &input[a_start..j];
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let mut val = String::new();
                if j < len && bytes[j] == b'=' {
                    j += 1;
                    while j < len && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let q = bytes[j];
                        j += 1;
                        let v_start = j;
                        while j < len && bytes[j] != q {
                            j += 1;
                        }
                        val = decode_entities(&input[v_start..j]);
                        if j < len {
                            j += 1;
                        }
                    } else {
                        let v_start = j;
                        while j < len && !matches!(bytes[j], b'>' | b' ' | b'\t' | b'\r' | b'\n') {
                            j += 1;
                        }
                        val = decode_entities(&input[v_start..j]);
                    }
                }
                if !a_name.is_empty() {
                    attrs.push((a_name, val));
                }
            }
            if !name.is_empty() {
                out.push(XmlToken::Start { name, attrs, empty });
            }
            i = (j + 1).min(len);
        } else {
            let start = i;
            while i < len && bytes[i] != b'<' {
                i += 1;
            }
            out.push(XmlToken::Text(decode_entities(&input[start..i])));
        }
    }
    out
}

fn local_name(tag: &str) -> &str {
    tag.rsplit_once(':').map_or(tag, |(_, local)| local)
}

fn attr<'a>(attrs: &'a [(&'a str, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| *k == key || local_name(k) == key).map(|(_, v)| v.as_str())
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        let Some(semi) = rest.find(';').filter(|&p| p <= 12) else {
            out.push('&');
            continue;
        };
        let ent = &rest[..semi];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "hellip" => Some('…'),
            "lsquo" => Some('‘'),
            "rsquo" => Some('’'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            "laquo" => Some('«'),
            "raquo" => Some('»'),
            "copy" => Some('©'),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
            }
        }
    }
    out.push_str(rest);
    out
}

fn zip_entry_str(entries: &[(String, Vec<u8>)], name: &str) -> Option<String> {
    entries.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, data)| decode_text(data))
}

fn extract_core_metadata(xml: &str) -> (String, String) {
    let mut title = String::new();
    let mut author = String::new();
    let mut in_title = false;
    let mut in_creator = false;
    for tok in tokenize_xml(xml) {
        match tok {
            XmlToken::Start { name, empty: false, .. } => match local_name(name) {
                "title" => in_title = true,
                "creator" => in_creator = true,
                _ => {}
            },
            XmlToken::End(name) => match local_name(name) {
                "title" => in_title = false,
                "creator" => in_creator = false,
                _ => {}
            },
            XmlToken::Text(t) => {
                if in_title {
                    title.push_str(&t);
                } else if in_creator {
                    author.push_str(&t);
                }
            }
            _ => {}
        }
    }
    (title.trim().to_string(), author.trim().to_string())
}

// ============================================================================
// DOCX parser (Word, Google Docs, LibreOffice)
// ============================================================================

#[derive(Clone, Copy, Debug, Default)]
struct DocxStyleInfo {
    heading: Option<u8>,
    is_quote: bool,
}

fn parse_docx_styles(xml: &str) -> HashMap<String, DocxStyleInfo> {
    let mut map = HashMap::new();
    let mut cur_id: Option<String> = None;
    let mut cur = DocxStyleInfo::default();
    let mut in_style = false;
    for tok in tokenize_xml(xml) {
        match tok {
            XmlToken::Start { name, attrs, empty } => match local_name(name) {
                "style" if !empty => {
                    in_style = true;
                    cur_id = attr(&attrs, "styleId").map(str::to_string);
                    cur = DocxStyleInfo::default();
                    if let Some(id) = &cur_id {
                        cur = classify_style_name(id);
                    }
                }
                "name" if in_style => {
                    if let Some(val) = attr(&attrs, "val") {
                        let c = classify_style_name(val);
                        if cur.heading.is_none() {
                            cur.heading = c.heading;
                        }
                        cur.is_quote |= c.is_quote;
                    }
                }
                "outlineLvl" if in_style => {
                    if let Some(v) = attr(&attrs, "val").and_then(|s| s.parse::<u8>().ok()) {
                        if v <= 5 {
                            cur.heading = Some((v + 1).min(3));
                        }
                    }
                }
                _ => {}
            },
            XmlToken::End(name) if local_name(name) == "style" => {
                if let Some(id) = cur_id.take() {
                    map.insert(id, cur);
                }
                in_style = false;
            }
            _ => {}
        }
    }
    map
}

fn classify_style_name(name: &str) -> DocxStyleInfo {
    let low = name.trim().to_lowercase();
    let mut info = DocxStyleInfo::default();
    if low == "title" || low == "título" || low == "titulo" || low == "titre" || low == "titel" {
        info.heading = Some(1);
    } else if low.contains("heading")
        || low.contains("título")
        || low.contains("titulo")
        || low.contains("ttulo")
        || low.contains("titre")
        || low.contains("überschrift")
        || low.contains("berschrift")
        || low.contains("заголовок")
    {
        if let Some(d) = low.chars().find(|c| c.is_ascii_digit()).and_then(|c| c.to_digit(10)) {
            if (1..=6).contains(&d) {
                info.heading = Some((d as u8).min(3));
            }
        }
    }
    if low.contains("quote") || low.contains("cita") || low.contains("zitat") || low.contains("цитат") {
        info.is_quote = true;
    }
    info
}

#[derive(Clone, Debug)]
struct RawComment {
    author: Option<String>,
    date: Option<String>,
    text: String,
}

fn parse_docx_comments(xml: &str) -> HashMap<String, RawComment> {
    let mut out = HashMap::new();
    let mut cur_id: Option<String> = None;
    let mut cur_author: Option<String> = None;
    let mut cur_date: Option<String> = None;
    let mut cur_text = String::new();
    let mut in_t = false;
    for tok in tokenize_xml(xml) {
        match tok {
            XmlToken::Start { name, attrs, empty } => match local_name(name) {
                "comment" if !empty => {
                    cur_id = attr(&attrs, "id").map(str::to_string);
                    cur_author = attr(&attrs, "author").map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
                    cur_date = attr(&attrs, "date").map(|d| d.chars().take(10).collect());
                    cur_text.clear();
                }
                "p" if cur_id.is_some() && !cur_text.is_empty() => cur_text.push(' '),
                "t" if cur_id.is_some() && !empty => in_t = true,
                _ => {}
            },
            XmlToken::End(name) => match local_name(name) {
                "t" => in_t = false,
                "comment" => {
                    if let Some(id) = cur_id.take() {
                        let t = cur_text.trim().to_string();
                        if !t.is_empty() {
                            out.insert(id, RawComment { author: cur_author.take(), date: cur_date.take(), text: t });
                        }
                    }
                }
                _ => {}
            },
            XmlToken::Text(t) if in_t => cur_text.push_str(&t),
            _ => {}
        }
    }
    out
}

pub fn parse_docx(bytes: &[u8]) -> Result<ImportedDoc, String> {
    let entries = export::zip::read(bytes).ok_or_else(|| tr!("This file isn’t a valid .docx archive.").to_string())?;
    let doc_xml = zip_entry_str(&entries, "word/document.xml").ok_or_else(|| tr!("Missing word/document.xml inside .docx.").to_string())?;
    let (title, author) = zip_entry_str(&entries, "docProps/core.xml").map(|x| extract_core_metadata(&x)).unwrap_or_default();
    let styles = zip_entry_str(&entries, "word/styles.xml").map(|x| parse_docx_styles(&x)).unwrap_or_default();
    let comments_map = zip_entry_str(&entries, "word/comments.xml").map(|x| parse_docx_comments(&x)).unwrap_or_default();

    let mut blocks = Vec::new();
    let mut in_p = false;
    let mut in_ppr = false;
    let mut in_r = false;
    let mut in_rpr = false;
    let mut in_t = false;
    let mut in_del = 0usize;

    let mut heading_lvl: Option<u8> = None;
    let mut is_quote = false;
    let mut is_list = false;
    let mut has_bottom_border = false;

    let mut run_bold = false;
    let mut run_italic = false;
    let mut run_buf = String::new();

    let mut para_md = String::new();
    let mut para_chars = 0usize;
    let mut active_comments: HashMap<String, usize> = HashMap::new();
    let mut para_comments: Vec<ImportedComment> = Vec::new();

    let flush_run = |run_buf: &mut String, bold: bool, italic: bool, para_md: &mut String, para_chars: &mut usize| {
        if run_buf.is_empty() {
            return;
        }
        let formatted = format_inline(run_buf, bold, italic);
        *para_chars += formatted.chars().count();
        para_md.push_str(&formatted);
        run_buf.clear();
    };

    for tok in tokenize_xml(&doc_xml) {
        match tok {
            XmlToken::Start { name, attrs, empty } => match local_name(name) {
                "del" | "delText" | "instrText" if !empty => in_del += 1,
                "p" if !empty => {
                    in_p = true;
                    heading_lvl = None;
                    is_quote = false;
                    is_list = false;
                    has_bottom_border = false;
                    para_md.clear();
                    para_chars = 0;
                    para_comments.clear();
                    active_comments.clear();
                }
                "pPr" if in_p && !empty => in_ppr = true,
                "pStyle" if in_ppr => {
                    if let Some(val) = attr(&attrs, "val") {
                        let info = styles.get(val).copied().unwrap_or_else(|| classify_style_name(val));
                        if info.heading.is_some() {
                            heading_lvl = info.heading;
                        }
                        is_quote |= info.is_quote;
                    }
                }
                "outlineLvl" if in_ppr => {
                    if let Some(v) = attr(&attrs, "val").and_then(|s| s.parse::<u8>().ok()) {
                        if v <= 5 {
                            heading_lvl = Some((v + 1).min(3));
                        }
                    }
                }
                "numPr" if in_ppr => is_list = true,
                "bottom" if in_ppr => {
                    if attr(&attrs, "val").is_some_and(|v| v != "none" && v != "nil") {
                        has_bottom_border = true;
                    }
                }
                "commentRangeStart" if in_p => {
                    flush_run(&mut run_buf, run_bold, run_italic, &mut para_md, &mut para_chars);
                    if let Some(id) = attr(&attrs, "id") {
                        active_comments.insert(id.to_string(), para_chars);
                    }
                }
                "commentRangeEnd" if in_p => {
                    flush_run(&mut run_buf, run_bold, run_italic, &mut para_md, &mut para_chars);
                    if let Some(id) = attr(&attrs, "id") {
                        if let (Some(start), Some(raw)) = (active_comments.remove(id), comments_map.get(id)) {
                            let end = para_chars;
                            if end > start {
                                para_comments.push(ImportedComment {
                                    range: start..end,
                                    text: raw.text.clone(),
                                    author: raw.author.clone(),
                                    date: raw.date.clone(),
                                });
                            }
                        }
                    }
                }
                "r" if in_p && !empty && in_del == 0 => {
                    in_r = true;
                    run_bold = false;
                    run_italic = false;
                    run_buf.clear();
                }
                "rPr" if in_r && !empty => in_rpr = true,
                "b" | "bCs" if in_rpr => {
                    run_bold = !matches!(attr(&attrs, "val"), Some("0" | "false"));
                }
                "i" | "iCs" if in_rpr => {
                    run_italic = !matches!(attr(&attrs, "val"), Some("0" | "false"));
                }
                "t" if in_r && in_del == 0 && !empty => in_t = true,
                "tab" if in_r && in_del == 0 => run_buf.push(' '),
                "br" if in_r && in_del == 0 && attr(&attrs, "type") != Some("page") => {
                    run_buf.push('\n');
                }
                _ => {}
            },
            XmlToken::End(name) => match local_name(name) {
                "del" | "delText" | "instrText" => in_del = in_del.saturating_sub(1),
                "t" => in_t = false,
                "rPr" => in_rpr = false,
                "r" if in_r => {
                    flush_run(&mut run_buf, run_bold, run_italic, &mut para_md, &mut para_chars);
                    in_r = false;
                }
                "pPr" => in_ppr = false,
                "p" if in_p => {
                    flush_run(&mut run_buf, run_bold, run_italic, &mut para_md, &mut para_chars);
                    push_imported_paragraph(&mut blocks, &para_md, heading_lvl, is_quote, is_list, has_bottom_border, &para_comments);
                    in_p = false;
                }
                _ => {}
            },
            XmlToken::Text(t) if in_t && in_del == 0 => run_buf.push_str(&t),
            _ => {}
        }
    }

    Ok(ImportedDoc { title, author, blocks, ..Default::default() })
}

fn push_imported_paragraph(
    blocks: &mut Vec<ImportedBlock>,
    raw_md: &str,
    heading_lvl: Option<u8>,
    is_quote: bool,
    is_list: bool,
    has_bottom_border: bool,
    comments: &[ImportedComment],
) {
    let trimmed = raw_md.trim();
    if trimmed.is_empty() {
        if has_bottom_border {
            blocks.push(ImportedBlock::SceneBreak);
        }
        return;
    }
    if is_scene_break_line(trimmed) {
        blocks.push(ImportedBlock::SceneBreak);
        return;
    }
    if let Some(level) = heading_lvl {
        let plain = strip_inline_markers(trimmed);
        if !plain.is_empty() {
            blocks.push(ImportedBlock::Heading { level: level.clamp(1, 3), text: plain });
        }
        return;
    }
    if is_quote {
        blocks.push(ImportedBlock::Quote { markdown: trimmed.to_string() });
    } else if is_list {
        blocks.push(ImportedBlock::ListItem { ordered: false, index: 1, markdown: trimmed.to_string() });
    } else {
        // Adjust comment ranges for leading whitespace trimmed from `raw_md`.
        let lead = raw_md.chars().take_while(|c| c.is_whitespace()).count();
        let trimmed_len = trimmed.chars().count();
        let shifted: Vec<ImportedComment> = comments
            .iter()
            .filter_map(|c| {
                let s = c.range.start.saturating_sub(lead).min(trimmed_len);
                let e = c.range.end.saturating_sub(lead).min(trimmed_len);
                (e > s).then(|| ImportedComment { range: s..e, text: c.text.clone(), author: c.author.clone(), date: c.date.clone() })
            })
            .collect();
        blocks.push(ImportedBlock::Paragraph { markdown: trimmed.to_string(), comments: shifted });
    }
}

fn format_inline(text: &str, bold: bool, italic: bool) -> String {
    if (!bold && !italic) || text.trim().is_empty() {
        return text.to_string();
    }
    let lead_bytes = text.len() - text.trim_start().len();
    let trail_bytes = text.len() - text.trim_end().len();
    let core = &text[lead_bytes..text.len() - trail_bytes];
    let marker = match (bold, italic) {
        (true, true) => "***",
        (true, false) => "**",
        (false, true) => "*",
        (false, false) => "",
    };
    format!("{}{marker}{core}{marker}{}", &text[..lead_bytes], &text[text.len() - trail_bytes..])
}

fn strip_inline_markers(s: &str) -> String {
    s.replace("***", "").replace("**", "").replace('*', "").trim().to_string()
}

fn is_scene_break_line(s: &str) -> bool {
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    matches!(compact.as_str(), "***" | "---" | "___" | "* * *" | "•••" | "~~~") || (compact.len() >= 3 && compact.chars().all(|c| c == '*' || c == '-' || c == '—'))
}

// ============================================================================
// ODT parser (LibreOffice Writer / OpenDocument)
// ============================================================================

pub fn parse_odt(bytes: &[u8]) -> Result<ImportedDoc, String> {
    let entries = export::zip::read(bytes).ok_or_else(|| tr!("This file isn’t a valid .odt archive.").to_string())?;
    let content_xml = zip_entry_str(&entries, "content.xml").ok_or_else(|| tr!("Missing content.xml inside .odt.").to_string())?;
    let (title, author) = zip_entry_str(&entries, "meta.xml").map(|x| extract_core_metadata(&x)).unwrap_or_default();

    // Extract bold/italic automatic styles from content.xml + styles.xml.
    let mut text_styles: HashMap<String, (bool, bool)> = HashMap::new();
    for xml in [zip_entry_str(&entries, "styles.xml"), Some(content_xml.clone())].into_iter().flatten() {
        let mut cur_name: Option<String> = None;
        let mut bold = false;
        let mut italic = false;
        for tok in tokenize_xml(&xml) {
            match tok {
                XmlToken::Start { name, attrs, empty } => match local_name(name) {
                    "style" if !empty => {
                        cur_name = attr(&attrs, "name").map(str::to_string);
                        bold = false;
                        italic = false;
                    }
                    "text-properties" if cur_name.is_some() => {
                        if matches!(attr(&attrs, "font-weight"), Some("bold" | "700" | "800" | "900")) {
                            bold = true;
                        }
                        if matches!(attr(&attrs, "font-style"), Some("italic" | "oblique")) {
                            italic = true;
                        }
                    }
                    _ => {}
                },
                XmlToken::End(name) if local_name(name) == "style" => {
                    if let Some(n) = cur_name.take() {
                        if bold || italic {
                            text_styles.insert(n, (bold, italic));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let mut blocks = Vec::new();
    let mut in_body = false;
    let mut in_block = false;
    let mut heading_lvl: Option<u8> = None;
    let mut in_list = 0usize;
    let mut style_stack: Vec<(bool, bool)> = Vec::new();
    let mut buf = String::new();
    let mut buf_chars = 0usize;

    // ODT inline annotations (`office:annotation`)
    let mut in_annotation = false;
    let mut ann_creator = false;
    let mut ann_date = false;
    let mut ann_author = String::new();
    let mut ann_date_s = String::new();
    let mut ann_text = String::new();
    let mut para_comments: Vec<ImportedComment> = Vec::new();

    for tok in tokenize_xml(&content_xml) {
        match tok {
            XmlToken::Start { name, attrs, empty } => {
                let loc = local_name(name);
                if loc == "text" && name.starts_with("office:") && !empty {
                    in_body = true;
                    continue;
                }
                if !in_body {
                    continue;
                }
                if in_annotation {
                    match loc {
                        "creator" if !empty => ann_creator = true,
                        "date" if !empty => ann_date = true,
                        "p" if !ann_text.is_empty() => ann_text.push(' '),
                        _ => {}
                    }
                    continue;
                }
                match loc {
                    "list" if !empty => in_list += 1,
                    "annotation" if !empty => {
                        in_annotation = true;
                        ann_author.clear();
                        ann_date_s.clear();
                        ann_text.clear();
                    }
                    "h" if !empty => {
                        in_block = true;
                        heading_lvl = Some(attr(&attrs, "outline-level").and_then(|s| s.parse::<u8>().ok()).unwrap_or(1).clamp(1, 3));
                        buf.clear();
                        buf_chars = 0;
                        para_comments.clear();
                    }
                    "p" if !empty => {
                        in_block = true;
                        heading_lvl = None;
                        buf.clear();
                        buf_chars = 0;
                        para_comments.clear();
                    }
                    "span" if in_block && !empty => {
                        let st = attr(&attrs, "style-name").and_then(|s| text_styles.get(s).copied()).unwrap_or((false, false));
                        let prev = style_stack.last().copied().unwrap_or((false, false));
                        style_stack.push((prev.0 || st.0, prev.1 || st.1));
                    }
                    "s" if in_block => {
                        let count = attr(&attrs, "c").and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
                        for _ in 0..count {
                            buf.push(' ');
                            buf_chars += 1;
                        }
                    }
                    "tab" if in_block => {
                        buf.push(' ');
                        buf_chars += 1;
                    }
                    "line-break" if in_block => {
                        buf.push('\n');
                        buf_chars += 1;
                    }
                    _ => {}
                }
            }
            XmlToken::End(name) => {
                let loc = local_name(name);
                if loc == "text" && name.starts_with("office:") {
                    in_body = false;
                    continue;
                }
                if !in_body {
                    continue;
                }
                if in_annotation {
                    match loc {
                        "creator" => ann_creator = false,
                        "date" => ann_date = false,
                        "annotation" => {
                            in_annotation = false;
                            let t = ann_text.trim().to_string();
                            if !t.is_empty() && in_block {
                                // Anchor the ODT point annotation to the preceding word when present.
                                let end = buf_chars;
                                let start = last_word_start(&buf).unwrap_or(0);
                                if end > start {
                                    para_comments.push(ImportedComment {
                                        range: start..end,
                                        text: t,
                                        author: (!ann_author.trim().is_empty()).then(|| ann_author.trim().to_string()),
                                        date: (!ann_date_s.trim().is_empty()).then(|| ann_date_s.trim().chars().take(10).collect()),
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                match loc {
                    "list" => in_list = in_list.saturating_sub(1),
                    "span" if in_block => {
                        style_stack.pop();
                    }
                    "h" | "p" if in_block => {
                        push_imported_paragraph(&mut blocks, &buf, heading_lvl, false, in_list > 0, false, &para_comments);
                        in_block = false;
                        style_stack.clear();
                    }
                    _ => {}
                }
            }
            XmlToken::Text(t) if in_body => {
                if in_annotation {
                    if ann_creator {
                        ann_author.push_str(&t);
                    } else if ann_date {
                        ann_date_s.push_str(&t);
                    } else {
                        ann_text.push_str(&t);
                    }
                } else if in_block {
                    let (b, i) = style_stack.last().copied().unwrap_or((false, false));
                    let formatted = format_inline(&t, b, i);
                    buf_chars += formatted.chars().count();
                    buf.push_str(&formatted);
                }
            }
            _ => {}
        }
    }

    Ok(ImportedDoc { title, author, blocks, ..Default::default() })
}

fn last_word_start(s: &str) -> Option<usize> {
    let chars: Vec<char> = s.chars().collect();
    let mut end = chars.len();
    while end > 0 && chars[end - 1].is_whitespace() {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let mut start = end;
    while start > 0 && !chars[start - 1].is_whitespace() {
        start -= 1;
    }
    Some(start)
}

// ============================================================================
// EPUB parser (ZIP + OPF manifest/spine + XHTML)
// ============================================================================

pub fn parse_epub(bytes: &[u8]) -> Result<ImportedDoc, String> {
    let entries = export::zip::read(bytes).ok_or_else(|| tr!("This file isn’t a valid .epub archive.").to_string())?;
    let opf_path = zip_entry_str(&entries, "META-INF/container.xml")
        .and_then(|c| {
            tokenize_xml(&c).into_iter().find_map(|tok| match tok {
                XmlToken::Start { name, attrs, .. } if local_name(name) == "rootfile" => attr(&attrs, "full-path").map(str::to_string),
                _ => None,
            })
        })
        .or_else(|| entries.iter().find(|(n, _)| n.ends_with(".opf")).map(|(n, _)| n.clone()))
        .ok_or_else(|| tr!("Missing OPF manifest inside .epub.").to_string())?;

    let opf_xml = zip_entry_str(&entries, &opf_path).ok_or_else(|| tr!("Missing OPF manifest inside .epub.").to_string())?;
    let (title, author) = extract_core_metadata(&opf_xml);
    let base_dir = opf_path.rsplit_once('/').map_or("", |(d, _)| d);

    let mut manifest: HashMap<String, (String, String)> = HashMap::new();
    let mut spine: Vec<String> = Vec::new();
    for tok in tokenize_xml(&opf_xml) {
        if let XmlToken::Start { name, attrs, .. } = tok {
            match local_name(name) {
                "item" => {
                    if let (Some(id), Some(href)) = (attr(&attrs, "id"), attr(&attrs, "href")) {
                        let media = attr(&attrs, "media-type").unwrap_or("").to_string();
                        let props = attr(&attrs, "properties").unwrap_or("");
                        if !props.split_whitespace().any(|p| p == "nav") {
                            manifest.insert(id.to_string(), (href.to_string(), media));
                        }
                    }
                }
                "itemref" => {
                    if let Some(idref) = attr(&attrs, "idref") {
                        if attr(&attrs, "linear") != Some("no") {
                            spine.push(idref.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let mut blocks = Vec::new();
    for idref in spine {
        let Some((href, media)) = manifest.get(&idref) else { continue };
        if !media.is_empty() && !media.contains("html") && !media.contains("xml") {
            continue;
        }
        let full = if base_dir.is_empty() { href.clone() } else { format!("{base_dir}/{href}") };
        let Some(xhtml) = zip_entry_str(&entries, &full) else { continue };
        let parsed = parse_html(&xhtml);
        if parsed.blocks.is_empty() {
            continue;
        }
        if !blocks.is_empty() {
            blocks.push(ImportedBlock::SectionBreak);
        }
        blocks.extend(parsed.blocks);
    }

    Ok(ImportedDoc { title, author, blocks, ..Default::default() })
}

// ============================================================================
// HTML / XHTML parser
// ============================================================================

pub fn parse_html(input: &str) -> ImportedDoc {
    let mut title = String::new();
    let mut author = String::new();
    let mut blocks = Vec::new();

    let mut skip_depth = 0usize;
    let mut in_title = false;
    let mut in_blockquote = 0usize;
    let mut list_stack: Vec<(bool, usize)> = Vec::new();
    let mut bold = 0usize;
    let mut italic = 0usize;
    let mut cur_heading: Option<u8> = None;
    let mut cur_buf = String::new();
    let mut cur_list_item: Option<(bool, usize)> = None;

    let flush = |blocks: &mut Vec<ImportedBlock>, cur_buf: &mut String, cur_heading: &mut Option<u8>, cur_list_item: &mut Option<(bool, usize)>, in_blockquote: usize| {
        let trimmed = collapse_html_spaces(cur_buf);
        cur_buf.clear();
        let h = cur_heading.take();
        let li = cur_list_item.take();
        if trimmed.is_empty() {
            return;
        }
        if is_scene_break_line(&trimmed) {
            blocks.push(ImportedBlock::SceneBreak);
            return;
        }
        if let Some(lvl) = h {
            let plain = strip_inline_markers(&trimmed);
            if !plain.is_empty() {
                blocks.push(ImportedBlock::Heading { level: lvl, text: plain });
            }
        } else if let Some((ordered, index)) = li {
            blocks.push(ImportedBlock::ListItem { ordered, index, markdown: trimmed });
        } else if in_blockquote > 0 {
            blocks.push(ImportedBlock::Quote { markdown: trimmed });
        } else {
            blocks.push(ImportedBlock::Paragraph { markdown: trimmed, comments: Vec::new() });
        }
    };

    for tok in tokenize_xml(input) {
        match tok {
            XmlToken::Start { name, attrs, empty } => {
                let tag = local_name(name).to_lowercase();
                if matches!(tag.as_str(), "script" | "style" | "nav" | "svg") {
                    if !empty {
                        skip_depth += 1;
                    }
                    continue;
                }
                if skip_depth > 0 {
                    continue;
                }
                match tag.as_str() {
                    "title" if !empty => in_title = true,
                    "meta" => {
                        if attr(&attrs, "name").is_some_and(|n| n.eq_ignore_ascii_case("author")) {
                            if let Some(c) = attr(&attrs, "content") {
                                author = c.trim().to_string();
                            }
                        }
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        let lvl = tag[1..].parse::<u8>().unwrap_or(1).clamp(1, 3);
                        cur_heading = Some(lvl);
                    }
                    "p" | "div" => {
                        if !cur_buf.trim().is_empty() {
                            flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        }
                    }
                    "blockquote" if !empty => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        in_blockquote += 1;
                    }
                    "ul" if !empty => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        list_stack.push((false, 0));
                    }
                    "ol" if !empty => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        list_stack.push((true, 0));
                    }
                    "li" => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        if let Some((ordered, idx)) = list_stack.last_mut() {
                            *idx += 1;
                            cur_list_item = Some((*ordered, *idx));
                        } else {
                            cur_list_item = Some((false, 1));
                        }
                    }
                    "hr" => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        blocks.push(ImportedBlock::SceneBreak);
                    }
                    "br" => cur_buf.push('\n'),
                    "strong" | "b" if !empty => bold += 1,
                    "em" | "i" if !empty => italic += 1,
                    _ => {}
                }
            }
            XmlToken::End(name) => {
                let tag = local_name(name).to_lowercase();
                if matches!(tag.as_str(), "script" | "style" | "nav" | "svg") {
                    skip_depth = skip_depth.saturating_sub(1);
                    continue;
                }
                if skip_depth > 0 {
                    continue;
                }
                match tag.as_str() {
                    "title" => in_title = false,
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "li" => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                    }
                    "blockquote" => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        in_blockquote = in_blockquote.saturating_sub(1);
                    }
                    "ul" | "ol" => {
                        flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);
                        list_stack.pop();
                    }
                    "strong" | "b" => bold = bold.saturating_sub(1),
                    "em" | "i" => italic = italic.saturating_sub(1),
                    _ => {}
                }
            }
            XmlToken::Text(t) if skip_depth == 0 => {
                if in_title {
                    title.push_str(&t);
                } else {
                    let formatted = format_inline(&t, bold > 0, italic > 0);
                    cur_buf.push_str(&formatted);
                }
            }
            _ => {}
        }
    }
    flush(&mut blocks, &mut cur_buf, &mut cur_heading, &mut cur_list_item, in_blockquote);

    ImportedDoc { title: title.trim().to_string(), author, blocks, ..Default::default() }
}

fn collapse_html_spaces(s: &str) -> String {
    let mut lines = Vec::new();
    for line in s.split('\n') {
        let collapsed: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            lines.push(collapsed);
        }
    }
    lines.join("\n")
}

// ============================================================================
// RTF parser (Scrivener, WordPad, TextEdit)
// ============================================================================

pub fn parse_rtf(bytes: &[u8]) -> ImportedDoc {
    let mut title = String::new();
    let mut author = String::new();
    let mut blocks = Vec::new();

    #[derive(Clone, Copy)]
    struct State {
        bold: bool,
        italic: bool,
        uc: usize,
        skip: bool,
        capture: u8, // 0 = body, 1 = title, 2 = author
    }

    let mut stack = vec![State { bold: false, italic: false, uc: 1, skip: false, capture: 0 }];
    let mut cur_run = String::new();
    let mut cur_para = String::new();
    let mut run_bold = false;
    let mut run_italic = false;

    let flush_run = |cur_run: &mut String, cur_para: &mut String, b: bool, it: bool| {
        if !cur_run.is_empty() {
            cur_para.push_str(&format_inline(cur_run, b, it));
            cur_run.clear();
        }
    };
    let flush_para = |cur_para: &mut String, blocks: &mut Vec<ImportedBlock>| {
        let t = cur_para.trim().to_string();
        cur_para.clear();
        if t.is_empty() {
            return;
        }
        if is_scene_break_line(&t) {
            blocks.push(ImportedBlock::SceneBreak);
        } else if looks_like_plain_heading(&strip_inline_markers(&t)) {
            blocks.push(ImportedBlock::Heading { level: 1, text: strip_inline_markers(&t) });
        } else {
            blocks.push(ImportedBlock::Paragraph { markdown: t, comments: Vec::new() });
        }
    };

    let mut i = 0;
    let n = bytes.len();
    while i < n {
        let b = bytes[i];
        match b {
            b'{' => {
                let top = *stack.last().unwrap();
                stack.push(top);
                i += 1;
            }
            b'}' => {
                flush_run(&mut cur_run, &mut cur_para, run_bold, run_italic);
                if stack.len() > 1 {
                    stack.pop();
                }
                let top = *stack.last().unwrap();
                run_bold = top.bold;
                run_italic = top.italic;
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= n {
                    break;
                }
                let next = bytes[i];
                if next == b'*' {
                    if let Some(top) = stack.last_mut() {
                        top.skip = true;
                    }
                    i += 1;
                } else if next == b'\'' && i + 2 < n {
                    let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                    i += 3;
                    if let Some(byte) = hex {
                        let top = *stack.last().unwrap();
                        if !top.skip {
                            let slice = [byte];
                            let (s, _, _) = encoding_rs::WINDOWS_1252.decode(&slice);
                            match top.capture {
                                1 => title.push_str(&s),
                                2 => author.push_str(&s),
                                _ => cur_run.push_str(&s),
                            }
                        }
                    }
                } else if matches!(next, b'\\' | b'{' | b'}') {
                    let top = *stack.last().unwrap();
                    if !top.skip && top.capture == 0 {
                        cur_run.push(next as char);
                    }
                    i += 1;
                } else if next == b'~' {
                    let top = *stack.last().unwrap();
                    if !top.skip && top.capture == 0 {
                        cur_run.push(' ');
                    }
                    i += 1;
                } else if next == b'\n' || next == b'\r' {
                    let top = *stack.last().unwrap();
                    if !top.skip && top.capture == 0 {
                        flush_run(&mut cur_run, &mut cur_para, run_bold, run_italic);
                        flush_para(&mut cur_para, &mut blocks);
                    }
                    i += 1;
                } else if next.is_ascii_alphabetic() {
                    let w_start = i;
                    while i < n && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = std::str::from_utf8(&bytes[w_start..i]).unwrap_or("");
                    let mut sign = 1i32;
                    if i < n && bytes[i] == b'-' {
                        sign = -1;
                        i += 1;
                    }
                    let p_start = i;
                    while i < n && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    let param: Option<i32> = if i > p_start {
                        std::str::from_utf8(&bytes[p_start..i]).ok().and_then(|s| s.parse::<i32>().ok()).map(|v| v * sign)
                    } else {
                        None
                    };
                    if i < n && bytes[i] == b' ' {
                        i += 1;
                    }
                    let top = stack.last_mut().unwrap();
                    match word {
                        "fonttbl" | "colortbl" | "stylesheet" | "pict" | "header" | "footer" | "headerl" | "headerr" | "footerl" | "footerr" | "listtable" | "listoverridetable" => {
                            top.skip = true;
                        }
                        "info" => top.skip = true,
                        "title" => {
                            top.skip = false;
                            top.capture = 1;
                        }
                        "author" => {
                            top.skip = false;
                            top.capture = 2;
                        }
                        "uc" => {
                            if let Some(v) = param {
                                top.uc = v.max(0) as usize;
                            }
                        }
                        "u" if !top.skip => {
                            if let Some(code) = param {
                                let u = if code < 0 { (code + 65536) as u32 } else { code as u32 };
                                if let Some(c) = char::from_u32(u) {
                                    match top.capture {
                                        1 => title.push(c),
                                        2 => author.push(c),
                                        _ => cur_run.push(c),
                                    }
                                }
                                // Skip replacement fallback characters.
                                let skip_n = top.uc;
                                for _ in 0..skip_n {
                                    if i < n && bytes[i] == b'\\' && i + 3 < n && bytes[i + 1] == b'\'' {
                                        i += 4;
                                    } else if i < n && !matches!(bytes[i], b'{' | b'}' | b'\\') {
                                        i += 1;
                                    }
                                }
                            }
                        }
                        "b" if !top.skip && top.capture == 0 => {
                            flush_run(&mut cur_run, &mut cur_para, run_bold, run_italic);
                            top.bold = param != Some(0);
                            run_bold = top.bold;
                        }
                        "i" if !top.skip && top.capture == 0 => {
                            flush_run(&mut cur_run, &mut cur_para, run_bold, run_italic);
                            top.italic = param != Some(0);
                            run_italic = top.italic;
                        }
                        "plain" if !top.skip && top.capture == 0 => {
                            flush_run(&mut cur_run, &mut cur_para, run_bold, run_italic);
                            top.bold = false;
                            top.italic = false;
                            run_bold = false;
                            run_italic = false;
                        }
                        "par" if !top.skip && top.capture == 0 => {
                            flush_run(&mut cur_run, &mut cur_para, run_bold, run_italic);
                            flush_para(&mut cur_para, &mut blocks);
                        }
                        "line" if !top.skip && top.capture == 0 => cur_run.push('\n'),
                        "tab" if !top.skip && top.capture == 0 => cur_run.push(' '),
                        "emdash" if !top.skip && top.capture == 0 => cur_run.push('—'),
                        "endash" if !top.skip && top.capture == 0 => cur_run.push('–'),
                        "lquote" if !top.skip && top.capture == 0 => cur_run.push('‘'),
                        "rquote" if !top.skip && top.capture == 0 => cur_run.push('’'),
                        "ldblquote" if !top.skip && top.capture == 0 => cur_run.push('“'),
                        "rdblquote" if !top.skip && top.capture == 0 => cur_run.push('”'),
                        _ => {}
                    }
                } else {
                    i += 1;
                }
            }
            b'\r' | b'\n' => i += 1,
            other => {
                let top = *stack.last().unwrap();
                if !top.skip {
                    let ch = other as char;
                    match top.capture {
                        1 => title.push(ch),
                        2 => author.push(ch),
                        _ => cur_run.push(ch),
                    }
                }
                i += 1;
            }
        }
    }
    flush_run(&mut cur_run, &mut cur_para, run_bold, run_italic);
    flush_para(&mut cur_para, &mut blocks);

    ImportedDoc { title: title.trim().to_string(), author: author.trim().to_string(), blocks, ..Default::default() }
}

// ============================================================================
// Markdown & Plain Text parsers
// ============================================================================

pub fn parse_markdown(input: &str) -> ImportedDoc {
    let mut blocks = Vec::new();
    let mut para = Vec::<String>::new();
    let flush = |para: &mut Vec<String>, blocks: &mut Vec<ImportedBlock>| {
        if para.is_empty() {
            return;
        }
        let text = para.join("\n").trim().to_string();
        para.clear();
        if !text.is_empty() {
            blocks.push(ImportedBlock::Paragraph { markdown: text, comments: Vec::new() });
        }
    };

    for raw in input.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut para, &mut blocks);
            continue;
        }
        if is_scene_break_line(trimmed) {
            flush(&mut para, &mut blocks);
            blocks.push(ImportedBlock::SceneBreak);
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            flush(&mut para, &mut blocks);
            let title = trimmed[hashes + 1..].trim().trim_end_matches('#').trim().to_string();
            if !title.is_empty() {
                blocks.push(ImportedBlock::Heading { level: (hashes as u8).min(3), text: title });
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            flush(&mut para, &mut blocks);
            blocks.push(ImportedBlock::Quote { markdown: rest.trim().to_string() });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            flush(&mut para, &mut blocks);
            blocks.push(ImportedBlock::ListItem { ordered: false, index: 1, markdown: rest.trim().to_string() });
            continue;
        }
        para.push(trimmed.to_string());
    }
    flush(&mut para, &mut blocks);
    ImportedDoc { blocks, ..Default::default() }
}

pub fn parse_plain_text(input: &str) -> ImportedDoc {
    let mut blocks = Vec::new();
    let mut para = Vec::<String>::new();
    let flush = |para: &mut Vec<String>, blocks: &mut Vec<ImportedBlock>| {
        if para.is_empty() {
            return;
        }
        let text = para.join(" ").trim().to_string();
        para.clear();
        if !text.is_empty() {
            blocks.push(ImportedBlock::Paragraph { markdown: text, comments: Vec::new() });
        }
    };

    for raw in input.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            flush(&mut para, &mut blocks);
            continue;
        }
        if is_scene_break_line(trimmed) {
            flush(&mut para, &mut blocks);
            blocks.push(ImportedBlock::SceneBreak);
            continue;
        }
        if para.is_empty() && looks_like_plain_heading(trimmed) {
            blocks.push(ImportedBlock::Heading { level: 1, text: trimmed.to_string() });
            continue;
        }
        para.push(trimmed.to_string());
    }
    flush(&mut para, &mut blocks);
    ImportedDoc { blocks, ..Default::default() }
}

fn looks_like_plain_heading(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || t.len() > 80 || t.ends_with('.') || t.ends_with(',') || t.ends_with(';') {
        return false;
    }
    let low = t.to_lowercase();
    for prefix in [
        "chapter ", "capítulo ", "capitulo ", "chapitre ", "kapitel ", "capitolo ", "глава ",
        "part ", "parte ", "partie ", "teil ", "часть ",
        "prologue", "prólogo", "prologo", "epilogue", "epílogo", "epilogo", "preface", "prefácio", "prefacio",
    ] {
        if low.starts_with(prefix) || low == prefix.trim() {
            return true;
        }
    }
    false
}

// ============================================================================
// Chapter splitting & project/document writing
// ============================================================================

pub fn plan_chapters(doc: &ImportedDoc, split: SplitMode, fallback_title: &str) -> Vec<PlannedChapter> {
    struct Acc {
        part: Option<String>,
        title: String,
        blocks: Vec<ImportedBlock>,
    }

    let mut groups: Vec<Acc> = Vec::new();
    let mut current_part: Option<String> = None;

    for block in &doc.blocks {
        match block {
            ImportedBlock::SectionBreak => {
                if split != SplitMode::None && groups.last().is_some_and(|g| !g.blocks.is_empty()) {
                    groups.push(Acc { part: current_part.clone(), title: String::new(), blocks: Vec::new() });
                }
            }
            ImportedBlock::Heading { level, text } => {
                let starts_part = split == SplitMode::PartsAndChapters && *level == 1;
                let starts_chapter = match split {
                    SplitMode::Heading1 => *level == 1,
                    SplitMode::Heading2 => *level <= 2,
                    SplitMode::PartsAndChapters => *level == 2,
                    SplitMode::None => false,
                };
                if starts_part {
                    current_part = Some(text.clone());
                    continue;
                }
                if starts_chapter {
                    if groups.last().is_some_and(|g| g.blocks.is_empty() && g.title.is_empty()) {
                        let g = groups.last_mut().unwrap();
                        g.part = current_part.clone();
                        g.title = text.clone();
                        g.blocks.push(block.clone());
                    } else {
                        groups.push(Acc { part: current_part.clone(), title: text.clone(), blocks: vec![block.clone()] });
                    }
                    continue;
                }
                if groups.is_empty() {
                    groups.push(Acc { part: current_part.clone(), title: String::new(), blocks: Vec::new() });
                }
                groups.last_mut().unwrap().blocks.push(block.clone());
            }
            _ => {
                if groups.is_empty() {
                    groups.push(Acc { part: current_part.clone(), title: String::new(), blocks: Vec::new() });
                }
                groups.last_mut().unwrap().blocks.push(block.clone());
            }
        }
    }

    groups.retain(|g| !g.blocks.is_empty());
    if groups.is_empty() {
        groups.push(Acc { part: None, title: fallback_title.to_string(), blocks: doc.blocks.clone() });
    }

    let width = if groups.len() >= 100 { 3 } else { 2 };
    let mut part_index = 0usize;
    let mut last_part: Option<String> = None;
    let mut ch_in_part = 0usize;

    groups
        .into_iter()
        .enumerate()
        .map(|(i, g)| {
            if g.part != last_part {
                if g.part.is_some() {
                    part_index += 1;
                }
                last_part = g.part.clone();
                ch_in_part = 0;
            }
            ch_in_part += 1;
            let title = if !g.title.trim().is_empty() {
                g.title.clone()
            } else if i == 0 && !fallback_title.trim().is_empty() {
                fallback_title.trim().to_string()
            } else {
                tr!("Chapter {n}", n = i + 1)
            };
            let (markdown, comments) = render_blocks_to_markdown(&g.blocks);
            let words = english::word_count(&markdown);
            let preview = preview_snippet(&g.blocks);
            let num = if g.part.is_some() { ch_in_part } else { i + 1 };
            let slug = project::slug(&title);
            let filename = match &g.part {
                Some(part) => format!("{part_index:02}-{}/{num:0width$}-{slug}.md", project::slug(part)),
                None => format!("{num:0width$}-{slug}.md"),
            };
            PlannedChapter { part: g.part, title, filename, markdown, comments, words, preview }
        })
        .collect()
}

fn render_blocks_to_markdown(blocks: &[ImportedBlock]) -> (String, Vec<ImportedComment>) {
    let mut md = String::new();
    let mut char_pos = 0usize;
    let mut comments = Vec::new();
    let mut prev_list = false;

    for block in blocks {
        let is_list = matches!(block, ImportedBlock::ListItem { .. });
        if !md.is_empty() {
            let sep = if is_list && prev_list { "\n" } else { "\n\n" };
            md.push_str(sep);
            char_pos += sep.chars().count();
        }
        match block {
            ImportedBlock::Heading { level, text } => {
                let hashes = "#".repeat((*level).clamp(1, 3) as usize);
                let line = format!("{hashes} {text}");
                char_pos += line.chars().count();
                md.push_str(&line);
            }
            ImportedBlock::Paragraph { markdown, comments: p_comments } => {
                let base = char_pos;
                for c in p_comments {
                    comments.push(ImportedComment {
                        range: (base + c.range.start)..(base + c.range.end),
                        text: c.text.clone(),
                        author: c.author.clone(),
                        date: c.date.clone(),
                    });
                }
                char_pos += markdown.chars().count();
                md.push_str(markdown);
            }
            ImportedBlock::Quote { markdown } => {
                let quoted: Vec<String> = markdown.lines().map(|l| format!("> {l}")).collect();
                let line = quoted.join("\n");
                char_pos += line.chars().count();
                md.push_str(&line);
            }
            ImportedBlock::ListItem { ordered, index, markdown } => {
                let line = if *ordered { format!("{index}. {markdown}") } else { format!("- {markdown}") };
                char_pos += line.chars().count();
                md.push_str(&line);
            }
            ImportedBlock::SceneBreak => {
                md.push_str("* * *");
                char_pos += 5;
            }
            ImportedBlock::SectionBreak => {}
        }
        prev_list = is_list;
    }
    if !md.ends_with('\n') {
        md.push('\n');
    }
    (md, comments)
}

fn preview_snippet(blocks: &[ImportedBlock]) -> String {
    for b in blocks {
        let text = match b {
            ImportedBlock::Paragraph { markdown, .. } | ImportedBlock::Quote { markdown } => markdown,
            _ => continue,
        };
        let plain = strip_inline_markers(text);
        let one_line: String = plain.split_whitespace().collect::<Vec<_>>().join(" ");
        if !one_line.is_empty() {
            let mut out: String = one_line.chars().take(120).collect();
            if one_line.chars().count() > 120 {
                out.push('…');
            }
            return out;
        }
    }
    String::new()
}

fn serialize_chapter(markdown: &str, comments: &[ImportedComment], include_comments: bool) -> String {
    if !include_comments || comments.is_empty() {
        return markdown.to_string();
    }
    let mut doc = doc_model::Document::from_text(markdown);
    let len = doc.len();
    for c in comments {
        if c.range.start < c.range.end && c.range.end <= len {
            let _ = doc.add_comment_by(c.range.clone(), &c.text, c.date.clone(), c.author.clone());
        }
    }
    doc_format::serialize(&doc, false, &doc_format::Preserved::default())
}

pub struct WriteOptions<'a> {
    pub destination: &'a Path,
    pub title: &'a str,
    pub author: &'a str,
    pub kind: ImportKind,
    pub split: SplitMode,
    pub include_comments: bool,
}

/// Writes the imported document as either a full Dostoevsky Book project or a single `.md` file,
/// returning the path to open in the app (project folder or `.md` file) and chapter count.
pub fn write_import(doc: &ImportedDoc, opts: &WriteOptions<'_>) -> Result<(PathBuf, usize), String> {
    let clean_title = if opts.title.trim().is_empty() { tr!("Untitled").to_string() } else { opts.title.trim().to_string() };
    let clean_author = opts.author.trim().to_string();

    match opts.kind {
        ImportKind::SingleDocument => {
            fs::create_dir_all(opts.destination).map_err(|e| e.to_string())?;
            let chapters = plan_chapters(doc, SplitMode::None, &clean_title);
            let ch = &chapters[0];
            let content = serialize_chapter(&ch.markdown, &ch.comments, opts.include_comments);
            let path = unique_path(opts.destination, &project::slug(&clean_title), Some("md"));
            crate::files::write_atomic(&path, content.as_bytes()).map_err(|e| e.to_string())?;
            Ok((path, 1))
        }
        ImportKind::BookProject => {
            fs::create_dir_all(opts.destination).map_err(|e| e.to_string())?;
            let folder_name: String = clean_title.chars().filter(|c| !matches!(c, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|') && !c.is_control()).collect();
            let folder_name = folder_name.trim().trim_start_matches('.').to_string();
            let folder_name = if folder_name.is_empty() { project::slug(&clean_title) } else { folder_name };
            let root = unique_path(opts.destination, &folder_name, None);
            fs::create_dir_all(&root).map_err(|e| e.to_string())?;
            fs::create_dir_all(root.join("notes")).map_err(|e| e.to_string())?;

            let chapters = plan_chapters(doc, opts.split, &clean_title);
            for ch in &chapters {
                let target = root.join(&ch.filename);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let content = serialize_chapter(&ch.markdown, &ch.comments, opts.include_comments);
                crate::files::write_atomic(&target, content.as_bytes()).map_err(|e| e.to_string())?;
            }

            let settings = Settings {
                kind: Kind::Book,
                notes: Some("notes".into()),
                title: Some(clean_title.clone()),
                author: (!clean_author.is_empty()).then_some(clean_author.clone()),
                date: None,
                look: LookLines::default(),
            };
            project::write_settings(&root, &settings).map_err(|e| e.to_string())?;

            let pages = PageSetup {
                title: clean_title,
                author: clean_author,
                title_page: true,
                toc_page: chapters.len() > 1,
                whole_book: true,
                ..PageSetup::default()
            };
            let _ = pages.save(&project::pages_path(&root));

            Ok((root, chapters.len()))
        }
    }
}

fn unique_path(dir: &Path, base: &str, ext: Option<&str>) -> PathBuf {
    let make = |suffix: Option<usize>| {
        let stem = match suffix {
            Some(n) => format!("{base} {n}"),
            None => base.to_string(),
        };
        match ext {
            Some(e) => dir.join(format!("{stem}.{e}")),
            None => dir.join(stem),
        }
    };
    let first = make(None);
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let cand = make(Some(n));
        if !cand.exists() {
            return cand;
        }
    }
    make(Some(1000))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use export::{Book, Chapter, Note, Options, Paper, Style, Text};

    use super::{
        clean_pdf_text, load_path, parse_docx, parse_epub, parse_html, parse_markdown, parse_odt, parse_plain_text, parse_rtf, plan_chapters, write_import, ImportKind, SplitMode, WriteOptions,
    };

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("dostoevsky-import-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn docx_round_trip_preserves_headings_formatting_and_comments() {
        let md1 = "# The Garret\n\nOn an *exceptionally* hot evening in **July**.\n";
        let start = md1.find("hot").unwrap();
        let book = Book {
            title: "Crime and Punishment".into(),
            author: "Fyodor Dostoevsky".into(),
            language: Some("en".into()),
            chapters: vec![
                Chapter {
                    part: None,
                    file_title: "One".into(),
                    markdown: md1.into(),
                    notes: vec![Note { range: start..start + 3, others: Vec::new(), comment: Some(("Make this warmer".into(), Some("Editor".into()))) }],
                },
                Chapter { part: None, file_title: "Two".into(), markdown: "# The Tavern\n\nMarmeladov spoke at length.\n".into(), notes: Vec::new() },
            ],
        };
        let mut opts = Options::new(Style::Book, Text::book(Paper::A5), Paper::A5);
        opts.my_comments = true;
        opts.title_page = false;
        let bytes = export::docx::write(&book, &opts);

        let doc = parse_docx(&bytes).unwrap();
        assert_eq!(doc.title, "Crime and Punishment");
        assert_eq!(doc.author, "Fyodor Dostoevsky");
        assert_eq!(doc.comment_count(), 1);

        let chapters = plan_chapters(&doc, SplitMode::Heading1, &doc.title);
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title, "The Garret");
        assert!(chapters[0].markdown.contains("*exceptionally*"));
        assert!(chapters[0].markdown.contains("**July**"));
        assert_eq!(chapters[0].comments.len(), 1);
        assert_eq!(chapters[0].comments[0].text, "Make this warmer");
        assert_eq!(chapters[1].title, "The Tavern");

        // Write as a Dostoevsky Book project and verify files + serialized comments!
        let dir = tmp("docx-book");
        let (root, count) = write_import(
            &doc,
            &WriteOptions { destination: &dir, title: &doc.title, author: &doc.author, kind: ImportKind::BookProject, split: SplitMode::Heading1, include_comments: true },
        )
        .unwrap();
        assert_eq!(count, 2);
        assert!(root.join(".dostoevsky").is_file());
        assert!(root.join("pages.json").is_file());
        let ch1 = std::fs::read_to_string(root.join("01-The-Garret.md")).unwrap();
        let loaded = crate::format::load(&ch1);
        assert_eq!(loaded.doc.clean_comments().len(), 1);
        assert_eq!(loaded.doc.clean_comments()[0].1.text, "Make this warmer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn odt_imports_headings_styles_and_annotations() {
        let mut z = export::zip::Zip::new();
        z.stored("mimetype", b"application/vnd.oasis.opendocument.text");
        z.deflated(
            "meta.xml",
            br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <office:meta><dc:title>A Ponte</dc:title><dc:creator>Clara</dc:creator></office:meta>
</office:document-meta>"#,
        );
        z.deflated(
            "content.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <office:automatic-styles>
    <style:style style:name="T1" style:family="text"><style:text-properties fo:font-style="italic"/></style:style>
    <style:style style:name="T2" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
  </office:automatic-styles>
  <office:body><office:text>
    <text:h text:outline-level="1">Prefácio</text:h>
    <text:p>Era uma <text:span text:style-name="T1">manhã</text:span> de <text:span text:style-name="T2">chuva</text:span><office:annotation><dc:creator>Ana</dc:creator><text:p>Checar ritmo</text:p></office:annotation>.</text:p>
    <text:h text:outline-level="1">Capítulo Um</text:h>
    <text:p>A ponte de vidro brilhava.</text:p>
  </office:text></office:body>
</office:document-content>"#
                .as_bytes(),
        );
        let doc = parse_odt(&z.finish()).unwrap();
        assert_eq!(doc.title, "A Ponte");
        assert_eq!(doc.author, "Clara");
        assert_eq!(doc.comment_count(), 1);
        let chapters = plan_chapters(&doc, SplitMode::Heading1, &doc.title);
        assert_eq!(chapters.len(), 2);
        assert!(chapters[0].markdown.contains("*manhã*"));
        assert!(chapters[0].markdown.contains("**chuva**"));
        assert_eq!(chapters[0].comments[0].text, "Checar ritmo");
    }

    #[test]
    fn epub_round_trip_splits_spine_chapters() {
        let book = Book {
            title: "Glass Bridge".into(),
            author: "M. Viana".into(),
            language: Some("en".into()),
            chapters: vec![
                Chapter { part: None, file_title: "One".into(), markdown: "# First\n\nAlpha paragraph.\n".into(), notes: Vec::new() },
                Chapter { part: None, file_title: "Two".into(), markdown: "# Second\n\nBeta paragraph.\n".into(), notes: Vec::new() },
            ],
        };
        let opts = Options::new(Style::Book, Text::book(Paper::A5), Paper::A5);
        let bytes = export::epub::write(&book, &opts);
        let doc = parse_epub(&bytes).unwrap();
        assert_eq!(doc.title, "Glass Bridge");
        assert_eq!(doc.author, "M. Viana");
        let chapters = plan_chapters(&doc, SplitMode::Heading1, &doc.title);
        assert!(chapters.len() >= 2);
        assert!(chapters.iter().any(|c| c.markdown.contains("Alpha paragraph.")));
        assert!(chapters.iter().any(|c| c.markdown.contains("Beta paragraph.")));
    }

    #[test]
    fn html_rtf_markdown_and_pdf_cleanup_work() {
        let html = parse_html("<html><head><title>Web Book</title><meta name=\"author\" content=\"Jane\"></head><body><h1>One</h1><p>Hello <b>bold</b> &amp; <em>italic</em>.</p><h1>Two</h1><blockquote>A quote.</blockquote></body></html>");
        assert_eq!(html.title, "Web Book");
        assert_eq!(html.author, "Jane");
        let h_ch = plan_chapters(&html, SplitMode::Heading1, &html.title);
        assert_eq!(h_ch.len(), 2);
        assert!(h_ch[0].markdown.contains("Hello **bold** & *italic*."));
        assert!(h_ch[1].markdown.contains("> A quote."));

        let rtf = parse_rtf(br#"{\rtf1\ansi{\info{\title Notes}{\author Leo}}Chapter 1\par Hello {\b brave} {\i caf\u233?}.\par}"#);
        assert_eq!(rtf.title, "Notes");
        assert_eq!(rtf.author, "Leo");
        let r_ch = plan_chapters(&rtf, SplitMode::Heading1, &rtf.title);
        assert_eq!(r_ch[0].title, "Chapter 1");
        assert!(r_ch[0].markdown.contains("**brave**"));
        assert!(r_ch[0].markdown.contains("*café*"));

        let md = parse_markdown("# Part One\n\n## First\n\nText one.\n\n## Second\n\nText two.\n");
        let parts = plan_chapters(&md, SplitMode::PartsAndChapters, "Book");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].part.as_deref(), Some("Part One"));
        assert!(parts[0].filename.starts_with("01-Part-One/"));

        let cleaned = clean_pdf_text("Chapter 1\n\nA hyphen-\nated word.\n\n12\n\x0cNext page line.");
        let plain = parse_plain_text(&cleaned);
        let p_ch = plan_chapters(&plain, SplitMode::Heading1, "PDF");
        assert!(p_ch[0].markdown.contains("hyphenated word."));
        assert!(!p_ch[0].markdown.contains("\n12\n"));
    }

    #[test]
    fn load_path_rejects_unknown_extension() {
        let dir = tmp("bad-ext");
        let p = dir.join("file.xyz");
        std::fs::write(&p, "hello").unwrap();
        assert!(load_path(&p).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_real_pdf_natively_without_external_tools() {
        let mut book = export::Book::page(
            "A Primeira Alvorada",
            "Autor",
            "# Capítulo 1\n\nEste projeto de demonstração reúne os principais recursos do editor.\n\nSegundo parágrafo com acentuação.\n".into(),
        );
        book.chapters.push(export::Chapter {
            markdown: "# Capítulo 2\n\nNa margem leste a bruma subia devagar.\n".into(),
            ..Default::default()
        });
        let mut opts = export::Options::new(export::Style::Book, export::Text::book(export::Paper::A5), export::Paper::A5);
        opts.chapter_opening = export::ChapterOpening::Off;
        let rendered = ::pdf::render(&book, &opts, &::pdf::Fonts::new(&crate::theme::FONT_FILES), &|_| Vec::new());

        let doc = super::parse_pdf(&rendered.bytes).expect("native PDF extraction");
        assert!(doc.warning.is_some());
        let chapters = plan_chapters(&doc, SplitMode::Heading1, "PDF");
        let all: String = chapters.iter().map(|c| c.markdown.as_str()).collect::<Vec<_>>().join("\n");
        assert!(all.contains("Capítulo 1"), "{all}");
        assert!(all.contains("demonstração"), "{all}");
        assert!(all.contains("margem leste"), "{all}");

        // Invalid PDF bytes fail cleanly without panicking.
        assert!(super::parse_pdf(b"not a pdf file at all").is_err());
    }
}
