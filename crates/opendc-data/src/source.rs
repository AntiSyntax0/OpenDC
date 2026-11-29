//! Reading mods from folders and zip files. Mods are untrusted input, so sizes
//! are limited and unsafe paths are rejected.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Files and folders in one mod.
    pub entries: usize,
    pub file_bytes: u64,
    pub total_bytes: u64,
    pub depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: 4096,
            file_bytes: 4 << 20,
            total_bytes: 32 << 20,
            depth: 8,
        }
    }
}

#[derive(Debug)]
pub struct SourceError {
    /// Folder or archive that could not be read.
    pub origin: String,
    pub message: String,
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.origin, self.message)
    }
}

impl std::error::Error for SourceError {}

/// The files of one mod, keyed by `/`-separated relative path.
#[derive(Clone, Debug)]
pub struct ModSource {
    pub origin: String,
    pub(crate) files: BTreeMap<String, String>,
    /// PNG files, not yet decoded.
    pub(crate) images: BTreeMap<String, Vec<u8>>,
}

impl ModSource {
    /// Its manifest, or why there is none to read.
    pub fn manifest(&self) -> Result<crate::Manifest, String> {
        let text = self.files.get("mod.toml").ok_or("has no mod.toml")?;
        crate::manifest::Manifest::parse(text)
    }

    /// Its rack blueprint files and their text, in name order.
    pub(crate) fn blueprints(&self) -> impl Iterator<Item = (&String, &String)> {
        self.files.iter().filter(|(path, _)| is_blueprint(path))
    }

    /// Its script files and their text, in name order.
    pub(crate) fn scripts(&self) -> Vec<(String, String)> {
        self.files
            .iter()
            .filter(|(path, _)| is_script(path))
            .map(|(path, text)| (path.clone(), text.clone()))
            .collect()
    }

    /// The ID its manifest gives, if that can be read.
    pub fn id(&self) -> Option<String> {
        let manifest = self.files.get("mod.toml")?;
        crate::manifest::Manifest::parse(manifest)
            .ok()
            .map(|m| m.id)
    }
}

/// Whether the loader reads this file. Other files are left for later use.
fn is_wanted(path: &str) -> bool {
    path == "mod.toml"
        || (path.ends_with(".toml") && (path.starts_with("data/") || path.starts_with("lang/")))
        || is_blueprint(path)
        || is_script(path)
        || is_image(path)
}

/// A rack blueprint. What is in it is for the game to read.
fn is_blueprint(path: &str) -> bool {
    path.starts_with("blueprints/") && path.ends_with(".toml")
}

fn is_script(path: &str) -> bool {
    path.starts_with("scripts/") && (path.ends_with(".luau") || path.ends_with(".lua"))
}

fn is_image(path: &str) -> bool {
    path.starts_with("sprites/") && path.ends_with(".png")
}

struct Collector {
    limits: Limits,
    total: u64,
    entries: usize,
    files: BTreeMap<String, String>,
    images: BTreeMap<String, Vec<u8>>,
}

impl Collector {
    fn new(limits: Limits) -> Self {
        Self {
            limits,
            total: 0,
            entries: 0,
            files: BTreeMap::new(),
            images: BTreeMap::new(),
        }
    }

    fn count(&mut self) -> Result<(), String> {
        self.entries += 1;
        if self.entries > self.limits.entries {
            return Err(format!(
                "has more than {} files and folders",
                self.limits.entries
            ));
        }
        Ok(())
    }

    /// Reads one file without trusting any size it claims to have.
    fn read(&mut self, path: String, reader: impl Read) -> Result<(), String> {
        let allowed = self
            .limits
            .file_bytes
            .min(self.limits.total_bytes - self.total);
        let mut bytes = Vec::new();
        reader
            .take(allowed + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("cannot read {path}: {e}"))?;
        if bytes.len() as u64 > allowed {
            return Err(format!("{path} exceeds the size limit for mod files"));
        }
        self.total += bytes.len() as u64;
        let repeated = if is_image(&path) {
            self.images.insert(path.clone(), bytes).is_some()
        } else {
            let text = String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8 text"))?;
            self.files.insert(path.clone(), text).is_some()
        };
        if repeated {
            return Err(format!("{path} appears more than once"));
        }
        Ok(())
    }

