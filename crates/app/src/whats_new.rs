//! What's new (dsky-a8n.25): after an update, the first window shows a short note once, in a
//! card at the page's lower right: a few lines compiled in, in the UI language, offline, in
//! every build. Not on a first launch (that's the welcome page) and not for a version with
//! nothing to say. Help → What's New in 1.2 shows it again. `Prefs::last_seen_version`
//! remembers the newest version the writer has run.
//!
//! A release's lines are written with the release (docs/RELEASE.md): a note per version that
//! has something to say, three to five lines, each through `tr!` and in every catalog.

use gpui_kit::App;
use l10n::tr;

use crate::prefs::Prefs;
use crate::updates::newer;

/// Which systems a line is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Only {
    All,
    #[allow(dead_code)]
    Mac,
    #[allow(dead_code)]
    Windows,
}

impl Only {
    fn here(self) -> bool {
        match self {
            Only::All => true,
            Only::Mac => cfg!(target_os = "macos"),
            Only::Windows => cfg!(target_os = "windows"),
        }
    }
}

pub struct Note {
    pub version: &'static str,
    lines: fn() -> Vec<(Only, String)>,
}

impl std::fmt::Debug for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.version)
    }
}

impl Note {
    /// This system's lines, in the UI language.
    pub fn lines(&self) -> Vec<String> {
        (self.lines)().into_iter().filter(|(only, _)| only.here()).map(|(_, l)| l).collect()
    }

    /// "1.2" for 1.2.0, "1.2.1" for a patch's own note.
    pub fn short_version(&self) -> &'static str {
        self.version.strip_suffix(".0").unwrap_or(self.version)
    }

    pub fn title(&self) -> String {
        tr!("What's new in {version}", version = self.short_version())
    }

    pub fn menu_label(&self) -> String {
        tr!("What's New in {version}", version = self.short_version())
    }
}

/// Oldest first.
pub static NOTES: &[Note] = &[Note { version: "1.2.0", lines: lines_1_2 }];

fn lines_1_2() -> Vec<(Only, String)> {
    vec![
        (Only::Mac, tr!("On German, French and other keyboards, shortcuts sit where macOS's own menus put them.").to_string()),
        (Only::All, tr!("Right-click a recent file or folder to remove it from the list. It stays where it is on disk.").to_string()),
        (Only::All, tr!("After an update, a note like this one says what's new. The Help menu shows it again.").to_string()),
    ]
}

pub const OURS: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
thread_local! {
    static PRETEND: std::cell::RefCell<Option<&'static str>> = const { std::cell::RefCell::new(None) };
}

/// Tests pretend to be another version.
#[cfg(test)]
pub fn pretend_version(v: Option<&'static str>) {
    PRETEND.with(|p| *p.borrow_mut() = v);
}

/// A scripted run may pretend too (`DOSTOEVSKY_VERSION`), to show a note before its release.
pub fn ours() -> &'static str {
    #[cfg(test)]
    if let Some(v) = PRETEND.with(|p| *p.borrow()) {
        return v;
    }
    #[cfg(feature = "shots")]
    {
        static SCRIPTED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        if let Some(v) = SCRIPTED.get_or_init(|| std::env::var("DOSTOEVSKY_VERSION").ok()) {
            return v;
        }
    }
    OURS
}

fn minor(v: &str) -> Vec<&str> {
    v.split('.').take(2).collect()
}

/// Help's note: the running minor version's newest, so 1.2.1 with nothing to say still shows 1.2's.
pub fn current_in<'a>(notes: &'a [Note], ours: &str) -> Option<&'a Note> {
    notes.iter().rev().find(|n| minor(n.version) == minor(ours) && !newer(n.version, ours) && !n.lines().is_empty())
}

pub fn current() -> Option<&'static Note> {
    current_in(NOTES, ours())
}

/// The note to show at launch: the newest one past the last version the writer ran, up to this
/// one. 1.1 kept no `last_seen_version`, so none on a launch that isn't the first means 1.1 or
/// older. A first launch has the welcome page instead.
pub fn due_in<'a>(notes: &'a [Note], last_seen: Option<&str>, ours: &str, first_launch: bool) -> Option<&'a Note> {
    if first_launch {
        return None;
    }
    let seen = last_seen.unwrap_or("0");
    notes.iter().rev().find(|n| newer(n.version, seen) && !newer(n.version, ours) && !n.lines().is_empty())
}

/// Shown at this launch: the after-update line ("Updated to 1.2.0") stays away.
pub struct ShownAtLaunch;

impl gpui_kit::Global for ShownAtLaunch {}

#[cfg_attr(not(feature = "updates"), allow(dead_code))]
pub fn shown_at_launch(cx: &App) -> bool {
    cx.has_global::<ShownAtLaunch>()
}

/// A launch with no settings and no recent files is the first.
pub fn first_launch() -> bool {
    !Prefs::path().is_some_and(|p| p.exists()) && crate::files::recent().is_empty()
}

