//! Putting a new build in place of the running one, and going back.
//!
//! Only what came in the package is replaced: saves, settings and other mods
//! stay where they are. What is replaced is kept, as a whole copy that runs on
//! its own. Files are moved, never written over, since a running program can
//! be moved on every system.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::github::{Fetch, MOST_PACKAGE};
use super::{Found, Manifest, Problem};

/// Where a download is unpacked, beside the game.
const STAGE: &str = ".opendc-update";
/// Where the replaced build is kept, in a game in a folder of its own.
const PREVIOUS: &str = "previous-version";
/// What is written down about it. Only what has this beside it is ever
/// cleared away.
const RECORD: &str = "previous.toml";
/// The same for a macOS app, which keeps the old one beside it.
const APP_RECORD: &str = ".opendc-previous.toml";
/// Marks a folder that the updater made.
const MARK: &str = ".made-by-opendc";
/// The folder that every package holds.
const TOP: &str = "OpenDC";
/// What a package may unpack to, and how many files it may hold.
const MOST_UNPACKED: u64 = 1024 * 1024 * 1024;
const MOST_FILES: usize = 20_000;
/// How long a new build may take to say what it is.
const TRIAL: Duration = Duration::from_secs(90);

/// Held while files are being moved, so that the game does not close half way.
static MOVING: Mutex<()> = Mutex::new(());

/// Waits for any moving of files to finish.
pub fn settle() {
    drop(MOVING.lock().unwrap_or_else(PoisonError::into_inner));
}

/// The name of this system's package in a manifest.
pub fn system() -> &'static str {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x86_64"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos-arm64"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "windows-x86_64"
    } else {
        "other"
    }
}

fn program_name() -> &'static str {
    if cfg!(windows) {
        "opendc.exe"
    } else {
        "opendc"
    }
}

/// Beside the program in a copy that a package manager installed.
const SYSTEM_PACKAGE: &str = "system-package";

/// How the running copy is laid out on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Layout {
    /// The program with its mods beside it.
    Folder(PathBuf),
    /// A macOS app bundle.
    App(PathBuf),
    /// A Linux AppImage: one file holding everything.
    Image(PathBuf),
}

fn files(error: io::Error) -> Problem {
    Problem::Files(error.to_string())
}

impl Layout {
    /// How the running program was installed.
    pub fn running() -> Result<Self, Problem> {
        let program = std::env::current_exe()
            .and_then(|p| p.canonicalize())
            .map_err(files)?;
        match crate::saves::appimage(&program, |name| std::env::var_os(name)) {
            Some(image) => Self::of_image(&image),
            None => Self::of(&super::worker::plain_path(program)),
        }
    }

    fn of_image(image: &Path) -> Result<Self, Problem> {
        let kept = image
            .file_stem()
            .is_some_and(|s| s.to_string_lossy().ends_with(" previous"));
        (!kept && image.is_file())
            .then(|| Self::Image(image.to_owned()))
            .ok_or(Problem::NotPackaged)
    }

    /// The name of the package in a manifest that updates this layout.
    pub fn system(&self) -> String {
        match self {
            Self::Image(_) => format!("{}-appimage", system()),
            _ => system().to_owned(),
        }
    }

    /// Works out how the program at a path was installed.
    pub fn of(program: &Path) -> Result<Self, Problem> {
        if program
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
        {
            return Err(Problem::Translocated);
        }
        let folder = program.parent().ok_or(Problem::NotPackaged)?;
        let named = |path: &Path, name: &str| path.file_name().is_some_and(|n| n == name);
        if named(folder, "MacOS")
            && let Some(contents) = folder.parent()
            && named(contents, "Contents")
            && let Some(app) = contents.parent()
            && app.extension().is_some_and(|e| e == "app")
            // The kept copy of an earlier build is not one to update.
            && !app.file_stem().is_some_and(|s| s.to_string_lossy().ends_with(" previous"))
            && contents.join("Resources/mods/base/mod.toml").is_file()
        {
            return Ok(Self::App(app.to_owned()));
        }
        if folder.join(SYSTEM_PACKAGE).is_file() {
            return Err(Problem::SystemPackage);
        }
        // The kept copy of an earlier build is not one to update.
        let packaged = named(program, program_name())
            && folder.join("mods/base/mod.toml").is_file()
            && !folder.join(RECORD).exists();
        packaged
            .then(|| Self::Folder(folder.to_owned()))
            .ok_or(Problem::NotPackaged)
    }