    fn walk(&mut self, root: &Path, prefix: &str, depth: usize) -> Result<(), String> {
        if depth > self.limits.depth {
            return Err("folders are nested too deeply".into());
        }
        let listing = fs::read_dir(root).map_err(|e| format!("cannot list {prefix}: {e}"))?;
        let mut children = Vec::new();
        for child in listing {
            self.count()?;
            children.push(child.map_err(|e| e.to_string())?);
        }
        children.sort_by_key(fs::DirEntry::file_name);
        for child in children {
            let Some(name) = child.file_name().to_str().map(str::to_owned) else {
                return Err(format!("{prefix} contains a file name that is not Unicode"));
            };
            if name.starts_with('.') {
                continue;
            }
            let path = format!("{prefix}{name}");
            let kind = child.file_type().map_err(|e| e.to_string())?;
            if kind.is_symlink() {
                return Err(format!(
                    "{path} is a symbolic link, which mods may not contain"
                ));
            }
            if kind.is_dir() {
                self.walk(&child.path(), &format!("{path}/"), depth + 1)?;
            } else if kind.is_file() && is_wanted(&path) {
                let file =
                    File::open(child.path()).map_err(|e| format!("cannot open {path}: {e}"))?;
                self.read(path, file)?;
            }
        }
        Ok(())
    }
}

/// Rejects archive paths that could escape the mod or are ambiguous.
fn is_safe_path(path: &str) -> bool {
    let path = path.strip_suffix('/').unwrap_or(path);
    !path.is_empty()
        && !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn read_archive(reader: impl Read + Seek, limits: Limits) -> Result<Collector, String> {
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| format!("not a usable zip: {e}"))?;
    if archive.len() > limits.entries {
        return Err(format!("has more than {} entries", limits.entries));
    }
    let names: Vec<String> = archive
        .file_names()
        .map(|name| name.map(|n| n.into_owned()))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("has an unreadable file name: {e}"))?;
    if let Some(bad) = names.iter().find(|name| !is_safe_path(name)) {
        return Err(format!("contains the unsafe path '{bad}'"));
    }
    // Zipping a folder puts everything under that folder's name.
    let prefix = if names.iter().any(|n| n == "mod.toml") {
        String::new()
    } else {
        names
            .iter()
            .find_map(|n| {
                let (folder, rest) = n.split_once('/')?;
                (rest == "mod.toml").then(|| format!("{folder}/"))
            })
            .ok_or("has no mod.toml")?
    };
    let mut collector = Collector::new(limits);
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(|e| e.to_string())?;
        if file.is_dir() {
            continue;
        }
        let Some(path) = file
            .name()
            .ok()
            .and_then(|n| n.strip_prefix(&prefix).map(str::to_owned))
        else {
            continue;
        };
        if is_wanted(&path) {
            collector.read(path, file)?;
        }
    }
    Ok(collector)
}

impl ModSource {
    /// Builds a mod held in memory.
    pub fn from_files<P: Into<String>, T: Into<String>>(
        origin: impl Into<String>,
        files: impl IntoIterator<Item = (P, T)>,
    ) -> Self {
        Self {
            origin: origin.into(),
            files: files
                .into_iter()
                .map(|(p, t)| (p.into(), t.into()))
                .collect(),
            images: BTreeMap::new(),
        }
    }

    /// Adds a PNG file to a mod held in memory.
    #[must_use]
    pub fn with_image(mut self, path: impl Into<String>, bytes: Vec<u8>) -> Self {
        self.images.insert(path.into(), bytes);
        self
    }

    fn collected(origin: String, collector: Collector) -> Self {
        Self {
            origin,
            files: collector.files,
            images: collector.images,
        }
    }

    pub fn from_zip_reader(
        origin: impl Into<String>,
        reader: impl Read + Seek,
        limits: Limits,
    ) -> Result<Self, SourceError> {
        let origin = origin.into();
        match read_archive(reader, limits) {
            Ok(collector) => Ok(Self::collected(origin, collector)),
            Err(message) => Err(SourceError { origin, message }),
        }
    }

