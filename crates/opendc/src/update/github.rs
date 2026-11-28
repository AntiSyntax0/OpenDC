//! Asking GitHub what there is, and fetching it. Nothing is sent but the
//! request and the name of the program.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use ureq::tls::{RootCerts, TlsConfig};

use super::{Channel, Found, MANIFEST, MANIFEST_FORMAT, Manifest, Problem};

const AGENT: &str = "OpenDC-updater";
/// The most that is read of an answer about releases, and of a manifest.
const MOST_LIST: u64 = 4 * 1024 * 1024;
const MOST_MANIFEST: u64 = 64 * 1024;
/// A package larger than this is not the game.
pub const MOST_PACKAGE: u64 = 512 * 1024 * 1024;
/// The most that is shown of a release's notes.
const MOST_NOTES: usize = 2000;
/// How testing builds are tagged, followed by the build number.
const TEST_TAG: &str = "test-";

/// Where things are fetched from, so that tests can stand in for the web.
pub trait Fetch {
    /// A short text. Nothing where there is no such address.
    fn text(&self, url: &str, most: u64) -> Result<Option<String>, Problem>;

    /// A file, telling how many bytes have arrived as they do.
    fn file(
        &self,
        url: &str,
        to: &Path,
        most: u64,
        arrived: &mut dyn FnMut(u64),
    ) -> Result<(), Problem>;
}

pub struct Web {
    agent: ureq::Agent,
}

impl Web {
    pub fn new() -> Self {
        // Fails only if it has been done before.
        let _ = rustls::crypto::ring::default_provider().install_default();
        // The system's own certificates, so that it works where an office
        // network inspects traffic.
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .user_agent(AGENT)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(15 * 60)))
            .build();
        Self {
            agent: config.into(),
        }
    }

    fn get(&self, url: &str) -> Result<Option<ureq::Body>, Problem> {
        let response = self
            .agent
            .get(url)
            .call()
            .map_err(|e| Problem::Network(e.to_string()))?;
        match response.status().as_u16() {
            200 => Ok(Some(response.into_body())),
            404 => Ok(None),
            403 | 429 => Err(Problem::TooSoon),
            status => Err(Problem::Network(format!("HTTP {status}"))),
        }
    }
}

impl Fetch for Web {
    fn text(&self, url: &str, most: u64) -> Result<Option<String>, Problem> {
        let Some(mut body) = self.get(url)? else {
            return Ok(None);
        };
        body.with_config()
            .limit(most)
            .read_to_string()
            .map(Some)
            .map_err(|e| Problem::Network(e.to_string()))
    }

    fn file(
        &self,
        url: &str,
        to: &Path,
        most: u64,
        arrived: &mut dyn FnMut(u64),
    ) -> Result<(), Problem> {
        let Some(mut body) = self.get(url)? else {
            return Err(Problem::Network("HTTP 404".into()));
        };
        let reader = body.with_config().limit(most).reader();
        copy(reader, to, arrived)
    }
}

/// Writes what is read to a file, a piece at a time.
pub fn copy(mut from: impl Read, to: &Path, arrived: &mut dyn FnMut(u64)) -> Result<(), Problem> {
    let files = |e: std::io::Error| Problem::Files(e.to_string());
    let mut out = File::create(to).map_err(files)?;
    let mut piece = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        let read = from
            .read(&mut piece)
            .map_err(|e| Problem::Network(e.to_string()))?;
        if read == 0 {
            break;
        }
        out.write_all(&piece[..read]).map_err(files)?;
        total += read as u64;
        arrived(total);
    }
    out.flush().map_err(files)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<ReleaseFile>,
}

#[derive(Deserialize)]
struct ReleaseFile {
    name: String,
    browser_download_url: String,
}

fn bad(error: impl ToString) -> Problem {
    Problem::BadRelease(error.to_string())
}

/// The address of one of a release's files. It has to be the repository's own.
fn address<'a>(repo: &str, release: &'a Release, name: &str) -> Option<&'a str> {
    let own = format!("https://github.com/{repo}/releases/download/").to_ascii_lowercase();
    release
        .assets
        .iter()
        .find(|a| a.name == name)
        .map(|a| a.browser_download_url.as_str())
        .filter(|url| url.to_ascii_lowercase().starts_with(&own))
}

fn newest_test(fetch: &dyn Fetch, repo: &str) -> Result<Option<Release>, Problem> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=30");
    let Some(text) = fetch.text(&url, MOST_LIST)? else {
        return Ok(None);
    };
    let releases: Vec<Release> = serde_json::from_str(&text).map_err(bad)?;
    Ok(releases
        .into_iter()
        .filter(|r| !r.draft && r.prerelease)
        .filter_map(|r| {
            let number: u64 = r.tag_name.strip_prefix(TEST_TAG)?.parse().ok()?;
            Some((number, r))
        })
        .max_by_key(|&(number, _)| number)
        .map(|(_, r)| r))
}

fn latest_stable(fetch: &dyn Fetch, repo: &str) -> Result<Option<Release>, Problem> {
    // GitHub leaves drafts and test releases out of this one.
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    match fetch.text(&url, MOST_LIST)? {
        Some(text) => serde_json::from_str(&text).map(Some).map_err(bad),
        None => Ok(None),
    }
}

/// The newest build on a channel, with the package for a system. The testing
/// channel offers whichever is newer of the latest test build and the latest
/// stable release, so that a test build made into a release is not the end of
/// the line.
pub fn find(
    fetch: &dyn Fetch,
    repo: &str,
    channel: Channel,
    system: &str,
) -> Result<Found, Problem> {
    let test = match channel {
        Channel::Testing => newest_test(fetch, repo)?,
        Channel::Stable => None,
    };
    let mut best: Option<Found> = None;
    let mut trouble = None;
    for release in [test, latest_stable(fetch, repo)?].into_iter().flatten() {
        match read(fetch, repo, release, system) {
            Ok(found) => {
                if best
                    .as_ref()
                    .is_none_or(|b| found.manifest.build > b.manifest.build)
                {
                    best = Some(found);
                }
            }
            // Not knowing what a release holds, it cannot be said which is
            // newer.
            Err(e @ (Problem::Network(_) | Problem::TooSoon)) => return Err(e),
            // One that is no use here leaves the other.
            Err(e) => {
                trouble.get_or_insert(e);
            }
        }
    }
    best.ok_or_else(|| trouble.unwrap_or(Problem::NoRelease))
}

/// What a release holds for a system.
fn read(fetch: &dyn Fetch, repo: &str, release: Release, system: &str) -> Result<Found, Problem> {
    let url = address(repo, &release, MANIFEST).ok_or(Problem::NoRelease)?;
    let text = fetch
        .text(url, MOST_MANIFEST)?
        .ok_or_else(|| bad("its manifest is missing"))?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(bad)?;
    if manifest.format != MANIFEST_FORMAT {
        return Err(bad("its manifest is of a kind this build cannot read"));
    }
    let asset = manifest
        .assets
        .get(system)
        .cloned()
        .ok_or(Problem::NoPackage)?;
    let url = address(repo, &release, &asset.file)
        .ok_or(Problem::NoPackage)?
        .to_owned();
    let notes = release.body.unwrap_or_default();
    Ok(Found {
        repo: repo.to_owned(),
        manifest,
        asset,
        url,
        notes: notes.chars().take(MOST_NOTES).collect(),
    })
}