    /// The folder that the updater works in, beside what it replaces.
    fn root(&self) -> &Path {
        match self {
            Self::Folder(folder) => folder,
            Self::App(file) | Self::Image(file) => file.parent().unwrap_or(file),
        }
    }

    /// The program inside an app bundle or a folder.
    fn program_in(&self, base: &Path) -> PathBuf {
        match self {
            Self::Folder(_) => base.join(program_name()),
            Self::App(app) => base
                .join(app.file_name().unwrap_or_default())
                .join("Contents/MacOS")
                .join(program_name()),
            Self::Image(image) => base.join(image.file_name().unwrap_or_default()),
        }
    }

    /// What starts the game that is installed here.
    pub fn program(&self) -> PathBuf {
        self.program_in(self.root())
    }

    /// What starts the installed game afresh.
    pub fn relaunch(&self) -> Command {
        match self {
            // Through the system, as when the player opens it.
            Self::App(app) if cfg!(target_os = "macos") => {
                let mut open = Command::new("/usr/bin/open");
                open.arg("-n").arg(app);
                open
            }
            _ => {
                let mut program = Command::new(self.program());
                // The new file's own runtime sets these.
                for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
                    program.env_remove(name);
                }
                program
            }
        }
    }

    /// Where the replaced build is kept.
    fn previous(&self) -> PathBuf {
        match self {
            Self::Folder(folder) => folder.join(PREVIOUS),
            Self::App(app) => {
                let name = app.file_stem().unwrap_or_default().to_string_lossy();
                self.root().join(format!("{name} previous.app"))
            }
            Self::Image(image) => {
                let name = image.file_stem().unwrap_or_default().to_string_lossy();
                self.root().join(format!("{name} previous.AppImage"))
            }
        }
    }

    fn record(&self) -> PathBuf {
        match self {
            Self::Folder(_) => self.previous().join(RECORD),
            Self::App(_) => self.root().join(APP_RECORD),
            Self::Image(image) => {
                let name = image.file_name().unwrap_or_default().to_string_lossy();
                self.root().join(format!(".{name}{APP_RECORD}"))
            }
        }
    }

    /// Where one replaced item is kept.
    fn kept(&self, item: &str) -> PathBuf {
        match self {
            Self::Folder(_) => self.previous().join(item),
            Self::App(_) | Self::Image(_) => self.previous(),
        }
    }
}

/// What is written down about the kept build.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub build: u64,
    /// What was replaced, as paths from the game's folder.
    items: Vec<String>,
}

/// An item is a name, or a mod's name in the mods folder, and nothing that
/// could lead anywhere else.
fn plain(item: &str) -> bool {
    let parts: Vec<Component<'_>> = Path::new(item).components().collect();
    (1..=2).contains(&parts.len()) && parts.iter().all(|p| matches!(p, Component::Normal(_)))
}

/// The build that can be gone back to, if there is one.
pub fn previous(layout: &Layout) -> Option<Record> {
    let text = fs::read_to_string(layout.record()).ok()?;
    let record: Record = toml::from_str(&text).ok()?;
    let whole = !record.items.is_empty()
        && record
            .items
            .iter()
            .all(|i| plain(i) && layout.kept(i).exists());
    whole.then_some(record)
}

fn write_record(layout: &Layout, record: &Record) -> Result<(), Problem> {
    let text = toml::to_string(record).map_err(|e| Problem::Files(e.to_string()))?;
    fs::write(layout.record(), text).map_err(files)
}

/// Clears the stage and makes it again. This is also how it is found out
/// whether the game's folder can be written to.
fn make_stage(layout: &Layout) -> Result<PathBuf, Problem> {
    let stage = layout.root().join(STAGE);
    if stage.exists() {
        if !stage.join(MARK).is_file() {
            return Err(Problem::InTheWay(stage.display().to_string()));
        }
        fs::remove_dir_all(&stage).map_err(files)?;
    }
    let unwritable = |e: io::Error| Problem::NotWritable(e.to_string());
    fs::create_dir(&stage).map_err(unwritable)?;
    fs::write(stage.join(MARK), "").map_err(unwritable)?;
    Ok(stage)
}

fn sha256(file: &Path) -> Result<String, Problem> {
    let mut file = File::open(file).map_err(files)?;
    let mut hash = Sha256::new();
    let mut piece = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut piece).map_err(files)?;
        if read == 0 {
            break;
        }
        hash.update(&piece[..read]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Where a package's entry goes. Every one is inside the top folder, and none
/// can lead out of it.
fn safe(entry: &Path) -> Result<PathBuf, Problem> {
    let mut parts = entry.components().peekable();
    let top = parts.next().is_some_and(|p| p.as_os_str() == TOP);
    if !top
        || !entry
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(Problem::BadRelease(format!(
            "the package holds {}",
            entry.display()
        )));
    }
    Ok(entry.to_owned())
}