    /// Reads a mod folder or a `.zip` file.
    pub fn open(path: &Path, limits: Limits) -> Result<Self, SourceError> {
        let origin = path.display().to_string();
        let fail = |message: String| SourceError {
            origin: origin.clone(),
            message,
        };
        if path.is_dir() {
            let mut collector = Collector::new(limits);
            collector.walk(path, "", 0).map_err(fail)?;
            Ok(Self::collected(origin, collector))
        } else {
            let file = File::open(path).map_err(|e| fail(e.to_string()))?;
            Self::from_zip_reader(origin, file, limits)
        }
    }
}

fn is_mod(path: &Path) -> bool {
    if path.is_dir() {
        path.join("mod.toml").is_file()
    } else {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    }
}

/// Reads every mod directly inside `directory`, in file name order. A directory
/// that does not exist holds no mods.
pub fn discover(directory: &Path, limits: Limits) -> (Vec<ModSource>, Vec<SourceError>) {
    let mut paths: Vec<PathBuf> = match fs::read_dir(directory) {
        Ok(listing) => listing.filter_map(|e| Some(e.ok()?.path())).collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            let origin = directory.display().to_string();
            return (
                Vec::new(),
                vec![SourceError {
                    origin,
                    message: error.to_string(),
                }],
            );
        }
    };
    paths.sort();
    let mut mods = Vec::new();
    let mut errors = Vec::new();
    for path in paths.iter().filter(|p| is_mod(p)) {
        match ModSource::open(path, limits) {
            Ok(source) => mods.push(source),
            Err(error) => errors.push(error),
        }
    }
    (mods, errors)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use zip::write::SimpleFileOptions;

    use super::*;

    fn archive(files: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        let mut cursor = writer.finish().unwrap();
        cursor.set_position(0);
        cursor
    }

    fn open(files: &[(&str, &[u8])], limits: Limits) -> Result<ModSource, SourceError> {
        ModSource::from_zip_reader("test.zip", archive(files), limits)
    }

    #[test]
    fn reads_a_zip_with_or_without_a_top_folder() {
        for prefix in ["", "my-mod/"] {
            let manifest = format!("{prefix}mod.toml");
            let data = format!("{prefix}data/a.toml");
            let other = format!("{prefix}readme.txt");
            let source = open(
                &[(&manifest, b"m"), (&data, b"d"), (&other, b"\xff")],
                Limits::default(),
            )
            .unwrap();
            let names: Vec<_> = source.files.keys().map(String::as_str).collect();
            assert_eq!(names, ["data/a.toml", "mod.toml"]);
        }
    }

    #[test]
    fn rejects_unsafe_paths() {
        for bad in [
            "../evil.toml",
            "data/../../x.toml",
            "/etc/passwd",
            "a\\b.toml",
            "C:/x.toml",
        ] {
            let result = open(&[("mod.toml", b""), (bad, b"")], Limits::default());
            assert!(result.unwrap_err().message.contains("unsafe path"), "{bad}");
        }
    }

    #[test]
    fn enforces_limits() {
        let big = vec![b'a'; 2000];
        let small = Limits {
            file_bytes: 1000,
            ..Limits::default()
        };
        assert!(open(&[("mod.toml", &big)], small).is_err());
        let total = Limits {
            total_bytes: 3000,
            ..Limits::default()
        };
        assert!(open(&[("mod.toml", &big), ("data/a.toml", &big)], total).is_err());
        let few = Limits {
            entries: 1,
            ..Limits::default()
        };
        assert!(open(&[("mod.toml", b""), ("data/a.toml", b"")], few).is_err());
    }

    #[test]
    fn rejects_non_zip_input() {
        let result =
            ModSource::from_zip_reader("x", Cursor::new(b"nope".to_vec()), Limits::default());
        assert!(result.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_in_folders() {
        let root = std::env::temp_dir().join(format!("opendc-symlink-{}", std::process::id()));
        fs::create_dir_all(root.join("data")).unwrap();
        fs::write(root.join("mod.toml"), "").unwrap();
        std::os::unix::fs::symlink("/etc/hostname", root.join("data/leak.toml")).unwrap();
        let result = ModSource::open(&root, Limits::default());
        fs::remove_dir_all(&root).unwrap();
        assert!(result.unwrap_err().message.contains("symbolic link"));
    }
}
