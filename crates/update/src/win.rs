//! Windows: the per-user .msi (`packaging/windows/dostoevsky.wxs`: `MajorUpgrade`,
//! `Scope="perUser"`) installs over the old version without an administrator prompt, and the app
//! downloaded it itself, so the file has no mark of the web and SmartScreen doesn't stop it. The
//! helper runs `msiexec` once the app has quit; Windows Installer rolls back by itself if it fails.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::{err, Place, Result};

/// Where the installer puts the app: `%LOCALAPPDATA%\Programs\Dostoevsky\dostoevsky.exe`.
pub fn installed_exe() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("Programs").join("Dostoevsky").join("dostoevsky.exe"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Only the installer's copy updates itself; a copy run from elsewhere (a build, a zip) downloads.
pub fn place(exe: &Path) -> Place {
    match installed_exe() {
        Some(i) if same_path(exe, &i) => Place::InPlace(exe.to_path_buf()),
        _ => Place::Download,
    }
}

/// The helper's copy of the running app, outside the folder the installer replaces.
pub fn helper_copy(exe: &Path, dir: &Path) -> Result<PathBuf> {
    let d = dir.join("helper");
    std::fs::create_dir_all(&d)?;
    let to = d.join("dostoevsky-update.exe");
    std::fs::copy(exe, &to)?;
    Ok(to)
}

pub fn wait_for_exit(pid: u32, wait: Duration) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        // Gone already: nothing to open.
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let r = WaitForSingleObject(h, wait.as_millis().min(u32::MAX as u128) as u32);
        let _ = CloseHandle(h);
        r == WAIT_OBJECT_0
    }
}

/// msiexec's exit codes that mean installed: done, done but restart, done and restarting.
pub fn installed(code: i32) -> bool {
    matches!(code, 0 | 3010 | 1641)
}

/// Another installation is running.
const BUSY: i32 = 1618;

/// Installs `msi`: with Windows Installer's small progress box (`/passive`), or with nothing on
/// screen when the app was quitting anyway (`quiet`, `/qn`). Retries for a minute while another
/// installation holds Windows Installer.
pub fn msiexec(msi: &Path, quiet: bool, log: &Path) -> Result<i32> {
    let start = Instant::now();
    loop {
        let status = Command::new("msiexec")
            .arg("/i")
            .arg(msi)
            .arg(if quiet { "/qn" } else { "/passive" })
            .arg("/norestart")
            .arg("/l*v")
            .arg(log)
            .status()?;
        let code = status.code().unwrap_or(-1);
        if code != BUSY || start.elapsed() > Duration::from_secs(60) {
            return Ok(code);
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

pub fn open(exe: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    if !exe.exists() {
        return err(format!("{} is gone", exe.display()));
    }
    Command::new(exe).creation_flags(DETACHED_PROCESS).spawn()?;
    Ok(())
}