struct Allowance {
    bytes: u64,
    files: usize,
}

impl Allowance {
    fn take(&mut self, bytes: u64) -> Result<(), Problem> {
        let too_much = || Problem::BadRelease("the package is far too large".into());
        self.bytes = self.bytes.checked_sub(bytes).ok_or_else(too_much)?;
        self.files = self.files.checked_sub(1).ok_or_else(too_much)?;
        Ok(())
    }
}

/// Writes one file of a package, reading no more than it may hold.
fn put(
    from: impl Read,
    to: &Path,
    executable: bool,
    allowance: &mut Allowance,
) -> Result<(), Problem> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(files)?;
    }
    let mut out = File::create_new(to).map_err(files)?;
    let written = io::copy(&mut from.take(allowance.bytes + 1), &mut out).map_err(files)?;
    allowance.take(written)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        out.set_permissions(fs::Permissions::from_mode(mode))
            .map_err(files)?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    Ok(())
}

/// Unpacks a zip or a compressed tar into a folder. Only folders and plain
/// files are taken.
pub fn unpack(package: &Path, name: &str, into: &Path) -> Result<(), Problem> {
    let broken = |e: &dyn std::fmt::Display| Problem::BadRelease(e.to_string());
    let mut allowance = Allowance {
        bytes: MOST_UNPACKED,
        files: MOST_FILES,
    };
    let file = File::open(package).map_err(files)?;
    if name.ends_with(".zip") {
        let mut archive = zip::ZipArchive::new(file).map_err(|e| broken(&e))?;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(|e| broken(&e))?;
            // Some tools write Windows separators.
            let name = entry.name().map_err(|e| broken(&e))?.replace('\\', "/");
            let path = safe(Path::new(&name))?;
            if entry.is_dir() {
                fs::create_dir_all(into.join(path)).map_err(files)?;
            } else if entry.is_file() {
                let executable = entry.unix_mode().is_some_and(|m| m & 0o111 != 0);
                put(entry, &into.join(path), executable, &mut allowance)?;
            } else {
                return Err(broken(&"the package holds a link"));
            }
        }
    } else if name.ends_with(".tar.gz") {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
        for entry in archive.entries().map_err(|e| broken(&e))? {
            let entry = entry.map_err(|e| broken(&e))?;
            let path = safe(&entry.path().map_err(|e| broken(&e))?)?;
            let kind = entry.header().entry_type();
            if kind.is_dir() {
                fs::create_dir_all(into.join(path)).map_err(files)?;
            } else if kind.is_file() {
                let executable = entry.header().mode().is_ok_and(|m| m & 0o111 != 0);
                put(entry, &into.join(path), executable, &mut allowance)?;
            } else {
                return Err(broken(&"the package holds a link"));
            }
        }
    } else {
        return Err(broken(&"the package is of an unknown kind"));
    }
    Ok(())
}

/// Starts a new build to ask what it is, which also shows that it runs here
/// and that its own content loads.
pub fn trial(program: &Path) -> Result<Manifest, Problem> {
    let broken = |e: String| Problem::DoesNotRun(e);
    let mut child = Command::new(program)
        .arg("--update-manifest")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| broken(e.to_string()))?;
    let started = Instant::now();
    while child
        .try_wait()
        .map_err(|e| broken(e.to_string()))?
        .is_none()
    {
        if started.elapsed() > TRIAL {
            let _ = child.kill();
            return Err(broken("it did not answer".into()));
        }
        thread::sleep(Duration::from_millis(50));
    }
    // The answer is short enough to wait in the pipe until now.
    let output = child
        .wait_with_output()
        .map_err(|e| broken(e.to_string()))?;
    if !output.status.success() {
        return Err(broken(output.status.to_string()));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| broken(e.to_string()))
}

fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(from)?.file_type();
    if kind.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_all(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if kind.is_file() {
        fs::copy(from, to)?;
    }
    Ok(())
}

