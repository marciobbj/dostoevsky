//! The App Store build reaches only what the writer gave it (bookmarks.rs). Recent items that
//! came over from the .dmg build have no bookmark: picking one asks once with an open panel
//! pointed at it, and the first launch shows the last one waiting (dsky-ow16.1).

use std::path::{Path, PathBuf};

use gpui_kit::*;
use l10n::tr;

use crate::theme::{self, c};

/// Under the sandbox, an item the app hasn't been given. The sandbox still answers what it is
/// (a file, a folder, its size); only reading it, or a folder's list, is refused.
pub fn out_of_reach(p: &Path) -> bool {
    if !crate::bookmarks::sandboxed() {
        return false;
    }
    let read = if p.is_dir() { std::fs::read_dir(p).map(drop) } else { std::fs::File::open(p).map(drop) };
    read.is_err_and(|e| denied(&e))
}

pub fn denied(e: &std::io::Error) -> bool {
    crate::bookmarks::sandboxed() && e.kind() == std::io::ErrorKind::PermissionDenied
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

fn same(a: &Path, b: &Path) -> bool {
    a == b || a.canonicalize().ok().is_some_and(|a| b.canonicalize().ok() == Some(a))
}

/// Every time the writer picks it: a cancel leaves it in the list, and the next pick asks again.
pub fn ask(item: PathBuf, cx: &mut App) {
    let message = tr!("Allow Dostoevsky to open “{name}”. It asks only once.", name = name(&item));
    let rx = crate::platform::ask_for_item(&item, &message, tr!("Allow"), cx);
    cx.spawn(async move |cx| {
        if let Ok(Some(chosen)) = rx.recv().await {
            cx.update(|cx| granted(item, chosen, cx));
        }
    })
    .detach();
}

/// The item, or a folder that holds it, kept as a place so all it holds opens from now on;
/// anything else chosen opens instead, and the item waits in the list.
fn granted(item: PathBuf, chosen: PathBuf, cx: &mut App) {
    // The panel may spell it another way (/tmp for /private/tmp); the item is spelled as opened.
    let chosen = chosen.canonicalize().unwrap_or(chosen);
    if !same(&chosen, &item) {
        if !item.starts_with(&chosen) {
            return crate::open_path(chosen, cx);
        }
        crate::bookmarks::remember_place(&chosen);
    }
    if item.exists() {
        crate::open_path(item, cx);
    } else {
        crate::panel_foot::forget_recent(&item, cx);
        crate::refresh_menus(cx);
    }
}

/// The last document or project at launch, until the writer allows it: its name, one line and
/// Allow…, with nothing to type into.
pub struct Waiting {
    pub path: PathBuf,
    focus: FocusHandle,
}

impl Waiting {
    pub fn name(&self) -> String {
        name(&self.path)
    }
}

pub fn open_waiting(item: PathBuf, cx: &mut App) {
    let Some(handle) = crate::open_model(crate::model::DocModel::new(doc_model::Document::new()), cx) else { return };
    if let Some((_, ws)) = crate::workspaces(cx).into_iter().find(|(w, _)| *w == handle) {
        let _ = handle.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.wait_for(item, window, cx)));
    }
}

impl crate::workspace::Workspace {
    /// The page gives way to the waiting line and keeps no focus, so nothing can be typed.
    pub(crate) fn wait_for(&mut self, item: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.waiting = Some(Waiting { path: item, focus });
        self.update_title(window, cx);
        cx.notify();
    }
}

pub fn render(w: &Waiting) -> AnyElement {
    let (path, key_path) = (w.path.clone(), w.path.clone());
    div()
        .id("waiting")
        .track_focus(&w.focus)
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(24.))
        .on_key_down(move |e: &KeyDownEvent, _, cx| {
            if e.keystroke.key == "enter" {
                ask(key_path.clone(), cx);
            }
        })
        .child(div().font_family(theme::hand()).text_size(theme::hand_px(30.)).text_color(c(theme::text())).child(w.name()))
        .child(div().mt(px(4.)).text_size(px(13.)).text_color(c(theme::muted())).child(tr!("Dostoevsky needs your permission to open it here.")))
        .child(
            crate::sheets::button("waiting-allow", tr!("Allow…"), true)
                .mt(px(16.))
                .text_size(px(12.5))
                .role(Role::Button)
                .on_click(move |_, _, cx| ask(path.clone(), cx))
                .test_support(),
        )
        .into_any_element()
}
