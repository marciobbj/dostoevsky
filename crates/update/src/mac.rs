//! The Mac: the release's notarized .dmg is mounted, its app copied beside the installed one
//! (a hidden `.Dostoevsky-X.Y.Z.app` in the same folder, so the swap stays on one volume) and
//! checked; after the app quits, the helper swaps the two folders in one step (`renamex_np`
//! with `RENAME_SWAP`) and moves the old one out.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::trust::{Trust, MAC_ID};
use crate::{err, Place, Result};

/// `…/Dostoevsky.app/Contents/MacOS/dostoevsky` → `…/Dostoevsky.app`.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension().is_some_and(|e| e == "app") && exe.parent()?.ends_with("Contents/MacOS")).then(|| app.to_path_buf())
}

fn writable(p: &Path) -> bool {
    let Ok(c) = CString::new(p.as_os_str().as_bytes()) else { return false };
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

pub fn place(exe: &Path) -> Place {
    let Some(app) = bundle_of(exe) else { return Place::Download };
    let s = app.to_string_lossy();
    // Gatekeeper runs an app opened where it was downloaded from a random read-only path.
    if s.contains("/AppTranslocation/") || s.starts_with("/Volumes/") {
        return Place::MoveToApplications(app);
    }
    let parent_ok = app.parent().is_some_and(writable);
    if parent_ok && writable(&app) && writable(&app.join("Contents")) {
        Place::InPlace(app)
    } else {
        Place::Download
    }
}

/// Where a staged copy of version `tag` waits beside `app`.
pub fn staged_path(app: &Path, tag: &str) -> PathBuf {
    let parent = app.parent().unwrap_or(Path::new("/Applications"));
    parent.join(format!(".Dostoevsky-{tag}.app"))
}

pub fn bundle_version(app: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn os_version() -> Option<String> {
    let out = Command::new("/usr/bin/sw_vers").arg("-productVersion").output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn run(cmd: &mut Command) -> Result<String> {
    let out = cmd.stdin(Stdio::null()).output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        err(format!("{:?}: {}", cmd.get_program(), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Mounted until dropped.
struct Mount(PathBuf);

impl Drop for Mount {
    fn drop(&mut self) {
        for force in [false, false, true] {
            let mut c = Command::new("/usr/bin/hdiutil");
            c.args(["detach", "-quiet"]);
            if force {
                c.arg("-force");
            }
            if c.arg(&self.0).status().is_ok_and(|s| s.success()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

/// Copies the app out of `dmg` to [`staged_path`] beside `app` and checks it ([`check_app`]).
pub fn stage_dmg(dmg: &Path, app: &Path, version: &str, trust: &Trust) -> Result<PathBuf> {
    let mnt = dmg.with_extension("mnt");
    let _ = std::fs::remove_dir(&mnt);
    std::fs::create_dir_all(&mnt)?;
    run(Command::new("/usr/bin/hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-quiet", "-mountpoint"]).arg(&mnt).arg(dmg))?;
    let mount = Mount(mnt);
    let src = std::fs::read_dir(&mount.0)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|e| e == "app") && !p.is_symlink())
        .ok_or_else(|| crate::Error("no app in the disk image".into()))?;
    let staged = stage_copy(&src, app, version)?;
    drop(mount);
    if let Err(e) = check_app(&staged, Some(version), trust) {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(e);
    }
    Ok(staged)
}

/// Copies `src` to [`staged_path`] beside `app` (replacing an older copy there).
pub fn stage_copy(src: &Path, app: &Path, tag: &str) -> Result<PathBuf> {
    let staged = staged_path(app, tag);
    if staged.exists() {
        std::fs::remove_dir_all(&staged)?;
    }
    if let Err(e) = run(Command::new("/usr/bin/ditto").arg(src).arg(&staged)) {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(e);
    }
    Ok(staged)
}

/// Apple's signature on every file, from the project's team and for this app, notarized; and the
/// version the feed promised. With no team (tests) the signature only has to be intact.
pub fn check_app(app: &Path, version: Option<&str>, trust: &Trust) -> Result<()> {
    let mut cs = Command::new("/usr/bin/codesign");
    cs.args(["--verify", "--deep", "--strict"]);
    if let Some(team) = &trust.mac_team {
        cs.arg(format!("-R=anchor apple generic and certificate leaf[subject.OU] = \"{team}\" and identifier \"{MAC_ID}\""));
    }
    run(cs.arg(app))?;
    if trust.mac_team.is_some() {
        run(Command::new("/usr/sbin/spctl").args(["--assess", "--type", "execute"]).arg(app))?;
    }
    if let Some(v) = version {
        let has = bundle_version(app);
        if has.as_deref() != Some(v) {
            return err(format!("the app says {has:?}, the feed {v}"));
        }
    }
    Ok(())
}

/// Puts `staged` where `app` is in one step; `staged` then holds the old app. With no app
/// there (it was moved or deleted meanwhile), a plain rename.
pub fn swap(staged: &Path, app: &Path) -> Result<()> {
    if !app.exists() {
        std::fs::rename(staged, app)?;
        return Ok(());
    }
    let a = CString::new(staged.as_os_str().as_bytes()).map_err(|e| crate::Error(e.to_string()))?;
    let b = CString::new(app.as_os_str().as_bytes()).map_err(|e| crate::Error(e.to_string()))?;
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().into())
    }
}

pub fn wait_for_exit(pid: u32, wait: Duration) -> bool {
    let start = Instant::now();
    loop {
        let gone = unsafe { libc::kill(pid as libc::pid_t, 0) } == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        if gone {
            return true;
        }
        if start.elapsed() > wait {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Tells Launch Services about the new bundle, so Finder and the Dock show its version.
pub fn register(app: &Path) {
    let ls = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
    let _ = Command::new(ls).arg("-f").arg(app).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

pub fn open(app: &Path) {
    // An end-to-end test's app keeps its test settings: started directly, it inherits them
    // (LaunchServices wouldn't).
    #[cfg(feature = "test-key")]
    if std::env::var_os("DOSTOEVSKY_SUPPORT_DIR").is_some() {
        let exe = app.join("Contents/MacOS/dostoevsky");
        let _ = Command::new(exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        return;
    }
    let _ = Command::new("/usr/bin/open").arg(app).status();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("update-mac-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// An ad-hoc signed app bundle that says `version`.
    fn fake_app(at: &Path, version: &str) {
        std::fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
        std::fs::write(
            at.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{MAC_ID}</string><key>CFBundleExecutable</key><string>dostoevsky</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
            ),
        )
        .unwrap();
        std::fs::copy("/usr/bin/true", at.join("Contents/MacOS/dostoevsky")).unwrap();
        run(Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(at)).unwrap();
    }

    /// `hdiutil create` fails now and then on a CI runner, saying nothing; the next try lands.
    fn create_dmg(src: &Path, dmg: &Path) {
        let mut last = None;
        for _ in 0..3 {
            let made = run(Command::new("/usr/bin/hdiutil").args(["create", "-quiet", "-volname", "Dostoevsky", "-format", "UDZO", "-srcfolder"]).arg(src).arg(dmg));
            match made {
                Ok(_) => return,
                Err(e) => {
                    let _ = std::fs::remove_file(dmg);
                    last = Some(e);
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
        panic!("hdiutil create: {}", last.unwrap());
    }

    fn test_trust() -> Trust {
        Trust { keys: vec![], mac_team: None, allow_http: true }
    }

    #[test]
    fn bundles_and_places() {
        let exe = Path::new("/Applications/Dostoevsky.app/Contents/MacOS/dostoevsky");
        assert_eq!(bundle_of(exe), Some(PathBuf::from("/Applications/Dostoevsky.app")));
        assert_eq!(bundle_of(Path::new("/Users/a/target/release/dostoevsky")), None);
        assert_eq!(place(Path::new("/Users/a/target/release/dostoevsky")), Place::Download);
        let t = Path::new("/private/var/folders/x/T/AppTranslocation/ABC/d/Dostoevsky.app/Contents/MacOS/dostoevsky");
        assert!(matches!(place(t), Place::MoveToApplications(_)));
        let v = Path::new("/Volumes/Dostoevsky/Dostoevsky.app/Contents/MacOS/dostoevsky");
        assert!(matches!(place(v), Place::MoveToApplications(_)));
        let d = dir("place");
        let app = d.join("Dostoevsky.app");
        fake_app(&app, "1.0.0");
        assert_eq!(place(&app.join("Contents/MacOS/dostoevsky")), Place::InPlace(app.clone()));
        assert_eq!(staged_path(&app, "1.2.0"), d.join(".Dostoevsky-1.2.0.app"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn stages_from_a_disk_image_and_swaps() {
        let d = dir("stage");
        let installed = d.join("Applications/Dostoevsky.app");
        fake_app(&installed, "1.0.0");
        let src = d.join("src");
        fake_app(&src.join("Dostoevsky.app"), "1.2.0");
        std::os::unix::fs::symlink("/Applications", src.join("Applications")).unwrap();
        let dmg = d.join("Dostoevsky-1.2.0.dmg");
        create_dmg(&src, &dmg);

        assert!(stage_dmg(&dmg, &installed, "1.3.0", &test_trust()).is_err(), "a version the feed didn't promise");
        assert!(!staged_path(&installed, "1.3.0").exists());

        let staged = stage_dmg(&dmg, &installed, "1.2.0", &test_trust()).unwrap();
        assert_eq!(bundle_version(&staged).as_deref(), Some("1.2.0"));
        assert!(!dmg.with_extension("mnt").exists(), "detached");
        assert!(check_app(&staged, Some("1.2.0"), &Trust { mac_team: Some("NOTOURTEAM".into()), ..test_trust() }).is_err(), "ad hoc isn't the team's");

        swap(&staged, &installed).unwrap();
        assert_eq!(bundle_version(&installed).as_deref(), Some("1.2.0"));
        assert_eq!(bundle_version(&staged).as_deref(), Some("1.0.0"), "the old app, to remove");
        swap(&staged, &installed).unwrap();
        assert_eq!(bundle_version(&installed).as_deref(), Some("1.0.0"), "and back");

        std::fs::remove_dir_all(&installed).unwrap();
        swap(&staged, &installed).unwrap();
        assert!(installed.exists() && !staged.exists(), "nothing installed: a rename");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_broken_signature_fails() {
        let d = dir("tamper");
        let app = d.join("Dostoevsky.app");
        fake_app(&app, "1.2.0");
        assert_eq!(check_app(&app, Some("1.2.0"), &test_trust()), Ok(()));
        std::fs::write(app.join("Contents/MacOS/dostoevsky"), b"#!/bin/sh\n").unwrap();
        assert!(check_app(&app, Some("1.2.0"), &test_trust()).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn waits_for_a_process() {
        let mut child = Command::new("/bin/sleep").arg("0.3").spawn().unwrap();
        let pid = child.id();
        let t = std::thread::spawn(move || child.wait());
        assert!(wait_for_exit(pid, Duration::from_secs(5)));
        t.join().unwrap().unwrap();
        assert!(!wait_for_exit(std::process::id(), Duration::from_millis(200)), "this one is still running");
    }
}
