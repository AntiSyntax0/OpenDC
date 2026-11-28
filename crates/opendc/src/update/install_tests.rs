use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::update::github;
use crate::update::{Asset, Channel, MANIFEST_FORMAT};

/// A folder of its own for a test, cleared away afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("opendc-update-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.0.join(path)).ok()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Made by this test, under the system's temporary folder.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tar_gz(entries: &[(&str, &str)]) -> Vec<u8> {
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(encoder);
    for (path, text) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o755);
        // Written into the header directly, so that bad paths can be made.
        let name = &mut header.as_gnu_mut().unwrap().name;
        name[..path.len()].copy_from_slice(path.as_bytes());
        header.set_cksum();
        tar.append(&header, text.as_bytes()).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn zipped(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for (path, text) in entries {
        zip.start_file(*path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Answers from a table instead of the web.
#[derive(Default)]
struct Shelf(Vec<(String, Vec<u8>)>);

impl Fetch for Shelf {
    fn text(&self, url: &str, _: u64) -> Result<Option<String>, Problem> {
        Ok(self
            .0
            .iter()
            .find(|(u, _)| u == url)
            .map(|(_, b)| String::from_utf8(b.clone()).unwrap()))
    }

    fn file(
        &self,
        url: &str,
        to: &Path,
        _: u64,
        arrived: &mut dyn FnMut(u64),
    ) -> Result<(), Problem> {
        let bytes = &self.0.iter().find(|(u, _)| u == url).unwrap().1;
        github::copy(bytes.as_slice(), to, arrived)
    }
}

fn program() -> String {
    format!("OpenDC/{}", program_name())
}

/// A package of build `n`, as the checks make it for a folder.
fn package(n: &str) -> Vec<u8> {
    let program = program();
    tar_gz(&[
        (&program, n),
        ("OpenDC/README.md", n),
        ("OpenDC/mods/base/mod.toml", n),
    ])
}

fn found(build: u64, package: &[u8], shelf: &mut Shelf) -> Found {
    let scratch = Scratch::new();
    let file = scratch.0.join("p");
    fs::write(&file, package).unwrap();
    let url = format!("https://example.invalid/{build}");
    shelf.0.push((url.clone(), package.to_vec()));
    Found {
        repo: "a/b".into(),
        manifest: Manifest {
            format: MANIFEST_FORMAT,
            version: String::new(),
            build,
            commit: "c".into(),
            save_version: 2,
            content: String::new(),
            oldest_save: None,
            assets: Default::default(),
        },
        asset: Asset {
            file: "OpenDC.tar.gz".into(),
            sha256: sha256(&file).unwrap(),
            size: package.len() as u64,
        },
        url,
        notes: String::new(),
    }
}

/// An installed build 1, with saves and a mod of the player's own.
fn installed() -> (Scratch, Layout) {
    let game = Scratch::new();
    game.write(program_name(), "1");
    game.write("README.md", "1");
    game.write("mods/base/mod.toml", "1");
    game.write("mods/base/only_in_1", "1");
    game.write("mods/mine/mod.toml", "mine");
    game.write("saves/a.odc", "save");
    game.write("portable.txt", "");
    let layout = Layout::of(&game.0.join(program_name())).unwrap();
    assert_eq!(layout, Layout::Folder(game.0.clone()));
    (game, layout)
}

fn says(build: u64) -> impl Fn(&Path) -> Result<Manifest, Problem> {
    move |program| {
        assert!(program.is_file());
        Ok(Manifest {
            format: MANIFEST_FORMAT,
            version: String::new(),
            build,
            commit: String::new(),
            save_version: 2,
            content: String::new(),
            oldest_save: None,
            assets: Default::default(),
        })
    }
}

fn untouched(game: &Scratch) {
    assert_eq!(game.read(program_name()).unwrap(), "1");
    assert_eq!(game.read("mods/base/only_in_1").unwrap(), "1");
    assert!(!game.0.join(STAGE).exists());
}

#[test]
fn a_build_goes_in_and_comes_out_again() {
    let (game, layout) = installed();
    let mut shelf = Shelf::default();
    let two = found(2, &package("2"), &mut shelf);
    let mut last = 0;
    install(&layout, &shelf, &two, 1, &says(2), &mut |n| last = n).unwrap();
    assert_eq!(last, two.asset.size);
    assert_eq!(game.read(program_name()).unwrap(), "2");
    assert_eq!(game.read("mods/base/mod.toml").unwrap(), "2");
    assert_eq!(game.read("mods/base/only_in_1"), None);
    assert_eq!(game.read("mods/mine/mod.toml").unwrap(), "mine");
    assert_eq!(game.read("saves/a.odc").unwrap(), "save");
    // What was replaced is a game of its own, which cannot update itself.
    let kept = game.0.join(PREVIOUS);
    assert_eq!(
        Layout::of(&kept.join(program_name())),
        Err(Problem::NotPackaged)
    );
    assert_eq!(previous(&layout).unwrap().build, 1);

    assert_eq!(roll_back(&layout, 2), Ok(1));
    assert_eq!(game.read(program_name()).unwrap(), "1");
    assert_eq!(game.read("mods/base/only_in_1").unwrap(), "1");
    assert_eq!(previous(&layout).unwrap().build, 2);
    assert_eq!(roll_back(&layout, 1), Ok(2));
    assert_eq!(game.read(program_name()).unwrap(), "2");

    // A later one clears the kept build for the one it replaces.
    let three = found(3, &package("3"), &mut shelf);
    install(&layout, &shelf, &three, 2, &says(3), &mut |_| {}).unwrap();
    assert_eq!(previous(&layout).unwrap().build, 2);
    assert_eq!(game.read(&format!("{PREVIOUS}/README.md")).unwrap(), "2");
    assert!(!game.0.join(STAGE).exists());
}

#[test]
fn what_does_not_match_or_run_changes_nothing() {
    let (game, layout) = installed();
    let mut shelf = Shelf::default();
    let mut wrong = found(2, &package("2"), &mut shelf);
    wrong.asset.sha256 = "0".repeat(64);
    let tried = install(&layout, &shelf, &wrong, 1, &says(2), &mut |_| {});
    assert_eq!(tried, Err(Problem::Damaged));
    untouched(&game);

    let two = found(2, &package("2"), &mut shelf);
    let broken = |_: &Path| Err(Problem::DoesNotRun("no".into()));
    assert!(install(&layout, &shelf, &two, 1, &broken, &mut |_| {}).is_err());
    untouched(&game);
    // Nor does a build that is not the one it was said to be.
    assert!(install(&layout, &shelf, &two, 1, &says(7), &mut |_| {}).is_err());
    untouched(&game);
    assert_eq!(previous(&layout), None);
    assert_eq!(roll_back(&layout, 1), Err(Problem::NoPrevious));
}

#[test]
fn nothing_of_the_players_is_cleared_away() {
    let (game, layout) = installed();
    let mut shelf = Shelf::default();
    let two = found(2, &package("2"), &mut shelf);
    for folder in [PREVIOUS, STAGE] {
        game.write(&format!("{folder}/precious"), "keep");
        let tried = install(&layout, &shelf, &two, 1, &says(2), &mut |_| {});
        assert!(matches!(tried, Err(Problem::InTheWay(_))), "{tried:?}");
        assert_eq!(game.read(&format!("{folder}/precious")).unwrap(), "keep");
        fs::remove_dir_all(game.0.join(folder)).unwrap();
    }
    // A package cannot bring saves or settings of its own.
    let program = program();
    let sneaky = tar_gz(&[(&program, "2"), ("OpenDC/saves/a.odc", "gone")]);
    let sneaky = found(2, &sneaky, &mut shelf);
    assert!(install(&layout, &shelf, &sneaky, 1, &says(2), &mut |_| {}).is_err());
    assert_eq!(game.read("saves/a.odc").unwrap(), "save");
    untouched(&game);
}

#[test]
fn a_failed_swap_is_undone() {
    let (game, layout) = installed();
    let mut shelf = Shelf::default();
    let two = found(2, &package("2"), &mut shelf);
    install(&layout, &shelf, &two, 1, &says(2), &mut |_| {}).unwrap();
    // The second item cannot be put in place: it is gone by the time of the
    // swap.
    let three = found(3, &package("3"), &mut shelf);
    let sabotage = |program: &Path| {
        fs::remove_file(program).unwrap();
        fs::write(program, "3").unwrap();
        says(3)(program)
    };
    let stage = game.0.join(STAGE).join("unpacked").join(TOP);
    let vanish = |program: &Path| {
        let said = sabotage(program);
        fs::remove_dir_all(stage.join("mods/base")).unwrap();
        fs::write(stage.join("mods/base"), "not a folder").unwrap();
        said
    };
    // Whether or not this one goes through, the game stays whole.
    let tried = install(&layout, &shelf, &three, 2, &vanish, &mut |_| {});
    if tried.is_err() {
        assert_eq!(game.read(program_name()).unwrap(), "2");
        assert_eq!(previous(&layout).unwrap().build, 1);
    }
}

#[test]
fn packages_cannot_reach_outside_their_folder() {
    let bad: [&[(&str, &str)]; 4] = [
        &[("OpenDC/../outside", "x")],
        &[("/absolute", "x")],
        &[("elsewhere/file", "x")],
        &[("OpenDC/a", "x"), ("OpenDC/a", "y")],
    ];
    for entries in bad {
        for (name, bytes) in [("p.tar.gz", tar_gz(entries)), ("p.zip", Vec::new())] {
            // The zip writer will not repeat a name.
            let bytes = if bytes.is_empty() {
                if entries.len() > 1 {
                    continue;
                }
                zipped(entries)
            } else {
                bytes
            };
            let scratch = Scratch::new();
            let package = scratch.0.join(name);
            fs::write(&package, bytes).unwrap();
            let into = scratch.0.join("in/to");
            assert!(unpack(&package, name, &into).is_err(), "{name} {entries:?}");
            assert!(!scratch.0.join("in/outside").exists());
        }
    }
}

#[test]
fn zips_unpack() {
    let scratch = Scratch::new();
    let package = scratch.0.join("p.zip");
    fs::write(&package, zipped(&[("OpenDC/mods/base/mod.toml", "z")])).unwrap();
    unpack(&package, "p.zip", &scratch.0.join("to")).unwrap();
    assert_eq!(scratch.read("to/OpenDC/mods/base/mod.toml").unwrap(), "z");
}

#[test]
fn a_mac_app_is_swapped_whole_and_keeps_what_the_player_added() {
    let folder = Scratch::new();
    // Renamed by the player, with a mod and portable saves inside.
    let inside = "My DC.app/Contents";
    folder.write(&format!("{inside}/MacOS/{}", program_name()), "1");
    folder.write(&format!("{inside}/MacOS/saves/a.odc"), "save");
    folder.write(&format!("{inside}/Resources/mods/base/mod.toml"), "1");
    folder.write(&format!("{inside}/Resources/mods/mine/mod.toml"), "mine");
    folder.write("README.md", "not the game's");
    let program = folder.0.join(inside).join("MacOS").join(program_name());
    let layout = Layout::of(&program).unwrap();
    assert_eq!(layout, Layout::App(folder.0.join("My DC.app")));

    let inner = format!("OpenDC/OpenDC.app/Contents/MacOS/{}", program_name());
    let two = tar_gz(&[
        (&inner, "2"),
        (
            "OpenDC/OpenDC.app/Contents/Resources/mods/base/mod.toml",
            "2",
        ),
        ("OpenDC/README.md", "2"),
    ]);
    let mut shelf = Shelf::default();
    let two = found(2, &two, &mut shelf);
    install(&layout, &shelf, &two, 1, &says(2), &mut |_| {}).unwrap();
    assert_eq!(fs::read_to_string(&program).unwrap(), "2");
    assert_eq!(
        folder.read(&format!("{inside}/Resources/mods/mine/mod.toml")),
        Some("mine".into())
    );
    assert_eq!(
        folder.read(&format!("{inside}/MacOS/saves/a.odc")),
        Some("save".into())
    );
    assert_eq!(folder.read("README.md").unwrap(), "not the game's");
    let kept = folder.0.join("My DC previous.app/Contents/MacOS");
    assert_eq!(
        Layout::of(&kept.join(program_name())),
        Err(Problem::NotPackaged)
    );

    // A save made since comes along on the way back.
    folder.write(&format!("{inside}/MacOS/saves/b.odc"), "later");
    assert_eq!(roll_back(&layout, 2), Ok(1));
    assert_eq!(fs::read_to_string(&program).unwrap(), "1");
    assert_eq!(
        folder.read(&format!("{inside}/MacOS/saves/b.odc")),
        Some("later".into())
    );
}

#[test]
fn an_appimage_is_one_file_to_swap() {
    let folder = Scratch::new();
    folder.write("My DC.AppImage", "1");
    folder.write("keep.txt", "mine");
    let file = folder.0.join("My DC.AppImage");
    // Only what runs from inside an AppImage counts as one.
    let var = |name: &str| match name {
        "APPDIR" => Some("/tmp/.mount_x".into()),
        "APPIMAGE" => Some(file.clone().into_os_string()),
        _ => None,
    };
    let inside = Path::new("/tmp/.mount_x/usr/bin/opendc");
    assert_eq!(crate::saves::appimage(inside, var), Some(file.clone()));
    assert_eq!(
        crate::saves::appimage(Path::new("/usr/bin/opendc"), var),
        None
    );

    let layout = Layout::of_image(&file).unwrap();
    assert!(layout.system().ends_with("-appimage"));
    let mut shelf = Shelf::default();
    let mut two = found(2, b"2", &mut shelf);
    two.asset.file = "OpenDC-linux-x86_64.AppImage".into();
    install(&layout, &shelf, &two, 1, &says(2), &mut |_| {}).unwrap();
    assert_eq!(folder.read("My DC.AppImage").unwrap(), "2");
    assert_eq!(folder.read("My DC previous.AppImage").unwrap(), "1");
    assert_eq!(folder.read("keep.txt").unwrap(), "mine");
    assert_eq!(
        Layout::of_image(&folder.0.join("My DC previous.AppImage")),
        Err(Problem::NotPackaged)
    );
    assert_eq!(roll_back(&layout, 2), Ok(1));
    assert_eq!(folder.read("My DC.AppImage").unwrap(), "1");
    assert!(!folder.0.join(STAGE).exists());
}

#[test]
fn a_system_package_is_left_to_its_manager() {
    let game = Scratch::new();
    game.write(program_name(), "");
    game.write("mods/base/mod.toml", "");
    game.write(SYSTEM_PACKAGE, "");
    assert_eq!(
        Layout::of(&game.0.join(program_name())),
        Err(Problem::SystemPackage)
    );
}

#[test]
fn translocated_and_loose_programs_are_left_alone() {
    let translocated = Path::new("/private/var/x/AppTranslocation/y/d/OpenDC.app/Contents/MacOS/o");
    assert_eq!(Layout::of(translocated), Err(Problem::Translocated));
    let loose = Scratch::new();
    loose.write(program_name(), "");
    assert_eq!(
        Layout::of(&loose.0.join(program_name())),
        Err(Problem::NotPackaged)
    );
}

#[test]
fn the_newest_release_of_a_channel_is_found() {
    let file = |tag: &str, name: &str| {
        format!(
            r#"{{"name":"{name}","browser_download_url":"https://github.com/A/b/releases/download/{tag}/{name}"}}"#
        )
    };
    let release = |tag: &str, draft: bool, pre: bool| {
        format!(
            r#"{{"tag_name":"{tag}","draft":{draft},"prerelease":{pre},"body":"notes","assets":[{},{}]}}"#,
            file(tag, "opendc-update.json"),
            file(tag, "g.zip"),
        )
    };
    let manifest = |build: u64| {
        format!(
            r#"{{"format":1,"build":{build},"commit":"c","save_version":2,"content":"x",
                "assets":{{"here":{{"file":"g.zip","sha256":"00","size":1}}}}}}"#
        )
    };
    let list = [
        release("test-9", false, true),
        release("test-30", true, true),
        release("test-11", false, true),
        release("nightly", false, true),
    ]
    .join(",");
    let mut shelf = Shelf::default();
    let mut put = |url: &str, text: String| shelf.0.push((url.into(), text.into_bytes()));
    let api = "https://api.github.com/repos/a/B/releases";
    put(&format!("{api}?per_page=30"), format!("[{list}]"));
    put(&format!("{api}/latest"), release("v1", false, false));
    for (tag, build) in [("test-11", 11), ("v1", 5)] {
        let url = format!("https://github.com/A/b/releases/download/{tag}/opendc-update.json");
        put(&url, manifest(build));
    }
    // The name's capitals need not match GitHub's.
    let test = github::find(&shelf, "a/B", Channel::Testing, "here").unwrap();
    assert_eq!(test.manifest.build, 11);
    assert_eq!(test.notes, "notes");
    assert!(test.url.ends_with("test-11/g.zip"));
    let stable = github::find(&shelf, "a/B", Channel::Stable, "here").unwrap();
    assert_eq!(stable.manifest.build, 5);
    // Once the stable release is the newer, testing offers it too.
    let mut released = Shelf(shelf.0.clone());
    for (url, bytes) in &mut released.0 {
        if url.ends_with("v1/opendc-update.json") {
            *bytes = manifest(12).into_bytes();
        }
    }
    let offered = github::find(&released, "a/B", Channel::Testing, "here").unwrap();
    assert_eq!(offered.manifest.build, 12);
    assert!(offered.url.ends_with("v1/g.zip"));
    // A stable release that cannot be read leaves the test build.
    for (url, bytes) in &mut released.0 {
        if url.ends_with("v1/opendc-update.json") {
            *bytes = b"nonsense".to_vec();
        }
    }
    let offered = github::find(&released, "a/B", Channel::Testing, "here").unwrap();
    assert_eq!(offered.manifest.build, 11);
    assert_eq!(
        github::find(&shelf, "a/B", Channel::Stable, "elsewhere"),
        Err(Problem::NoPackage)
    );
    // A release cannot send the game to fetch from somewhere else.
    assert_eq!(
        github::find(&shelf, "other/repo", Channel::Stable, "here"),
        Err(Problem::NoRelease)
    );
    let mut moved = Shelf(shelf.0.clone());
    for (url, bytes) in &mut moved.0 {
        if url.ends_with("latest") {
            let text = String::from_utf8(bytes.clone()).unwrap();
            *bytes = text
                .replace("https://github.com/A/b/", "https://example.com/")
                .into_bytes();
        }
    }
    assert_eq!(
        github::find(&moved, "a/B", Channel::Stable, "here"),
        Err(Problem::NoRelease)
    );
}