/// What a player may have put inside an app bundle: saves and settings of a
/// portable copy, and mods of their own. It goes along to the other bundle.
fn carry_over(from: &Path, to: &Path) -> Result<(), Problem> {
    for kept in [
        "Contents/MacOS/saves",
        "Contents/MacOS/portable.txt",
        "Contents/MacOS/settings.toml",
    ] {
        if from.join(kept).exists() {
            copy_all(&from.join(kept), &to.join(kept)).map_err(files)?;
        }
    }
    let mods = "Contents/Resources/mods";
    let Ok(entries) = fs::read_dir(from.join(mods)) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry.map_err(files)?;
        let target = to.join(mods).join(entry.file_name());
        if entry.file_name() != "base" && !target.exists() {
            copy_all(&entry.path(), &target).map_err(files)?;
        }
    }
    Ok(())
}

/// The items a package brings: what is in its folder, with the mods taken one
/// by one so that the player's own are left alone. An app is a single item.
fn items(layout: &Layout, unpacked: &Path) -> Result<Vec<(String, PathBuf)>, Problem> {
    if let Layout::App(app) = layout {
        let name = app.file_name().unwrap_or_default().to_string_lossy();
        return Ok(vec![(name.into_owned(), unpacked.join("OpenDC.app"))]);
    }
    let mut items = Vec::new();
    let list = |folder: &Path| -> Result<Vec<(String, PathBuf)>, Problem> {
        let mut found = Vec::new();
        for entry in fs::read_dir(folder).map_err(files)? {
            let entry = entry.map_err(files)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            found.push((name, entry.path()));
        }
        found.sort();
        Ok(found)
    };
    for (name, path) in list(unpacked)? {
        if name == "mods" {
            for (inner, path) in list(&path)? {
                items.push((format!("mods/{inner}"), path));
            }
        } else if [
            STAGE,
            PREVIOUS,
            MARK,
            "saves",
            "settings.toml",
            "portable.txt",
        ]
        .contains(&name.as_str())
        {
            return Err(Problem::BadRelease(format!("the package holds {name}")));
        } else {
            items.push((name, path));
        }
    }
    Ok(items)
}

/// Moves made, so that they can be taken back if a later one fails.
#[derive(Default)]
struct Moves(Vec<(PathBuf, PathBuf)>);

impl Moves {
    fn go(&mut self, from: &Path, to: &Path) -> Result<(), Problem> {
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder).map_err(files)?;
        }
        fs::rename(from, to).map_err(files)?;
        self.0.push((from.to_owned(), to.to_owned()));
        Ok(())
    }

    fn undo(self) {
        for (from, to) in self.0.into_iter().rev() {
            if let Err(error) = fs::rename(&to, &from) {
                log::error!("could not put {} back: {error}", from.display());
            }
        }
    }
}

/// Moves what a package brought into place, and what it replaces into the
/// keeping place, clearing the build kept before. All of it, or nothing.
fn replace(
    layout: &Layout,
    brought: &[(String, PathBuf)],
    current: u64,
    stage: &Path,
) -> Result<(), Problem> {
    let old = layout.previous();
    let mut earlier = Moves::default();
    // Moved rather than deleted: a copy of the game may be running from it,
    // and it is needed again if anything goes wrong.
    if old.exists() {
        earlier.go(&old, &stage.join("old"))?;
    }
    let record = fs::read(layout.record()).ok();
    let mut moves = Moves::default();
    let done = (|| {
        if let Layout::Folder(_) = layout {
            fs::create_dir(&old).map_err(files)?;
        }
        let mut replaced = Vec::new();
        for (item, new) in brought {
            let live = layout.root().join(item);
            if live.exists() {
                moves.go(&live, &layout.kept(item))?;
                replaced.push(item.clone());
            }
            moves.go(new, &live)?;
        }
        write_record(
            layout,
            &Record {
                build: current,
                items: replaced,
            },
        )
    })();
    if done.is_err() {
        moves.undo();
        if let Layout::Folder(_) = layout {
            remove_empty(&old);
        } else if let Some(record) = record
            && let Err(error) = fs::write(layout.record(), record)
        {
            log::error!("could not put the record back: {error}");
        }
        earlier.undo();
    }
    done
}

/// Removes folders that have nothing but empty folders in them, and nothing
/// else.
fn remove_empty(folder: &Path) {
    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                remove_empty(&entry.path());
            }
        }
    }
    // Fails, as it should, on a folder that is not empty.
    let _ = fs::remove_dir(folder);
}

/// What is ready to be moved into place: the folder to try the new build in,
/// and each item with where it is now.
type Ready = (PathBuf, Vec<(String, PathBuf)>);

