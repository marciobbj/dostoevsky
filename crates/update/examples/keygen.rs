//! A new release key (docs/RELEASE.md, "The release key"): the secret half goes into the login
//! Keychain as `dostoevsky-update-signing` and is never printed; the public half is printed for
//! `crates/update/src/trust.rs`. Refuses when the Keychain already has one.
//!
//!     cargo run -p update --example keygen
//!
//! Back the secret up somewhere offline (a password manager):
//!     security find-generic-password -s dostoevsky-update-signing -w

use std::process::Command;

const SERVICE: &str = "dostoevsky-update-signing";

fn main() {
    if !cfg!(target_os = "macos") {
        eprintln!("keygen keeps the key in the macOS Keychain");
        std::process::exit(1);
    }
    let exists = Command::new("/usr/bin/security").args(["find-generic-password", "-s", SERVICE]).output().is_ok_and(|o| o.status.success());
    if exists {
        eprintln!("the Keychain already has {SERVICE}; delete it first to make a new one");
        std::process::exit(1);
    }
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).expect("random bytes");
    let ok = Command::new("/usr/bin/security")
        .args(["add-generic-password", "-s", SERVICE, "-a", "ed25519", "-l", "Dostoevsky update signing key", "-w", &hex::encode(secret)])
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("couldn't add the key to the Keychain");
        std::process::exit(1);
    }
    println!("{}", hex::encode(update::sign::public_key(&secret)));
}