/// At launch, once the windows are open: the note if one is due, in the front window, and this
/// version remembered (never an older one, so going back and forth shows nothing twice).
pub fn launched(first_launch: bool, cx: &mut App) {
    let seen = Prefs::get(cx).last_seen_version.clone();
    let note = due_in(NOTES, seen.as_deref(), ours(), first_launch);
    if seen.as_deref().is_none_or(|s| newer(ours(), s)) {
        crate::sheets::set_prefs(cx, |p| p.last_seen_version = Some(ours().to_string()));
    }
    if let Some(note) = note {
        cx.set_global(ShownAtLaunch);
        show(note, cx);
    }
}

/// In the front window, or the first; with none open, a new blank one.
pub fn show(note: &'static Note, cx: &mut App) {
    let windows = crate::workspaces(cx);
    let front = cx.active_window();
    let target = windows.iter().find(|(h, _)| Some(*h) == front).or(windows.first()).cloned();
    let target = match target {
        Some(t) => Some(t),
        None => crate::open_model(crate::model::DocModel::new(doc_model::Document::new()), cx)
            .and_then(|h| crate::workspaces(cx).into_iter().find(|(w, _)| *w == h)),
    };
    if let Some((_, ws)) = target {
        ws.update(cx, |ws, cx| {
            ws.whats_new = Some(note);
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{current_in, due_in, Note, Only, NOTES};

    fn two() -> Vec<(Only, String)> {
        vec![(Only::All, "One.".into()), (Only::All, "Two.".into())]
    }

    fn mac_only() -> Vec<(Only, String)> {
        vec![(Only::Mac, "Mac.".into())]
    }

    static SOME: &[Note] = &[Note { version: "1.2.0", lines: two }, Note { version: "1.3.0", lines: two }, Note { version: "1.4.1", lines: two }];

    fn due(seen: Option<&str>, ours: &str) -> Option<&'static str> {
        due_in(SOME, seen, ours, false).map(|n| n.version)
    }

    #[test]
    fn once_after_an_update_to_a_version_with_a_note() {
        assert_eq!(due(Some("1.1.0"), "1.2.0"), Some("1.2.0"));
        assert_eq!(due(Some("1.2.0"), "1.2.0"), None, "seen");
        assert_eq!(due(Some("1.2.0"), "1.2.1"), None, "a patch with nothing to say");
        assert_eq!(due(Some("1.1.0"), "1.2.1"), Some("1.2.0"), "1.2's note, never seen");
        assert_eq!(due(Some("1.1.0"), "1.4.0"), Some("1.3.0"), "skipped versions: the newest note only");
        assert_eq!(due(Some("1.1.0"), "1.4.1"), Some("1.4.1"));
        assert_eq!(due(Some("1.5.0"), "1.2.0"), None, "an older version run again");
        assert_eq!(due(Some("1.1.0"), "1.1.5"), None);
    }

    #[test]
    fn from_1_1_with_nothing_remembered_but_not_on_a_first_launch() {
        assert_eq!(due(None, "1.2.0"), Some("1.2.0"));
        assert_eq!(due_in(SOME, None, "1.2.0", true).map(|n| n.version), None);
    }

    #[test]
    fn help_shows_the_running_minor_versions_note() {
        let current = |ours| current_in(SOME, ours).map(|n| n.version);
        assert_eq!(current("1.2.0"), Some("1.2.0"));
        assert_eq!(current("1.2.3"), Some("1.2.0"));
        assert_eq!(current("1.1.0"), None);
        assert_eq!(current("1.4.0"), None, "1.4.1's note isn't out yet");
        assert_eq!(current("1.5.0"), None, "not 1.4's note in 1.5");
    }

    #[test]
    fn a_note_with_no_lines_here_is_no_note() {
        static MAC: &[Note] = &[Note { version: "1.2.0", lines: mac_only }];
        assert_eq!(due_in(MAC, Some("1.1.0"), "1.2.0", false).is_some(), cfg!(target_os = "macos"));
        assert_eq!(current_in(MAC, "1.2.0").is_some(), cfg!(target_os = "macos"));
    }

    #[test]
    fn titles_name_the_minor_version() {
        assert_eq!(SOME[0].title(), "What's new in 1.2");
        assert_eq!(SOME[2].menu_label(), "What's New in 1.4.1");
    }

    /// Two to five lines, short enough for the card, in order of version.
    #[test]
    fn the_notes_themselves() {
        for w in NOTES.windows(2) {
            assert!(super::newer(w[1].version, w[0].version), "{:?} after {:?}", w[1], w[0]);
        }
        for n in NOTES {
            let all = (n.lines)();
            assert!((2..=5).contains(&all.len()), "{n:?}: {} lines", all.len());
            for (_, l) in all {
                assert!(l.chars().count() <= 110, "{n:?}: too long for the card: {l}");
                assert!(l.ends_with('.'), "{n:?}: a sentence: {l}");
            }
        }
    }
}
