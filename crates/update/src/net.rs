//! The two requests: the feed (a plain GET of a static file: no cookies, no identifiers, a
//! User-Agent naming only the version), and the release file, resumed where a download stopped.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crate::trust::Trust;
use crate::{err, Asset, Feed, Result};

pub const FEED_URL: &str = "https://dostoevsky.app/version.json";

/// The feed's address: `DOSTOEVSKY_UPDATES_URL` points it elsewhere for testing.
pub fn feed_url() -> String {
    std::env::var("DOSTOEVSKY_UPDATES_URL").unwrap_or_else(|_| FEED_URL.into())
}

fn agent(total: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(total)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into()
}

pub fn user_agent(version: &str) -> String {
    format!("Dostoevsky/{version}")
}

pub fn fetch_feed(url: &str, version: &str, trust: &Trust) -> Result<Feed> {
    if !trust.url_ok(url) {
        return err(format!("not https: {url}"));
    }
    let mut res = agent(Some(Duration::from_secs(20))).get(url).header("User-Agent", user_agent(version)).call()?;
    if res.status() != 200 {
        return err(format!("feed: HTTP {}", res.status()));
    }
    let body = res.body_mut().with_config().limit(64 * 1024).read_to_string()?;
    Feed::parse(&body).ok_or_else(|| crate::Error("feed: not version.json".into()))
}

/// The file's place in `dir`: its name from the URL, never a path from it.
pub fn file_in(dir: &Path, asset: &Asset) -> PathBuf {
    let name = asset.url.rsplit('/').next().unwrap_or("").split(['?', '#']).next().unwrap_or("");
    let safe = !name.is_empty() && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    dir.join(if safe { name } else { "update.bin" })
}

/// Downloads `asset` to `dest` through `dest.part`, picking up a part already there. `done` counts
/// the bytes on disk; `stop` ends it early (the part stays for next time). Checks the size only:
/// the signature is [`crate::sign::verify_file`]'s.
pub fn download(asset: &Asset, dest: &Path, version: &str, trust: &Trust, done: &AtomicU64, stop: &AtomicBool) -> Result<()> {
    if !trust.url_ok(&asset.url) {
        return err(format!("not https: {}", asset.url));
    }
    if std::fs::metadata(dest).is_ok_and(|m| m.len() == asset.size) {
        done.store(asset.size, Ordering::Relaxed);
        return Ok(());
    }
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    let part = PathBuf::from(format!("{}.part", dest.display()));
    let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have > asset.size {
        std::fs::remove_file(&part)?;
        have = 0;
    }
    if have < asset.size {
        let mut req = agent(Some(Duration::from_secs(60 * 60))).get(&asset.url).header("User-Agent", user_agent(version));
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let mut res = req.call()?;
        let mut out: File = match res.status().as_u16() {
            206 if have > 0 => OpenOptions::new().append(true).open(&part)?,
            200 => {
                have = 0;
                File::create(&part)?
            }
            s => return err(format!("download: HTTP {s}")),
        };
        done.store(have, Ordering::Relaxed);
        let mut body = res.body_mut().with_config().limit(asset.size - have + 1).reader();
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            if stop.load(Ordering::Relaxed) {
                return err("stopped");
            }
            let n = body.read(&mut buf)?;
            if n == 0 {
                break;
            }
            have += n as u64;
            if have > asset.size {
                drop(out);
                let _ = std::fs::remove_file(&part);
                return err("download: longer than the feed says");
            }
            out.write_all(&buf[..n])?;
            done.store(have, Ordering::Relaxed);
        }
        out.sync_all()?;
    }
    if have != asset.size {
        return err(format!("download: {have} of {} bytes", asset.size));
    }
    std::fs::rename(&part, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::net::TcpListener;

    /// Serves `body` on 127.0.0.1, honouring `Range: bytes=N-`, for `n` requests.
    fn serve(body: Vec<u8>, n: usize) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in l.incoming().take(n) {
                let mut s = s.unwrap();
                let mut r = std::io::BufReader::new(s.try_clone().unwrap());
                let mut from = None;
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = v.trim().trim_end_matches('-').parse::<usize>().ok();
                    }
                }
                let (status, part) = match from {
                    Some(f) => ("206 Partial Content", &body[f..]),
                    None => ("200 OK", &body[..]),
                };
                write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", part.len()).unwrap();
                s.write_all(part).unwrap();
            }
        });
        format!("http://{addr}/files/Dostoevsky-9.9.9.dmg")
    }

    fn dir() -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let d = std::env::temp_dir().join(format!("update-net-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn trust() -> Trust {
        Trust { keys: vec![], mac_team: None, allow_http: true }
    }

    fn asset(url: String, size: usize) -> Asset {
        Asset { url, size: size as u64, sha256: String::new(), sig: vec![], min_os: None }
    }

    #[test]
    fn downloads_and_resumes() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let a = asset(serve(body.clone(), 2), body.len());
        let d = dir();
        let dest = file_in(&d, &a);
        assert_eq!(dest.file_name().unwrap(), "Dostoevsky-9.9.9.dmg");
        std::fs::write(format!("{}.part", dest.display()), &body[..100_000]).unwrap();
        let done = AtomicU64::new(0);
        download(&a, &dest, "1.0.0", &trust(), &done, &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        assert_eq!(done.load(Ordering::Relaxed), body.len() as u64);
        // Already there: no request.
        download(&a, &dest, "1.0.0", &trust(), &done, &AtomicBool::new(false)).unwrap();
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_wrong_size_fails() {
        let body = vec![1u8; 5000];
        let a = asset(serve(body, 1), 4000);
        let d = dir();
        let dest = file_in(&d, &a);
        assert!(download(&a, &dest, "1.0.0", &trust(), &AtomicU64::new(0), &AtomicBool::new(false)).is_err());
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn https_only_outside_tests() {
        let a = asset("http://example.org/x.dmg".into(), 1);
        let t = Trust { keys: vec![], mac_team: None, allow_http: false };
        assert!(download(&a, Path::new("/nonexistent/x"), "1", &t, &AtomicU64::new(0), &AtomicBool::new(false)).is_err());
        assert!(fetch_feed("http://example.org/version.json", "1", &t).is_err());
    }

    #[test]
    fn file_names_come_from_the_url_safely() {
        let d = Path::new("/u");
        let f = |u: &str| file_in(d, &asset(u.into(), 1));
        assert_eq!(f("https://x/a/Dostoevsky-1.2.0-x64.msi?x=1"), d.join("Dostoevsky-1.2.0-x64.msi"));
        assert_eq!(f("https://x/a/..%2F..%2Fevil"), d.join("update.bin"));
        assert_eq!(f("https://x/a/"), d.join("update.bin"));
        assert_eq!(f("https://x/a/.hidden"), d.join("update.bin"));
    }
}
