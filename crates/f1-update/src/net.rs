//! Asking GitHub for the latest release and fetching its file.

use crate::release::{self, Manifest, APP, MANIFEST, SIGNATURE};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const AGENT: &str = "jjab-f1-updater";
/// Largest game file accepted.
const MAX_FILE: u64 = 512 << 20;
const MAX_REDIRECTS: usize = 5;

/// Where releases come from and what they must be signed with. A released
/// game only ever has [`Config::release`].
#[derive(Clone, Debug)]
pub struct Config {
    api: String,
    /// Asset addresses must start with this.
    assets: String,
    /// Hosts a download may be redirected to; `.x` matches its subdomains.
    hosts: &'static [&'static str],
    https_only: bool,
    key: Option<[u8; 32]>,
    platform: Option<&'static str>,
}

impl Config {
    pub fn release() -> Config {
        Config {
            api: "https://api.github.com/repos/hyeongyu2010-pixel/jjab-f1/releases/latest".into(),
            assets: "https://github.com/hyeongyu2010-pixel/jjab-f1/releases/download/".into(),
            hosts: &["github.com", "api.github.com", ".githubusercontent.com"],
            https_only: true,
            key: release::public_key(include_str!("../release-key.pub")),
            platform: crate::PLATFORM,
        }
    }

    /// A server on this machine, for the tests below.
    #[cfg(test)]
    fn local(base: &str, key: [u8; 32]) -> Config {
        Config {
            api: format!("{base}/latest"),
            assets: format!("{base}/dl/"),
            hosts: &["127.0.0.1"],
            https_only: false,
            key: Some(key),
            platform: Some("windows-x64"),
        }
    }

