//! Keeping the game up to date from the releases of a GitHub repository.
//!
//! Each release carries a manifest that says which build it is, whether it can
//! load the same saves, and the size and SHA-256 of the package for each
//! system. The game downloads the package for its own, checks it against the
//! manifest, tries it out, and swaps it in, keeping the build it replaces so
//! that it can be gone back to.
//!
//! The browser demo is always the newest there is, and does none of this.

#[cfg(not(target_arch = "wasm32"))]
pub mod command;
#[cfg(not(target_arch = "wasm32"))]
pub mod github;
#[cfg(not(target_arch = "wasm32"))]
pub mod install;
#[cfg(not(target_arch = "wasm32"))]
pub mod worker;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The version of this game. A change of the last number goes out as test
/// builds. Only a change of the first two is released as stable.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

impl Manifest {
    /// Its version, if it says one that looks like one.
    pub fn said_version(&self) -> Option<&str> {
        let plain = |c: char| c.is_ascii_alphanumeric() || ".-+".contains(c);
        let version = self.version.as_str();
        (!version.is_empty() && version.len() <= 24 && version.chars().all(plain))
            .then_some(version)
    }
}

/// Where updates come from unless the player names another place.
pub const DEFAULT_REPO: &str = "AntiSyntax0/OpenDC";
/// The name of the manifest among a release's files.
pub const MANIFEST: &str = "opendc-update.json";
/// The layout of the manifest that this game reads.
pub const MANIFEST_FORMAT: u32 = 1;

/// When the game looks for a newer build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckMode {
    /// Look when the game starts.
    #[default]
    Launch,
    /// Look again every now and then while the game runs, as well as at the
    /// start.
    Automatic,
    /// Look only when told to.
    Manual,
}

/// How long the game goes between looks, when it is set to look by itself.
pub const AUTOMATIC_MINUTES: u64 = 15;

impl CheckMode {
    pub const ALL: [Self; 3] = [Self::Launch, Self::Automatic, Self::Manual];

    pub fn name(self) -> &'static str {
        match self {
            Self::Launch => "launch",
            Self::Automatic => "automatic",
            Self::Manual => "manual",
        }
    }

    /// From its name in the settings file. Files from before there were three
    /// ways also say `ask` and `auto`, which looked at the start.
    pub fn named(name: &str) -> Option<Self> {
        let name = match name {
            "ask" | "auto" => "launch",
            other => other,
        };
        Self::ALL.into_iter().find(|m| m.name() == name)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    /// Only the releases that were meant for everyone.
    #[default]
    Stable,
    /// Every change that passes its checks.
    Testing,
}

impl Channel {
    pub const ALL: [Self; 2] = [Self::Stable, Self::Testing];

    pub fn name(self) -> &'static str {
        match self {
            Self::Testing => "testing",
            Self::Stable => "stable",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateSettings {
    pub check: CheckMode,
    /// Whether a newer build that can load the saves is fetched and put in
    /// without asking.
    pub auto_install: bool,
    pub channel: Channel,
    /// A GitHub repository, as its owner and name.
    pub repo: String,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            check: CheckMode::default(),
            auto_install: false,
            channel: Channel::default(),
            repo: DEFAULT_REPO.into(),
        }
    }
}

/// The address of a repository, as it is shown and typed.
pub fn repo_url(repo: &str) -> String {
    format!("https://github.com/{repo}.git")
}

/// A repository's owner and name, from what a player typed or pasted. It goes
/// into web addresses, so only what GitHub allows gets through.
pub fn parse_repo(text: &str) -> Option<String> {
    let text = text.trim();
    let text = ["https://github.com/", "http://github.com/", "github.com/"]
        .iter()
        .find_map(|start| text.strip_prefix(start))
        .unwrap_or(text);
    let text = text.strip_suffix('/').unwrap_or(text);
    let text = text.strip_suffix(".git").unwrap_or(text);
    let (owner, name) = text.split_once('/')?;
    let good = |part: &str, most: usize, extra: &[char]| {
        !part.is_empty()
            && part.len() <= most
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(&c))
    };
    (good(owner, 39, &['-']) && good(name, 100, &['-', '_', '.']))
        .then(|| format!("{owner}/{name}"))
}

