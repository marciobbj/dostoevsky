//! Whose updates the app installs: files signed by the release key, and on the Mac apps signed by
//! the project's Developer ID team. The key's secret half stays in the maintainer's Keychain
//! (`examples/keygen.rs`, docs/RELEASE.md); a fork with its own feed puts its own key here.

/// The release key's public half (Ed25519). More than one while a key is being replaced.
pub const RELEASE_KEYS: &[&str] = &["7f9f2cf2f80ce9410a3de3ad25a37de24f3ce4d9e09db93c69d26645d54ee9e4"];

/// The Developer ID team that signs the .dmg's app, and its bundle identifier.
pub const MAC_TEAM: &str = "PLT967TAS9";
pub const MAC_ID: &str = "app.dostoevsky.Dostoevsky";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trust {
    pub keys: Vec<[u8; 32]>,
    /// The team whose signature a staged Mac app must carry; `None` in tests (ad-hoc builds).
    pub mac_team: Option<String>,
    /// Feeds and files over plain http (a local test feed).
    pub allow_http: bool,
}

impl Trust {
    pub fn release() -> Trust {
        Trust {
            keys: RELEASE_KEYS.iter().filter_map(|k| crate::sign::parse_key(k)).collect(),
            mac_team: Some(MAC_TEAM.into()),
            allow_http: false,
        }
    }

    /// The release's, or with the `test-key` feature `DOSTOEVSKY_UPDATE_KEY`'s.
    pub fn get() -> Trust {
        #[cfg(feature = "test-key")]
        if let Some(k) = std::env::var("DOSTOEVSKY_UPDATE_KEY").ok().and_then(|k| crate::sign::parse_key(&k)) {
            return Trust { keys: vec![k], mac_team: None, allow_http: true };
        }
        Trust::release()
    }

    pub fn url_ok(&self, url: &str) -> bool {
        url.starts_with("https://") || (self.allow_http && url.starts_with("http://"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_key_reads() {
        assert_eq!(Trust::release().keys.len(), RELEASE_KEYS.len(), "every release key is 64 hex digits");
    }
}