fn ready_unpacked(
    layout: &Layout,
    package: &Path,
    name: &str,
    stage: &Path,
) -> Result<Ready, Problem> {
    let unpacked = stage.join("unpacked");
    unpack(package, name, &unpacked)?;
    let unpacked = unpacked.join(TOP);
    let mut brought = items(layout, &unpacked)?;
    let Layout::App(app) = layout else {
        return Ok((unpacked, brought));
    };
    // The app may have been renamed. It keeps the player's name for it.
    let ready = stage.join("ready");
    let renamed = ready.join(app.file_name().unwrap_or_default());
    fs::create_dir_all(&ready).map_err(files)?;
    fs::rename(&brought[0].1, &renamed).map_err(files)?;
    brought[0].1 = renamed;
    Ok((ready, brought))
}

/// An AppImage arrives as it is, and keeps the player's name for it.
fn ready_image(package: &Path, image: &Path, stage: &Path) -> Result<Ready, Problem> {
    let ready = stage.join("ready");
    let name = image.file_name().unwrap_or_default();
    let new = ready.join(name);
    fs::create_dir_all(&ready).map_err(files)?;
    fs::rename(package, &new).map_err(files)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&new, fs::Permissions::from_mode(0o755)).map_err(files)?;
    }
    let item = name.to_string_lossy().into_owned();
    Ok((ready, vec![(item, new)]))
}

/// Fetches a build, checks it, tries it and puts it in place. `current` is the
/// number of the build being replaced. If anything fails, the game is as it
/// was.
pub fn install(
    layout: &Layout,
    fetch: &dyn Fetch,
    found: &Found,
    current: u64,
    run: &dyn Fn(&Path) -> Result<Manifest, Problem>,
    arrived: &mut dyn FnMut(u64),
) -> Result<(), Problem> {
    // An older kept build is cleared away, but nothing else ever is.
    let old = layout.previous();
    if old.exists() && !layout.record().is_file() {
        return Err(Problem::InTheWay(old.display().to_string()));
    }
    let stage = make_stage(layout)?;
    let result = (|| {
        if found.asset.size > MOST_PACKAGE {
            return Err(Problem::BadRelease("the package is far too large".into()));
        }
        let package = stage.join("package");
        fetch.file(&found.url, &package, MOST_PACKAGE, arrived)?;
        let size = fs::metadata(&package).map_err(files)?.len();
        if size != found.asset.size || !sha256(&package)?.eq_ignore_ascii_case(&found.asset.sha256)
        {
            return Err(Problem::Damaged);
        }
        let (base, brought) = match layout {
            Layout::Image(image) => ready_image(&package, image, &stage)?,
            _ => ready_unpacked(layout, &package, &found.asset.file, &stage)?,
        };
        let said = run(&layout.program_in(&base))?;
        if said.build != found.manifest.build {
            return Err(Problem::DoesNotRun(format!(
                "it says it is build {}",
                said.build
            )));
        }
        let _moving = MOVING.lock().unwrap_or_else(PoisonError::into_inner);
        if let Layout::App(app) = layout {
            carry_over(app, &brought[0].1)?;
        }
        replace(layout, &brought, current, &stage)
    })();
    if let Err(error) = fs::remove_dir_all(&stage) {
        log::warn!("could not clear {}: {error}", stage.display());
    }
    result
}

/// Swaps the installed build with the kept one, so that it can be gone back
/// and forth. Returns the number of the build now in place.
pub fn roll_back(layout: &Layout, current: u64) -> Result<u64, Problem> {
    let record = previous(layout).ok_or(Problem::NoPrevious)?;
    let stage = make_stage(layout)?;
    let _moving = MOVING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Layout::App(app) = layout {
        carry_over(app, &layout.previous())?;
    }
    let mut moves = Moves::default();
    for (i, item) in record.items.iter().enumerate() {
        let live = layout.root().join(item);
        let kept = layout.kept(item);
        let aside = stage.join(i.to_string());
        let moved = (|| {
            if live.exists() {
                moves.go(&live, &aside)?;
                moves.go(&kept, &live)?;
                moves.go(&aside, &kept)
            } else {
                moves.go(&kept, &live)
            }
        })();
        if let Err(error) = moved {
            moves.undo();
            return Err(error);
        }
    }
    let items = record
        .items
        .iter()
        .filter(|i| layout.kept(i).exists())
        .cloned()
        .collect();
    write_record(
        layout,
        &Record {
            build: current,
            items,
        },
    )?;
    if let Err(error) = fs::remove_dir_all(&stage) {
        log::warn!("could not clear {}: {error}", stage.display());
    }
    Ok(record.build)
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