/// Which build this is. A build made by hand has no number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Build {
    pub number: u64,
    pub commit: &'static str,
    /// The repository whose checks built it.
    pub repo: &'static str,
}

fn number(text: Option<&str>) -> u64 {
    text.and_then(|t| t.parse().ok()).unwrap_or(0)
}

impl Build {
    /// The build that is running. The numbers are set when it is made.
    pub fn this() -> Self {
        Self {
            number: number(option_env!("OPENDC_BUILD")),
            commit: option_env!("OPENDC_COMMIT").unwrap_or(""),
            repo: option_env!("OPENDC_REPO").unwrap_or(DEFAULT_REPO),
        }
    }

    pub fn short_commit(&self) -> &str {
        self.commit.get(..7).unwrap_or(self.commit)
    }
}

/// The package for one system.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub file: String,
    pub sha256: String,
    pub size: u64,
}

/// What a release says about itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// Its version, such as `0.1.1`. Releases made before this was said have
    /// none.
    #[serde(default)]
    pub version: String,
    pub build: u64,
    pub commit: String,
    /// The layout of its saves, and the fingerprint of its content.
    pub save_version: u16,
    pub content: String,
    /// The oldest layout it can read. Builds that do not say read only their
    /// own, and only with their own content.
    #[serde(default)]
    pub oldest_save: Option<u16>,
    /// By system, such as `windows-x86_64`.
    #[serde(default)]
    pub assets: BTreeMap<String, Asset>,
}

/// A build that can be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub repo: String,
    pub manifest: Manifest,
    /// The package for this system.
    pub asset: Asset,
    pub url: String,
    /// What the release says has changed.
    pub notes: String,
}

/// Whether a build that was found is one to move to. From the repository that
/// built this game, only a later build is; build numbers from anywhere else
/// say nothing, so there any other commit is.
pub fn wanted(current: Build, found: &Found) -> bool {
    if found.repo.eq_ignore_ascii_case(current.repo) {
        found.manifest.build > current.number
    } else {
        found.manifest.commit != current.commit
    }
}

/// Why something to do with updating did not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// GitHub could not be reached, or answered with an error.
    Network(String),
    /// Too many questions were asked of GitHub for now.
    TooSoon,
    /// The repository is not there, or has nothing on this channel.
    NoRelease,
    /// A release that cannot be made sense of.
    BadRelease(String),
    /// The release has nothing for this system.
    NoPackage,
    /// What arrived is not what the release describes.
    Damaged,
    /// The new build did not run here.
    DoesNotRun(String),
    /// This copy was not unpacked from a package, so it cannot be replaced.
    NotPackaged,
    /// A package manager installed this copy, and has to replace it.
    SystemPackage,
    /// macOS is running the app from a read-only copy of itself.
    Translocated,
    /// The game's folder cannot be written to.
    NotWritable(String),
    /// Something else is where the updater would put its files.
    InTheWay(String),
    /// A file could not be moved, read or written.
    Files(String),
    /// There is no earlier build to go back to.
    NoPrevious,
}

/// How things stand with updates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Box<Found>),
    /// With the percent that has arrived.
    Fetching(Box<Found>, u8),
    /// The build with this number takes over when the game starts again.
    Ready(u64),
    Failed(Problem),
}

impl Status {
    /// Whether nothing else may be started for now.
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Fetching(..) | Self::Ready(_))
    }
}

/// What the update window shows.
#[derive(Clone, Debug)]
pub struct UpdateView {
    pub build: Build,
    pub settings: UpdateSettings,
    pub status: Status,
    /// The number of the build that can be gone back to.
    pub previous: Option<u64>,
    /// Why this copy cannot be replaced.
    pub blocked: Option<Problem>,
    /// Whether the build that was found can load this one's saves.
    pub keeps_saves: bool,
}

impl Default for UpdateView {
    fn default() -> Self {
        Self {
            build: Build::this(),
            settings: UpdateSettings::default(),
            status: Status::Idle,
            previous: None,
            blocked: None,
            keeps_saves: true,
        }
    }
}

/// What the player asks of the updater.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    Check,
    Install,
    RollBack,
    /// Closes the game and starts the installed build.
    Restart,
    SetCheck(CheckMode),
    SetAutoInstall(bool),
    SetChannel(Channel),
    SetRepo(String),
}