    /// Whether a release key has been set.
    pub fn ready(&self) -> bool {
        self.key.is_some() && self.platform.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No release key yet, or no releases for this system.
    NotReady,
    /// Offline, rate-limited or the server is unwell.
    Unreachable,
    /// Something about the release is not as it must be; it is not installed.
    Refused(&'static str),
    Cancelled,
    /// The file could not be written.
    Disk,
}

/// A newer, correctly signed release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The release's description on GitHub (not signed; shown only).
    pub notes: String,
    pub name: String,
    pub size: u64,
    url: String,
    sha256: String,
}

#[derive(Deserialize)]
struct Listing {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

fn agent(config: &Config, body: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(config.https_only)
        // Redirects are followed by hand, to check where they lead.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_resolve(Some(Duration::from_secs(5)))
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_recv_response(Some(Duration::from_secs(10)))
        .timeout_recv_body(Some(body))
        .user_agent(AGENT)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

/// Whether a redirect may be followed to `url`.
fn allowed(config: &Config, url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let scheme = uri.scheme_str();
    if !(scheme == Some("https") || !config.https_only && scheme == Some("http")) {
        return false;
    }
    // No user names in front of the host.
    if uri.authority().is_none_or(|a| a.as_str().contains('@')) {
        return false;
    }
    let host = uri.host().unwrap_or("").to_ascii_lowercase();
    config.hosts.iter().any(|h| {
        if h.starts_with('.') {
            host.ends_with(h)
        } else {
            host == *h
        }
    })
}

fn get(
    config: &Config,
    agent: &ureq::Agent,
    url: &str,
) -> Result<ureq::http::Response<ureq::Body>, Error> {
    let mut url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let response = agent
            .get(&url)
            .header("Accept", "*/*")
            .call()
            .map_err(|_| Error::Unreachable)?;
        match response.status().as_u16() {
            200 => return Ok(response),
            301 | 302 | 303 | 307 | 308 => {
                url = response
                    .headers()
                    .get("location")
                    .and_then(|l| l.to_str().ok())
                    .filter(|l| allowed(config, l))
                    .ok_or(Error::Refused("redirect"))?
                    .into();
            }
            _ => return Err(Error::Unreachable),
        }
    }
    Err(Error::Refused("redirect"))
}

/// The whole of a small file.
fn read(config: &Config, agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    get(config, agent, url)?
        .into_body()
        .into_reader()
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|_| Error::Unreachable)?;
    if data.len() as u64 > limit {
        return Err(Error::Refused("too large"));
    }
    Ok(data)
}

/// The latest release if it is newer than `current` and signed; `None` when
/// there is nothing newer.
pub fn check(config: &Config, current: &str) -> Result<Option<Release>, Error> {
    let (Some(key), Some(platform)) = (&config.key, config.platform) else {
        return Err(Error::NotReady);
    };
    let current = semver::Version::parse(current).map_err(|_| Error::Refused("own version"))?;
    let agent = agent(config, Duration::from_secs(20));
    let listing: Listing = serde_json::from_slice(&read(config, &agent, &config.api, 1 << 20)?)
        .map_err(|_| Error::Unreachable)?;
    if listing.draft || listing.prerelease {
        return Ok(None);
    }
    let tag = listing.tag_name.trim_start_matches('v');
    let version = semver::Version::parse(tag).map_err(|_| Error::Refused("version"))?;
    if version <= current || !version.pre.is_empty() {
        return Ok(None);
    }
    let asset = |name: &str| {
        listing
            .assets
            .iter()
            .find(|a| a.name == name && a.browser_download_url.starts_with(&config.assets))
            .ok_or(Error::Refused("missing file"))
    };
    let manifest = read(
        config,
        &agent,
        &asset(MANIFEST)?.browser_download_url,
        1 << 16,
    )?;
    let signature = read(config, &agent, &asset(SIGNATURE)?.browser_download_url, 256)?;
    if !release::verify(key, &manifest, &String::from_utf8_lossy(&signature)) {
        return Err(Error::Refused("signature"));
    }
    let manifest: Manifest =
        serde_json::from_slice(&manifest).map_err(|_| Error::Refused("manifest"))?;
    // The signed version is the one that counts: an old manifest under a new
    // tag is a downgrade.
    if manifest.app != APP || manifest.version != tag {
        return Err(Error::Refused("version"));
    }
    let file = manifest
        .files
        .iter()
        .find(|f| f.platform == platform)
        .ok_or(Error::Refused("platform"))?;
    let plain = !file.name.is_empty()
        && !file.name.starts_with('.')
        && file
            .name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !plain || file.size == 0 || file.size > MAX_FILE {
        return Err(Error::Refused("manifest"));
    }
    let remote = asset(&file.name)?;
    if remote.size != file.size {
        return Err(Error::Refused("size"));
    }
    Ok(Some(Release {
        version: tag.into(),
        notes: listing
            .body
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(600)
            .collect(),
        name: file.name.clone(),
        size: file.size,
        url: remote.browser_download_url.clone(),
        sha256: file.sha256.to_ascii_lowercase(),
    }))
}

/// Fetch the release's file to `to`. Nothing is left there unless its size and
/// hash are those of the signed manifest.
pub fn download(
    config: &Config,
    release: &Release,
    to: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), Error> {
    let part = to.with_extension("part");
    let result = fetch(config, release, &part, cancel, progress)
        .and_then(|()| std::fs::rename(&part, to).map_err(|_| Error::Disk));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn fetch(
    config: &Config,
    release: &Release,
    part: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), Error> {
    if !release.url.starts_with(&config.assets) {
        return Err(Error::Refused("address"));
    }
    let agent = agent(config, Duration::from_secs(15 * 60));
    let mut reader = get(config, &agent, &release.url)?.into_body().into_reader();
    let mut file = std::fs::File::create(part).map_err(|_| Error::Disk)?;
    let mut hash = Sha256::new();
    let mut done = 0u64;
    let mut buffer = vec![0; 1 << 16];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let n = reader.read(&mut buffer).map_err(|_| Error::Unreachable)?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > release.size {
            return Err(Error::Refused("size"));
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n]).map_err(|_| Error::Disk)?;
        progress(done);
    }
    if done != release.size {
        return Err(Error::Unreachable);
    }
    if release::hex(&hash.finalize()) != release.sha256 {
        return Err(Error::Refused("hash"));
    }
    file.sync_all().map_err(|_| Error::Disk)
}

#[cfg(test)]
mod tests;