/// Whether a build can load the saves of the one that is running. One that
/// reads old layouts is taken to, although a save that uses something its
/// content has dropped would still not load; hence [`same_saves`].
pub fn keeps_saves(manifest: &Manifest, content: u64) -> bool {
    let ours = opendc_sim::SAVE_VERSION;
    match manifest.oldest_save {
        Some(oldest) => (oldest..=manifest.save_version).contains(&ours),
        None => same_saves(manifest, content),
    }
}

/// Whether a build has the same save layout and content as the one that is
/// running. Where it does not, the saves are copied aside before it comes in.
pub fn same_saves(manifest: &Manifest, content: u64) -> bool {
    manifest.save_version == opendc_sim::SAVE_VERSION
        && manifest.content == format!("{content:016x}")
}

/// What a release is to say about this build, apart from its packages.
pub fn own_manifest(content: u64) -> Manifest {
    let build = Build::this();
    Manifest {
        format: MANIFEST_FORMAT,
        version: VERSION.into(),
        build: build.number,
        commit: build.commit.into(),
        save_version: opendc_sim::SAVE_VERSION,
        content: format!("{content:016x}"),
        oldest_save: Some(opendc_sim::OLDEST_SAVE_VERSION),
        assets: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_carry_over_to_builds_that_read_their_layout() {
        let content = 7;
        let ours = opendc_sim::SAVE_VERSION;
        let mine = own_manifest(content);
        assert!(keeps_saves(&mine, content) && same_saves(&mine, content));
        // A later layout with other content reads ours, but is not the same.
        let later = Manifest {
            save_version: ours + 1,
            content: "other".into(),
            ..mine.clone()
        };
        assert!(keeps_saves(&later, content) && !same_saves(&later, content));
        let dropped = Manifest {
            oldest_save: Some(ours + 1),
            ..later.clone()
        };
        assert!(!keeps_saves(&dropped, content));
        // An older build, or one that does not say, reads only its own.
        let older = Manifest {
            save_version: ours - 1,
            ..mine.clone()
        };
        assert!(!keeps_saves(&older, content));
        let silent = Manifest {
            oldest_save: None,
            ..later
        };
        assert!(!keeps_saves(&silent, content));
    }

    #[test]
    fn repositories_are_read_from_names_and_addresses() {
        for text in [
            "AntiSyntax0/OpenDC",
            " https://github.com/AntiSyntax0/OpenDC/ ",
            "github.com/AntiSyntax0/OpenDC.git",
        ] {
            assert_eq!(parse_repo(text).as_deref(), Some(DEFAULT_REPO), "{text}");
        }
        for text in [
            "",
            "OpenDC",
            "a/b/c",
            "a/..",
            "../b",
            "a b/c",
            "a/c?x=1",
            "https://example.com/a/b",
            "a@evil/b",
            "a_b/c",
        ] {
            assert_eq!(parse_repo(text), None, "{text}");
        }
    }

    pub(super) fn found(repo: &str, build: u64, commit: &str) -> Found {
        let asset = Asset {
            file: "x".into(),
            sha256: String::new(),
            size: 0,
        };
        Found {
            repo: repo.into(),
            manifest: Manifest {
                format: MANIFEST_FORMAT,
                version: String::new(),
                build,
                commit: commit.into(),
                save_version: 2,
                content: String::new(),
                oldest_save: None,
                assets: BTreeMap::new(),
            },
            asset,
            url: String::new(),
            notes: String::new(),
        }
    }

    #[test]
    fn only_later_builds_are_wanted_from_home() {
        let current = Build {
            number: 7,
            commit: "abc",
            repo: DEFAULT_REPO,
        };
        assert!(wanted(current, &found(DEFAULT_REPO, 8, "def")));
        assert!(wanted(current, &found("antisyntax0/opendc", 8, "def")));
        assert!(!wanted(current, &found(DEFAULT_REPO, 7, "abc")));
        assert!(!wanted(current, &found(DEFAULT_REPO, 6, "def")));
        // A fork counts its own builds.
        assert!(wanted(current, &found("someone/fork", 1, "def")));
        assert!(!wanted(current, &found("someone/fork", 99, "abc")));
    }
}
